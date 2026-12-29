//! 鸿蒙文档可能只授权了单个文件。将新旧内容分别同步到应用私有目录，通过原句柄写回或恢复。
//! 只处理内容全部驻留内存的普通文档。

use super::*;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};

#[cfg(target_env = "ohos")]
static PRIVATE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// 登记鸿蒙宿主的应用私有文件目录。后台保存线程也使用该目录。
///
/// # Errors
///
/// 路径不是私有目录的绝对路径，或宿主尝试切换应用目录时返回错误。
#[cfg(target_env = "ohos")]
pub fn set_document_backup_dir(folder: &Path) -> io::Result<()> {
    if !folder.is_absolute()
        || folder.starts_with("/storage")
        || PRIVATE.get_or_init(|| folder.to_owned()) != folder
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(())
}

#[cfg(target_env = "ohos")]
pub(super) fn backup_dir() -> io::Result<&'static Path> {
    PRIVATE
        .get()
        .map(PathBuf::as_path)
        .ok_or_else(|| io::ErrorKind::NotFound.into())
}

pub(super) fn save(
    private: &Path,
    path: &Path,
    expected: Option<Metadata>,
    bom: bool,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
) -> Result<Metadata, SaveError> {
    save_with(private, path, expected, bom, write, overwrite)
}

pub(super) fn save_with(
    private: &Path,
    path: &Path,
    expected: Option<Metadata>,
    bom: bool,
    write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    publish: impl FnOnce(&mut File, &mut File, u64) -> io::Result<()>,
) -> Result<Metadata, SaveError> {
    check_version(path, Some(&expected))?;
    if let Some(meta) = expected {
        if meta.readonly {
            return Err(SaveError::ReadOnly);
        }
        if !meta.is_file() || meta.unix.is_none_or(|u| u.nlink != 1) {
            return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
        }
    }
    let dir = private.join("document-backups");
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => sync_dir(private),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let info = fs::symlink_metadata(&dir)?;
    if !info.is_dir() || info.mode() & 0o077 != 0 {
        return Err(io::Error::from(io::ErrorKind::PermissionDenied).into());
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let mut edited = Snapshot::stage(&dir, &format!("edited-{name}"), bom, write)?;

    // 同一文档的两个保存任务不能同时通过版本核对。耗时的编码在加锁前完成。
    let _guard = super::super::bounded::publication(path)
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut target = OpenOptions::new()
        .read(expected.is_some())
        .write(true)
        .create_new(expected.is_none())
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let before = target.metadata()?;
    let mut original = if let Some(meta) = expected {
        if Metadata::from(&before) != meta {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
        }
        let old = Snapshot::stage(&dir, &format!("original-{name}"), false, |out| {
            copy_exact(&mut target, out, meta.len)
        })?;
        check_version(path, Some(&expected))?;
        Some(old)
    } else {
        None
    };

    let error = match publish(&mut edited.file, &mut target, edited.len) {
        Ok(()) => {
            drop(target);
            match current(path, &before) {
                Ok(info) if info.len == edited.len => {
                    if original.is_none()
                        && let Some(parent) = path.parent()
                    {
                        sync_dir(parent);
                    }
                    return Ok(info);
                }
                Ok(_) => io::Error::from(io::ErrorKind::InvalidData),
                Err(error) => error,
            }
        }
        Err(error) => {
            // 目标被移走或新增硬链接时保留两份副本，不向其他程序正在使用的文件回写。
            let restored = current(path, &before).and_then(|_| {
                if let Some(old) = original.as_mut() {
                    overwrite(&mut old.file, &mut target, old.len)?;
                    if let Ok(stamp) = before.modified() {
                        let _ = target.set_modified(stamp);
                    }
                    Ok(())
                } else {
                    fs::remove_file(path)
                }
            });
            match restored {
                Ok(()) => {
                    return Err(io::Error::new(error.kind(), format!("{error}，已撤销写入")).into());
                }
                Err(restore) => {
                    io::Error::new(error.kind(), format!("{error}，恢复失败，{restore}"))
                }
            }
        }
    };
    edited.keep = true;
    let mut message = format!("{error}，新内容保存在 {}", edited.path.display());
    if let Some(old) = original.as_mut() {
        old.keep = true;
        message.push_str(&format!("，原文保存在 {}", old.path.display()));
    }
    // 上层会将 AlreadyExists 换成统一的版本冲突提示，这里必须保留两份副本的位置。
    Err(io::Error::other(message).into())
}

fn current(path: &Path, before: &fs::Metadata) -> io::Result<Metadata> {
    let info = fs::symlink_metadata(path)?;
    if (info.dev(), info.ino(), info.nlink()) != (before.dev(), before.ino(), 1) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    Ok(Metadata::from(&info))
}

fn copy_exact(from: &mut File, to: &mut dyn Write, len: u64) -> io::Result<()> {
    if io::copy(&mut from.take(len), to)? != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(())
}

fn overwrite(source: &mut File, target: &mut File, len: u64) -> io::Result<()> {
    // 复用原文件已有的空间，写完后再截短。磁盘已满时仍有机会在原位置恢复。
    target.rewind()?;
    copy_exact(source, target, len)?;
    if target.metadata()?.len() > len {
        target.set_len(len)?;
    }
    sync_file(target)
}

struct Snapshot {
    path: PathBuf,
    file: File,
    len: u64,
    keep: bool,
}

impl Snapshot {
    fn stage(
        dir: &Path,
        name: &str,
        bom: bool,
        write: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    ) -> io::Result<Self> {
        // 为文件名中的随机值、字节数和完成标记留出空间。
        let (path, file) = create_temporary(dir, &name[..name.floor_char_boundary(200)], true)?;
        let mut copy = Self {
            path,
            file,
            len: 0,
            keep: false,
        };
        let writer = write_content(copy.file.try_clone()?, bom, write)?;
        copy.file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&copy.path)?;
        let info = current(&copy.path, &writer.metadata()?)?;
        if info != Metadata::from(&copy.file.metadata()?) {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        copy.len = info.len;
        // 只有完整写入且已同步的副本参与下次启动时的草稿恢复。
        let ready = copy.path.with_extension(format!("{}.ok", copy.len));
        crate::local::publish_new_file(&copy.path, &ready)?;
        copy.path = ready;
        #[cfg(target_env = "ohos")]
        File::open(dir)?.sync_all()?;
        Ok(copy)
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        if !self.keep {
            remove_held(&self.path);
        }
    }
}

#[test]
fn only_synced_copies_have_their_final_size_and_completion_marker() {
    let dir = std::env::temp_dir().join(format!("winc-staging-{}", std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let name = format!("edited-{}", "文".repeat(80));
    let copy = Snapshot::stage(&dir, &name, true, |out| {
        let file = fs::read_dir(&dir)?.next().unwrap()?.path();
        assert_eq!(file.extension().unwrap(), "tmp");
        out.write_all(b"abc")
    })
    .unwrap();
    let name = copy.path.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with(".edited-文") && name.ends_with(".6.ok"));
    assert_eq!(
        name.rsplit_once(".winc-").unwrap().1.len(),
        16 + ".6.ok".len()
    );
    assert_eq!(fs::read(&copy.path).unwrap(), b"\xef\xbb\xbfabc");
    drop(copy);
    fs::remove_dir(dir).unwrap();
}

//! 保存：内容与返回的文件信息、已有文件属性的保留、退回原地写入的条件，以及失败时不留痕迹。

use std::path::PathBuf;

use super::*;
use crate::{Target, virtual_path};

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir()
        .join(format!("winc-backend-save-{}", std::process::id()))
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn in_memory() -> SaveOptions<'static> {
    SaveOptions {
        in_memory: true,
        ..SaveOptions::default()
    }
}

/// 目录中的文件名，用于确认没有留下临时文件。
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// 生成临时文件期间目标被其他编辑器保存时，保留外部修改。
#[test]
fn checked_save_preserves_a_later_write() {
    let dir = scratch("checked-save");
    let file = dir.join("note.txt");
    for expected in [None, Some(b"original")] {
        if let Some(bytes) = expected {
            std::fs::write(&file, bytes).unwrap();
        }
        let version = super::super::metadata(&file).ok();
        let options = SaveOptions {
            expected: Some(&version),
            in_memory: true,
            prefer_in_place: true,
            ..Default::default()
        };
        let result = save(&file, &options, |out| {
            std::fs::write(&file, b"external edit")?;
            out.write_all(b"plugin")
        });
        assert!(
            matches!(result, Err(SaveError::Io(e)) if e.kind() == io::ErrorKind::AlreadyExists)
        );
        assert_eq!(std::fs::read(&file).unwrap(), b"external edit");
        assert_eq!(names(&dir), ["note.txt"]);
    }
    // 即使写入已经完成，等待界面线程复核时发生的外部保存仍优先。
    let version = super::super::metadata(&file).ok();
    let staged = StagedSave::prepare_bounded(
        &file,
        &dir,
        false,
        &SaveOptions {
            expected: Some(&version),
            ..in_memory()
        },
        |out| out.write_all(b"restored"),
    )
    .unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"external edit");
    std::fs::write(&file, b"later").unwrap();
    assert_eq!(
        staged.publish().unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"later");
    assert_eq!(names(&dir), ["note.txt"]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_failed_write_leaves_the_file_and_the_folder_untouched() {
    let dir = scratch("failed");
    let file = dir.join("note.txt");
    std::fs::write(&file, "old").unwrap();
    let error = save(&file, &SaveOptions::default(), |out| {
        out.write_all(b"partial")?;
        Err(io::Error::other("stop"))
    })
    .unwrap_err();
    assert!(matches!(error, SaveError::Io(_)), "{error}");
    assert_eq!(std::fs::read(&file).unwrap(), b"old");
    assert_eq!(names(&dir), ["note.txt"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_in_place_preference_and_the_callback_apply_to_existing_files_only() {
    let dir = scratch("options");
    let file = dir.join("note.txt");
    let called = std::cell::Cell::new(0);
    let callback = |target: &Path, temp: &Path| {
        assert!(target.ends_with("note.txt") && temp.exists() && temp != target);
        called.set(called.get() + 1);
        Ok(())
    };
    let options = SaveOptions {
        before_replace: Some(&callback),
        ..SaveOptions::default()
    };
    // 新文件没有可复制的属性，不调用回调。
    save(&file, &options, |out| out.write_all(b"one")).unwrap();
    assert_eq!(called.get(), 0);
    save(&file, &options, |out| out.write_all(b"two")).unwrap();
    assert_eq!(called.get(), 1);

    // 回调失败时放弃保存，不留临时文件。
    let failing = |_: &Path, _: &Path| Err(io::Error::other("stop"));
    let options = SaveOptions {
        before_replace: Some(&failing),
        ..SaveOptions::default()
    };
    assert!(save(&file, &options, |out| out.write_all(b"three")).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"two");
    assert_eq!(names(&dir), ["note.txt"]);

    // 原地写入不经过临时文件，也不调用回调。
    let options = SaveOptions {
        prefer_in_place: true,
        before_replace: Some(&callback),
        ..in_memory()
    };
    save(&file, &options, |out| out.write_all(b"four")).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"four");
    assert_eq!(called.get(), 1);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(windows)]
#[test]
fn an_in_place_save_leaves_locked_bytes_intact() {
    let dir = scratch("locked");
    let path = dir.join("note.txt");
    std::fs::write(&path, b"original").unwrap();
    let held = std::fs::File::open(&path).unwrap();
    held.try_lock().unwrap();
    let options = SaveOptions {
        prefer_in_place: true,
        ..in_memory()
    };
    assert!(save(&path, &options, |out| out.write_all(b"new")).is_err());
    drop(held);
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    std::fs::remove_dir_all(dir).unwrap();
}

/// 系统拒绝替换目标时用临时文件覆盖它的内容，返回的是目标的文件信息，没有留下临时文件。
#[test]
fn a_refused_replacement_overwrites_the_content() {
    let dir = scratch("refused");
    let file = dir.join("note.txt");
    std::fs::write(&file, "a longer old text").unwrap();
    let refuse = |_: &Path, _: &Path| {
        Err(match cfg!(windows) {
            true => io::ErrorKind::PermissionDenied.into(),
            false => io::ErrorKind::ResourceBusy.into(),
        })
    };
    let write = |out: &mut dyn Write| out.write_all(b"new");
    let written = save_local_with(&file, &in_memory(), write, refuse).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"new");
    assert_eq!(written, super::super::metadata(&file).unwrap());
    assert_eq!(names(&dir), ["note.txt"]);
    // 内容引用着目标文件时不能覆盖，目标保持不变。
    assert!(save_local_with(&file, &SaveOptions::default(), write, refuse).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"new");
    assert_eq!(names(&dir), ["note.txt"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 有多个硬链接的文件保存后，其他名字读到的仍是同一份新内容。
#[test]
fn hard_links_stay_together() {
    let dir = scratch("links");
    let (file, other) = (dir.join("note.txt"), dir.join("other.txt"));
    std::fs::write(&file, "old").unwrap();
    std::fs::hard_link(&file, &other).unwrap();
    save(&file, &in_memory(), |out| out.write_all(b"new")).unwrap();
    assert_eq!(std::fs::read(&other).unwrap(), b"new");
    assert_eq!(names(&dir), ["note.txt", "other.txt"]);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// 替换发布阶段文件被透明加密驱动改写并推进 `mtime` 时，返回发布后的最新文件信息。
#[test]
fn publish_mutation_updates_returned_metadata() {
    let dir = scratch("publish-mtime");
    let file = dir.join("secret.c");
    std::fs::write(&file, "old").unwrap();
    let bumped = std::time::SystemTime::now() + std::time::Duration::from_secs(10);
    let written = save_local_with(
        &file,
        &in_memory(),
        |out| out.write_all(b"int main(void) { return 0; }\n"),
        |tmp, dest| {
            crate::local::replace_file_within(tmp, dest, 1)?;
            std::fs::File::options()
                .write(true)
                .open(dest)?
                .set_modified(bumped)
        },
    )
    .unwrap();
    assert_eq!(written, super::super::metadata(&file).unwrap());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn virtual_paths_need_a_connection() {
    let file = virtual_path(&Target::new("unconnected-save").unwrap(), b"/tmp/note.txt");
    let error = save(&file, &in_memory(), |out| out.write_all(b"x")).unwrap_err();
    let SaveError::Io(error) = error else {
        panic!("{error}");
    };
    assert_eq!(error.kind(), io::ErrorKind::NotConnected);
}

/// 指向尚不存在的文件的符号链接：在它指向的位置新建，链接本身保留。
#[cfg(unix)]
#[test]
fn saving_through_a_dangling_link_creates_its_target() {
    let dir = scratch("dangling");
    let (link, hop, target) = (dir.join("link"), dir.join("hop"), dir.join("sub/real.txt"));
    std::fs::create_dir(dir.join("sub")).unwrap();
    // 两层链接，第二层用相对路径。
    std::os::unix::fs::symlink(&hop, &link).unwrap();
    std::os::unix::fs::symlink("sub/real.txt", &hop).unwrap();
    save(&link, &in_memory(), |out| out.write_all(b"hello")).unwrap();
    assert_eq!(std::fs::read(&target).unwrap(), b"hello");
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(std::fs::symlink_metadata(&hop).unwrap().is_symlink());

    // 成环的链接解析不出目标：按原路径处理，不无限循环。
    let (a, b) = (dir.join("a"), dir.join("b"));
    std::os::unix::fs::symlink(&b, &a).unwrap();
    std::os::unix::fs::symlink(&a, &b).unwrap();
    assert_eq!(link_target(&a), None);
    assert!(save(&a, &in_memory(), |out| out.write_all(b"new")).is_err());
    assert_eq!(std::fs::read_link(&a).unwrap(), b);
    assert_eq!(std::fs::read_link(&b).unwrap(), a);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
#[test]
fn document_staging_preserves_identity_and_detects_changes() {
    use std::os::unix::fs::MetadataExt;
    let dir = scratch("document-staging");
    let private = scratch("document-staging-private");
    let file = dir.join("中文 #1.txt");
    let original =
        document::save(&private, &file, None, true, |out| out.write_all(b"old\r\n")).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"\xef\xbb\xbfold\r\n");
    let inode = std::fs::metadata(&file).unwrap().ino();
    let saved = document::save(&private, &file, Some(original), false, |out| {
        out.write_all(b"new")
    })
    .unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"new");
    assert_eq!(std::fs::metadata(&file).unwrap().ino(), inode);
    assert_eq!(saved, super::super::metadata(&file).unwrap());
    let failed = document::save(&private, &file, Some(saved), false, |out| {
        out.write_all(b"partial")?;
        Err(io::ErrorKind::StorageFull.into())
    });
    assert!(failed.is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"new");
    let result = document::save(&private, &file, Some(saved), false, |out| {
        std::fs::write(&file, b"external edit")?;
        out.write_all(b"local")
    });
    assert!(matches!(result, Err(SaveError::Io(e)) if e.kind() == io::ErrorKind::AlreadyExists));
    assert_eq!(std::fs::read(&file).unwrap(), b"external edit");
    assert_eq!(names(&dir), ["中文 #1.txt"]);
    assert!(names(&private.join("document-backups")).is_empty());
}

#[cfg(unix)]
#[test]
fn document_staging_rejects_replaced_links_and_readonly_files() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = scratch("document-links");
    let private = scratch("document-links-private");
    let file = dir.join("wanted");
    let other = dir.join("other");
    std::fs::write(&file, b"old").unwrap();
    std::fs::write(&other, b"external").unwrap();
    let attempt = || {
        document::save(
            &private,
            &file,
            super::super::metadata(&file).ok(),
            false,
            |out| out.write_all(b"new"),
        )
    };
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
    assert!(matches!(attempt(), Err(SaveError::ReadOnly)));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    std::fs::hard_link(&file, dir.join("linked")).unwrap();
    assert!(attempt().is_err());
    std::fs::remove_file(dir.join("linked")).unwrap();
    let result = document::save(
        &private,
        &file,
        super::super::metadata(&file).ok(),
        false,
        |out| {
            std::fs::remove_file(&file)?;
            symlink(&other, &file)?;
            out.write_all(b"new")
        },
    );
    assert!(result.is_err());
    assert_eq!(std::fs::read(&other).unwrap(), b"external");
    assert_eq!(names(&dir), ["other", "wanted"]);
    assert!(names(&private.join("document-backups")).is_empty());
}

#[cfg(unix)]
#[test]
fn document_only_grant_needs_no_directory_write_permission() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let dir = scratch("document-only");
    let private = scratch("document-only-private");
    let file = dir.join("仅授权此文件.txt");
    std::fs::write(&file, b"old").unwrap();
    let expected = super::super::metadata(&file).unwrap();
    let old = std::fs::metadata(&dir).unwrap().permissions();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    let saved = document::save(&private, &file, Some(expected), true, |out| {
        assert_eq!(names(&dir), ["仅授权此文件.txt"]);
        out.write_all(b"longer\r\n")
    });
    std::fs::set_permissions(&dir, old).unwrap();
    assert_eq!(saved.unwrap(), super::super::metadata(&file).unwrap());
    assert_eq!(std::fs::read(&file).unwrap(), b"\xef\xbb\xbflonger\r\n");
    let backups = private.join("document-backups");
    assert_eq!(std::fs::metadata(&backups).unwrap().mode() & 0o777, 0o700);
    assert!(names(&backups).is_empty());
}

#[cfg(unix)]
#[test]
fn document_write_failure_restores_original_and_allows_retry() {
    use std::io::Seek;
    let dir = scratch("document-rollback");
    let private = scratch("document-rollback-private");
    let file = dir.join("原文 #1.txt");
    for original in [
        None,
        Some(b"".as_slice()),
        Some(b"\xef\xbb\xbforiginal\r\n"),
    ] {
        if let Some(bytes) = original {
            std::fs::write(&file, bytes).unwrap();
        }
        let expected = super::super::metadata(&file).ok();
        let result = document::save_with(
            &private,
            &file,
            expected,
            false,
            |out| out.write_all(b"updated"),
            |_, target, _| {
                target.rewind()?;
                target.write_all(b"upd")?;
                target.set_len(3)?;
                Err(io::ErrorKind::StorageFull.into())
            },
        );
        assert!(matches!(result, Err(SaveError::Io(e)) if e.kind() == io::ErrorKind::StorageFull));
        assert_eq!(std::fs::read(&file).ok().as_deref(), original);
        assert_eq!(super::super::metadata(&file).ok(), expected);
        assert!(names(&private.join("document-backups")).is_empty());
        document::save(&private, &file, expected, false, |out| {
            out.write_all(b"retry")
        })
        .unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), b"retry");
    }
}

#[cfg(unix)]
#[test]
fn document_replacement_during_write_keeps_both_private_copies() {
    use std::io::Seek;
    use std::os::unix::fs::MetadataExt;
    let dir = scratch("document-replaced");
    let private = scratch("document-replaced-private");
    let file = dir.join("note.txt");
    let backups = private.join("document-backups");
    for fail in [false, true] {
        std::fs::write(&file, b"original").unwrap();
        let error = document::save_with(
            &private,
            &file,
            super::super::metadata(&file).ok(),
            true,
            |out| out.write_all(b"new\r\n"),
            |_, target, _| {
                target.rewind()?;
                target.write_all(b"partial")?;
                std::fs::rename(&file, dir.join("previous"))?;
                std::fs::write(&file, b"replacement")?;
                if fail {
                    return Err(io::ErrorKind::StorageFull.into());
                }
                Ok(())
            },
        )
        .unwrap_err();
        assert!(matches!(&error, SaveError::Io(e) if e.kind() != io::ErrorKind::AlreadyExists));
        assert_eq!(std::fs::read(&file).unwrap(), b"replacement");
        let saved = names(&backups);
        assert_eq!(saved.len(), 2);
        for (name, bytes) in saved
            .iter()
            .zip([b"\xef\xbb\xbfnew\r\n".as_slice(), b"original"])
        {
            let path = backups.join(name);
            assert!(error.to_string().contains(path.to_str().unwrap()));
            assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            std::fs::remove_file(path).unwrap();
        }
    }
}

#[cfg(unix)]
#[test]
fn document_rejects_a_shared_or_redirected_backup_directory() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let dir = scratch("document-private");
    let private = scratch("document-private-root");
    let file = dir.join("note.txt");
    std::fs::write(&file, b"old").unwrap();
    let refuse = || {
        let result = document::save(
            &private,
            &file,
            super::super::metadata(&file).ok(),
            false,
            |_| panic!("私有目录不可用时不应导出文档内容"),
        );
        assert!(
            matches!(result, Err(SaveError::Io(e)) if e.kind() == io::ErrorKind::PermissionDenied)
        );
        assert_eq!(std::fs::read(&file).unwrap(), b"old");
    };
    let backups = private.join("document-backups");
    symlink(&dir, &backups).unwrap();
    refuse();
    std::fs::remove_file(&backups).unwrap();
    std::fs::create_dir(&backups).unwrap();
    std::fs::set_permissions(&backups, std::fs::Permissions::from_mode(0o755)).unwrap();
    refuse();
}

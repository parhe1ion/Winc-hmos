//! 将上次保存遗留的完整副本转成普通的未命名草稿。副本名不含原路径，不能据此打开原文件。

#[cfg(test)]
mod tests;

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use winc_editor::{Document, DocumentId, backup::Backup, encoding};
use winc_i18n::t;

use super::Recovery;

#[derive(Default)]
pub(super) struct Report {
    restored: bool,
    incomplete: bool,
}

impl Report {
    pub(super) fn inform(&self, message: &mut String) {
        for text in [
            self.restored.then(|| t!("ohos-recovered-notice")),
            self.incomplete.then(|| t!("ohos-recovery-incomplete")),
        ]
        .into_iter()
        .flatten()
        {
            if !message.is_empty() {
                message.push('\n');
            }
            message.push_str(text);
        }
    }
}

pub(super) fn import(recovery: &Recovery, drafts: &mut Vec<Backup>) -> Report {
    let dir = recovery.file.with_file_name("document-backups");
    let mut report = Report::default();
    let entries = fs::symlink_metadata(&dir).and_then(|info| {
        if !info.is_dir() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        fs::read_dir(&dir)
    });
    let entries = match entries {
        Ok(entries) => entries,
        Err(error) => {
            report.incomplete = error.kind() != io::ErrorKind::NotFound;
            return report;
        }
    };
    for entry in entries {
        let result = entry.and_then(|entry| {
            let path = entry.path();
            if stage(recovery, drafts, &path)? {
                report.restored = true;
            }
            #[cfg(target_env = "ohos")]
            fs::File::open(recovery.drafts.dir())?.sync_all()?;
            fs::remove_file(path)
        });
        report.incomplete |= result.is_err();
    }
    if report.restored {
        *drafts = recovery.drafts.read_all();
    }
    report
}

/// 草稿保留副本的唯一文件名，下一次启动时仍可区分编辑后的内容与原文。
pub(super) fn title(stem: &str) -> Option<String> {
    let (tagged, id) = stem.rsplit_once(".winc-")?;
    if id.len() != 16 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    if let Some(name) = tagged.strip_prefix(".edited-") {
        Some(t!("ohos-recovered-edited", name = name))
    } else {
        let name = tagged.strip_prefix(".original-")?;
        Some(t!("ohos-recovered-original", name = name))
    }
}

/// 返回是否新建了桌面草稿。只有草稿已在磁盘上就绪时才允许清理源副本。
fn stage(recovery: &Recovery, drafts: &[Backup], path: &Path) -> io::Result<bool> {
    let invalid = io::ErrorKind::InvalidData;
    // 旧版本的 .tmp 可能只写了一部分，无法确定长度时原样保留。
    let (stem, len) = path
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_suffix(".ok")?.rsplit_once('.'))
        .ok_or(invalid)?;
    title(stem).ok_or(invalid)?;
    let len = len.parse::<u64>().map_err(|_| invalid)?;
    let info = fs::symlink_metadata(path)?;
    if !info.is_file() || info.len() != len || len > winc_editor::LARGE_FILE {
        return Err(invalid.into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if info.nlink() != 1 {
            return Err(invalid.into());
        }
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        libc::O_NOFOLLOW | libc::O_NONBLOCK,
    );
    let mut bytes = Vec::with_capacity(len as usize);
    options.open(path)?.take(len + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != len || winc_editor::looks_binary(&bytes) {
        return Err(invalid.into());
    }
    let decoded = encoding::decode(&bytes);
    if !decoded.encoding.writable()
        || decoded.encoding.encode(&decoded.text).as_deref() != Ok(&bytes)
    {
        return Err(invalid.into());
    }
    let dest = recovery.drafts.dir().join(stem);
    // 若应用恰好在草稿写入后、清理源文件前退出，只处理内容相同的副本。
    if let Some(draft) = drafts.iter().find(|d| d.file == dest) {
        if draft.path.is_none()
            && draft.encoding == Some(decoded.encoding)
            && draft.text()? == decoded.text
        {
            return Ok(false);
        }
        return Err(invalid.into());
    }
    match fs::symlink_metadata(&dest) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        _ => return Err(invalid.into()),
    }
    let mut doc = Document::empty(DocumentId(0));
    doc.restore_draft(&decoded.text, Default::default(), false)
        .ok_or(invalid)?;
    doc.encoding = decoded.encoding;
    // 空文件和只有 BOM 的文件也要保留编码。
    doc.history.mark_unsaved();
    recovery
        .drafts
        .snapshot(&doc, stem, usize::MAX)
        .ok_or(invalid)?
        .write()?;
    Ok(true)
}

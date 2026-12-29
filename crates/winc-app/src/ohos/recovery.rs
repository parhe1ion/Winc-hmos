//! 应用私有目录只保存会话和 Winc 草稿。系统选择器重新激活的 URI 决定能否重新打开原文件。

#![allow(
    clippy::disallowed_methods,
    reason = "会话文件和草稿备份仅位于宿主提供的本机私有目录"
)]

mod copies;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use serde::{Deserialize, Serialize};
use winc_core::{Lines, Selection};
use winc_editor::{
    DocumentId, background,
    backup::{self, Backups, Snapshot},
};

use super::{Disk, Session, disk::Grant};

// 草稿头已记录修改时间。同步工具保留时间时还要比对原文件的大小、设备号和文件号。
#[derive(Serialize, Deserialize, Clone, Copy)]
struct FileSource {
    len: u64,
    inode: Option<(u64, u64)>,
}

#[derive(Serialize, Deserialize, Default)]
struct Position {
    path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<FileSource>,
    anchor: usize,
    head: usize,
    line: f64,
    x: f32,
    example: bool,
}

#[derive(Serialize, Deserialize, Default)]
struct Record {
    active: usize,
    tabs: Vec<Position>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    panes: Option<serde_json::Value>,
    grants: Vec<Grant>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pending_revoke: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    inactive: Vec<String>,
    directories: Vec<PathBuf>,
    root: Option<PathBuf>,
}

pub(super) struct Recovery {
    file: PathBuf,
    drafts: Backups,
    _lock: backup::Lock,
    start: Option<Record>,
    positions: HashMap<DocumentId, Position>,
    // 保留副本自己的唯一文件名，避免在应用中断后重复导入同一份内容。
    recovered: HashMap<DocumentId, String>,
    writer: Option<Receiver<Result<(), String>>>,
    blocked: bool,
}

impl Recovery {
    pub(super) fn open(folder: &Path) -> Result<Self, String> {
        if !folder.is_absolute() || !folder.is_dir() || winc_backend::is_remote(folder) {
            return Err(winc_i18n::t!("ohos-no-private-dir").into());
        }
        let file = folder.join("session.json");
        let drafts = Backups::new(&folder.join("drafts"), None);
        let lock = drafts
            .lock_within(std::time::Duration::from_secs(5))
            .ok_or(winc_i18n::t!("ohos-draft-lock"))?;
        let record = fs::read(&file)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default();
        Ok(Self {
            file,
            drafts,
            _lock: lock,
            start: Some(record),
            positions: HashMap::new(),
            recovered: HashMap::new(),
            writer: None,
            blocked: false,
        })
    }

    pub(super) fn uris(&self) -> Vec<String> {
        self.start
            .iter()
            .flat_map(|s| s.grants.iter().map(|g| g.uri.clone()))
            .collect()
    }

    pub(super) fn prepare_access(&mut self, reopen: bool) -> Disk {
        let Some(record) = self.start.as_mut() else {
            return Disk::default();
        };
        if !reopen {
            // 保留私有草稿。没有激活路径的草稿由 restore_draft 恢复为未命名文件。
            record
                .inactive
                .extend(record.grants.drain(..).map(|g| g.uri));
            record.tabs.clear();
            record.directories.clear();
            record.root = None;
            record.panes = None;
        }
        Disk {
            inactive: std::mem::take(&mut record.inactive),
            pending_revoke: std::mem::take(&mut record.pending_revoke),
            ..Disk::default()
        }
    }

    pub(super) fn restoring(&self) -> bool {
        self.start.is_some()
    }

    fn flush(&mut self, wait: bool) -> Result<bool, String> {
        if let Some(rx) = self.writer.take() {
            let result = if wait {
                rx.recv().map_err(|_| TryRecvError::Disconnected)
            } else {
                rx.try_recv()
            };
            match result {
                Ok(done) => done?,
                Err(TryRecvError::Empty) => {
                    self.writer = Some(rx);
                    return Ok(false);
                }
                Err(TryRecvError::Disconnected) => {
                    return Err(winc_i18n::t!("ohos-draft-interrupted").into());
                }
            }
        }
        Ok(true)
    }
}

impl Session {
    pub(super) fn restore(&mut self, grants: Vec<Grant>) -> Result<(), String> {
        let Some(r) = &mut self.recovery else {
            return Ok(());
        };
        let Some(start) = r.start.take() else {
            return Ok(());
        };
        let mut drafts = r.drafts.read_all();
        let copies = copies::import(r, &mut drafts);
        let mut missed = 0usize;
        for old in start.grants {
            let dir = start.directories.contains(&old.path);
            if let Some(grant) = grants
                .iter()
                .find(|g| g.uri == old.uri && g.path == old.path && g.persistent)
                && grant.checked(dir, false).is_ok()
            {
                self.desktop.authorize(&grant.path, dir);
                self.disk.register(grant.clone(), dir);
            } else {
                self.disk.inactive.push(old.uri);
                missed += 1;
            }
        }
        if let Some(root) = start.root
            && self.disk.directories.contains(&root)
            && self.desktop.folder(&root).is_err()
        {
            missed += 1;
        }
        if start.tabs.is_empty() && drafts.is_empty() {
            self.desktop.show_startup_view();
            if missed > 0 {
                self.error = winc_i18n::t!("ohos-folder-expired").into();
            }
            copies.inform(&mut self.error);
            return Ok(());
        }
        let mut opened = vec![None; start.tabs.len()];
        for (order, position) in start.tabs.into_iter().enumerate() {
            let draft = drafts
                .iter()
                .position(|d| d.tab == order && d.path == position.path)
                .map(|i| drafts.remove(i));
            let index = if let Some(draft) = draft {
                let Some(index) = self.restore_draft(draft, position.source) else {
                    continue;
                };
                index
            } else if let Some(path) = &position.path {
                if !self.disk.permits(path)
                    || !path.is_file()
                    || winc_config::files::canonicalize(path).as_deref().ok() != Some(path)
                {
                    missed += 1;
                    continue;
                }
                self.desktop.editor_mut().open_resolved(path)
            } else if position.example {
                let i = self
                    .desktop
                    .editor_mut()
                    .open_untitled_with("selection.rs", super::SOURCE);
                self.desktop
                    .editor_mut()
                    .choose_active_language(winc_syntax::detect("selection.rs"));
                i
            } else {
                self.desktop.editor_mut().new_untitled()
            };
            let id = self.desktop.editor().documents[index].id;
            opened[order] = Some(id);
            if let Some(r) = &mut self.recovery {
                r.positions.insert(id, position);
            }
        }
        for draft in drafts {
            self.restore_draft(draft, None);
        }
        if let Some(id) = opened.get(start.active).copied().flatten() {
            self.desktop.editor_mut().active = self.desktop.editor().index_of(id);
        }
        if let Some(value) = start.panes
            && let Some(panes) =
                winc_config::SessionPanes::from_json(&value.to_string(), opened.len())
        {
            self.desktop.restore_session_panes(panes, &opened);
        }
        self.desktop.show_startup_view();
        if missed > 0 {
            self.error = winc_i18n::t!("ohos-some-expired").into();
        }
        copies.inform(&mut self.error);
        self.desktop.resume_tabs();
        self.restore_positions();
        Ok(())
    }

    fn restore_draft(
        &mut self,
        mut draft: backup::Backup,
        source: Option<FileSource>,
    ) -> Option<usize> {
        if let Some(path) = &draft.path
            && (!self.disk.permits(path)
                || winc_config::files::canonicalize(path).ok().as_ref() != Some(path))
        {
            draft.path = None;
        }
        let Ok(read) = self.desktop.editor().read_backup(&draft) else {
            // 逐份恢复。把读不出的备份单独保存，避免后续清理或同名草稿写入损坏原件。
            if let Some(recovery) = &mut self.recovery {
                let path = recovery.file.with_file_name("unreadable");
                if fs::create_dir_all(&path)
                    .and_then(|()| fs::rename(&draft.file, path.join(backup::untitled_name())))
                    .is_err()
                {
                    recovery.blocked = true;
                }
            }
            self.error = winc_i18n::t!("ohos-draft-unreadable").into();
            return None;
        };
        if let (Some(path), Some(source)) = (&draft.path, source) {
            draft.conflict |= !winc_backend::fs::symlink_metadata(path).is_ok_and(|m| {
                m.is_file() && m.len == source.len && m.unix.map(|u| (u.dev, u.ino)) == source.inode
            });
        }
        let (index, conflict) = self.desktop.editor_mut().restore_backup_with(&draft, read);
        if draft.path.is_none()
            && let Some(stem) = draft.file.file_name().and_then(|name| name.to_str())
            && let Some(title) = copies::title(stem)
            && let Some(recovery) = &mut self.recovery
        {
            let doc = &mut self.desktop.editor_mut().documents[index];
            doc.untitled_name = Some(title);
            doc.history.mark_unsaved();
            recovery.recovered.insert(doc.id, stem.to_owned());
        }
        if conflict {
            self.error = winc_i18n::t!("ohos-draft-changed").into();
        }
        self.desktop.editor_mut().active = Some(index);
        Some(index)
    }

    pub(super) fn restore_positions(&mut self) {
        if let Some(r) = &mut self.recovery {
            r.positions.retain(|id, pos| {
                let Some(i) = self.desktop.editor().index_of(*id) else {
                    return false;
                };
                let doc = &mut self.desktop.editor_mut().documents[i];
                if doc.is_pending() {
                    return true;
                }
                let n = doc.text().end_pos();
                doc.set_primary(Selection::new(pos.anchor, pos.head).clamped(n));
                doc.scroll_line = pos.line.clamp(0.0, doc.text().line_count() as f64);
                doc.scroll_x = pos.x.max(0.0);
                false
            });
        }
    }

    pub(super) fn checkpoint(&mut self, wait: bool) -> Result<(), String> {
        let Some(r) = &mut self.recovery else {
            return Ok(());
        };
        if r.blocked {
            return Err(winc_i18n::t!("ohos-draft-blocked").into());
        }
        if r.restoring() {
            return Ok(());
        }
        if !r.flush(wait)? {
            // 上次写入尚未完成。通知宿主稍后重新保存最新状态。
            self.changed = true;
            return Ok(());
        }
        let editor = self.desktop.editor();
        let mut drafts = Vec::new();
        let mut slots = Vec::new();
        let mut record = Record {
            active: editor.active.unwrap_or_default(),
            tabs: Vec::new(),
            panes: None,
            grants: self
                .disk
                .grants
                .iter()
                .filter(|g| g.persistent)
                .cloned()
                .collect(),
            directories: self.disk.directories.clone(),
            pending_revoke: self.disk.pending_revoke.clone(),
            inactive: self.disk.inactive.clone(),
            root: editor.root().map(Path::to_path_buf),
        };
        // 前台标签排在 documents 的开头。其他窗格共用的文档只存一次。
        for (at, doc) in editor.documents.iter().enumerate() {
            if at >= editor.tab_count() && !editor.has_tab(doc.id) && !Backups::wanted(doc) {
                continue;
            }
            let index = record.tabs.len();
            slots.push((doc.id, index));
            let selection = doc.selection_before_provisional();
            let old = r.positions.get(&doc.id);
            record.tabs.push(Position {
                path: doc.path.clone(),
                source: old.and_then(|p| p.source).or_else(|| {
                    doc.file_source().map(|(_, inode)| FileSource {
                        len: doc.disk_stamp().1,
                        inode,
                    })
                }),
                anchor: old.map_or(selection.anchor, |p| p.anchor),
                head: old.map_or(selection.head, |p| p.head),
                line: old.map_or(doc.scroll_line, |p| p.line),
                x: old.map_or(doc.scroll_x, |p| p.x),
                example: doc.untitled_name.as_deref() == Some("selection.rs"),
            });
            let name = r
                .recovered
                .get(&doc.id)
                .cloned()
                .unwrap_or_else(|| format!("untitled-{}", doc.id.0));
            if !self.desktop.discarded(doc.id)
                && let Some(snapshot) = r.drafts.snapshot(doc, &name, index)
            {
                drafts.push(snapshot);
            }
        }
        if let Some(panes) = self.desktop.session_panes(&slots) {
            record.panes = serde_json::from_str(&panes.to_json()).ok();
        }
        let remove = r
            .drafts
            .read_all()
            .into_iter()
            .filter(|b| !drafts.iter().any(|d| d.file == b.file))
            .map(|b| b.file)
            .collect();
        let file = r.file.clone();
        let (send, rx) = mpsc::channel();
        background::spawn(move || {
            let result = persist(&file, &record, drafts, remove)
                .map_err(|e| winc_i18n::t!("ohos-workspace-write", error = e.to_string()));
            let _ = send.send(result);
        });
        r.writer = Some(rx);
        if wait {
            r.flush(true)?;
        }
        Ok(())
    }
}

fn persist(
    file: &Path,
    record: &Record,
    drafts: Vec<Snapshot>,
    remove: Vec<PathBuf>,
) -> std::io::Result<()> {
    for draft in drafts {
        draft.write()?;
    }
    let bytes = serde_json::to_vec(record)?;
    let tmp = file.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::File::open(&tmp)?.sync_all()?;
    fs::rename(tmp, file)?;
    for path in remove {
        backup::remove(&path)?;
    }
    Ok(())
}

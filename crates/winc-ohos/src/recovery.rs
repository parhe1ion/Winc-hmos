//! 应用私有目录只保存会话和 Winc 草稿。系统选择器重新激活的 URI 决定能否重新打开原文件。

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use serde::{Deserialize, Serialize};
use winc_core::{Lines, Selection};
use winc_editor::{
    DocumentId, Editor, background,
    backup::{self, Backups, Snapshot},
};

use super::{Session, disk::Grant};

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
    grants: Vec<Grant>,
    directories: Vec<PathBuf>,
    root: Option<PathBuf>,
    dark: bool,
    font: f32,
}

pub(super) struct Recovery {
    file: PathBuf,
    drafts: Backups,
    _lock: backup::Lock,
    start: Option<Record>,
    positions: HashMap<DocumentId, Position>,
    writer: Option<Receiver<Result<(), String>>>,
    blocked: bool,
}

impl Recovery {
    pub(super) fn open(folder: &Path) -> Result<Self, String> {
        if !folder.is_absolute() || !folder.is_dir() || winc_backend::is_remote(folder) {
            return Err("无法访问 Winc 私有目录".into());
        }
        let file = folder.join("session.json");
        let drafts = Backups::new(&folder.join("drafts"), None);
        let lock = drafts.lock().ok_or("其他窗口正在使用草稿目录")?;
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
                Err(TryRecvError::Disconnected) => return Err("草稿任务中断".into()),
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
        let mut missed = 0usize;
        for old in start.grants {
            let dir = start.directories.contains(&old.path);
            if let Some(grant) = grants
                .iter()
                .find(|g| g.uri == old.uri && g.path == old.path && g.persistent)
                && grant.checked(dir, false).is_ok()
            {
                self.disk.register(grant.clone(), dir);
            } else {
                missed += 1;
            }
        }
        if let Some(root) = start.root
            && self.disk.directories.contains(&root)
        {
            self.project.set_root(&root)?;
            self.page = Some(self.project.page(0));
        }
        if start.font > 0.0 {
            self.font = start.font.clamp(10.0, 30.0);
        }
        self.view.dark = start.dark;
        if start.tabs.is_empty() && drafts.is_empty() {
            return Ok(());
        }
        self.editor = Editor::default();
        self.editor.set_align_columns(false);
        self.editor.set_render_controls(false);
        let mut active = None;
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
                let Ok(i) = self
                    .disk
                    .open(&mut self.editor, path, None, self.view.layout)
                else {
                    missed += 1;
                    continue;
                };
                i
            } else if position.example {
                let i = self
                    .editor
                    .open_untitled_with("selection.rs", super::SOURCE);
                self.editor
                    .choose_active_language(winc_syntax::detect("selection.rs"));
                i
            } else {
                self.editor.new_untitled()
            };
            let id = self.editor.documents[index].id;
            if order == start.active {
                active = Some(id);
            }
            if let Some(r) = &mut self.recovery {
                r.positions.insert(id, position);
            }
        }
        for draft in drafts {
            self.restore_draft(draft, None);
        }
        if let Some(id) = active {
            self.editor.active = self.editor.index_of(id);
        }
        if self.editor.active().is_none() {
            self.editor.new_untitled();
        }
        if missed > 0 {
            self.error = "部分文件或目录授权已失效，请重新选择".into();
        }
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
        let Ok(read) = draft.read() else {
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
            self.error = "有一份草稿无法读取，已保留原始备份".into();
            return None;
        };
        if let (Some(path), Some(source)) = (&draft.path, source) {
            draft.conflict |= !winc_backend::fs::symlink_metadata(path).is_ok_and(|m| {
                m.is_file() && m.len == source.len && m.unix.map(|u| (u.dev, u.ino)) == source.inode
            });
        }
        let (index, conflict) = self.editor.restore_backup_with(&draft, read);
        if conflict {
            self.error = "草稿对应的文件已在外部修改，请另存为".into();
        }
        self.editor.active = Some(index);
        Some(index)
    }

    pub(super) fn restore_positions(&mut self) {
        if let Some(r) = &mut self.recovery {
            r.positions.retain(|id, pos| {
                let Some(i) = self.editor.index_of(*id) else {
                    return false;
                };
                let doc = &mut self.editor.documents[i];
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
            return Err("无法安全写入草稿，请检查应用存储空间".into());
        }
        if r.restoring() || !r.flush(wait)? {
            return Ok(());
        }
        let mut drafts = Vec::new();
        let mut record = Record {
            active: self.editor.active.unwrap_or_default(),
            tabs: Vec::new(),
            grants: self
                .disk
                .grants
                .iter()
                .filter(|g| g.persistent)
                .cloned()
                .collect(),
            directories: self.disk.directories.clone(),
            root: self.project.root().map(Path::to_path_buf),
            dark: self.view.dark,
            font: self.font,
        };
        for (index, doc) in self.editor.tabs().iter().enumerate() {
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
            let name = format!("untitled-{}", doc.id.0);
            if let Some(snapshot) = r.drafts.snapshot(doc, &name, index) {
                drafts.push(snapshot);
            }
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
            let result =
                persist(&file, &record, drafts, remove).map_err(|e| format!("保存工作区失败，{e}"));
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

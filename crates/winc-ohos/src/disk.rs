//! 文件授权、后台读写与项目导航。文档按稳定标识接收结果，切换标签不会改变任务的目标。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Instant;

use serde::{Deserialize, Serialize};
use winc_core::{Lines, Selection};
use winc_editor::{Document, DocumentId, Editor, LoadedFile, ReadProgress, Saved, background};

use super::{Session, project::Project, view::Layout};

#[derive(Deserialize, Serialize, Clone, Debug)]
pub(super) struct Grant {
    pub uri: String,
    pub path: PathBuf,
    pub persistent: bool,
}

impl Grant {
    pub fn checked(&self, folder: bool, creating: bool) -> Result<PathBuf, String> {
        let path = &self.path;
        if !path.is_absolute() || winc_backend::is_remote(path) || self.uri.is_empty() {
            return Err("请选择本机文档或目录".into());
        }
        #[cfg(target_env = "ohos")]
        if !self.uri.starts_with("file://docs/") || !path.starts_with("/storage") {
            return Err("请通过系统文件选择器授权本机文件".into());
        }
        if creating && !path.exists() && !path.is_symlink() {
            let parent = path.parent().ok_or("文件路径无效")?;
            let base = winc_config::files::canonicalize(parent).map_err(|e| e.to_string())?;
            if base != parent { return Err("请选择不含符号链接的目录".into()); }
            return Ok(path.clone());
        }
        let actual = winc_config::files::canonicalize(path).map_err(|e| format!("文件授权不可用，{e}"))?;
        if actual != *path || (folder && !actual.is_dir()) || (!folder && !actual.is_file()) {
            return Err("请选择已授权的普通文件或目录".into());
        }
        Ok(actual)
    }
}

#[derive(Deserialize)]
pub(super) struct Match {
    line: usize,
    column: usize,
    end: usize,
}

impl Match {
    fn select(&self, doc: &mut Document, layout: Layout, tab: usize) {
        let line = self.line.min(doc.text().line_count() - 1);
        let start = doc.text().line_col_to_pos(line,self.column);
        let end = doc.text().line_col_to_pos(line,self.end);
        doc.set_primary(Selection::new(start,end));
        doc.scroll_line = line.saturating_sub(layout.page()/3) as f64;
        layout.reveal(doc,tab);
    }
}

struct Loading {
    pending: Receiver<LoadedFile>,
    progress: ReadProgress,
    location: Option<Match>,
    started: Instant,
}

struct Saving {
    id: DocumentId,
    pending: Receiver<Saved>,
    destination: Option<Grant>,
}

#[derive(Default)]
pub(super) struct Disk {
    pub grants: Vec<Grant>,
    pub directories: Vec<PathBuf>,
    loads: HashMap<DocumentId,Loading>,
    saving: Option<Saving>,
    pub elapsed: u64,
    pub saved: Option<u64>,
}

impl Disk {
    pub fn busy(&self) -> bool {
        !self.loads.is_empty() || self.saving.is_some()
    }

    pub fn progress(&self, id: DocumentId) -> Option<f32> {
        self.loads.get(&id).and_then(|load|load.progress.fraction())
    }

    pub fn register(&mut self, grant: Grant, directory: bool) {
        self.grants.retain(|g|g.uri != grant.uri && g.path != grant.path);
        if directory && !self.directories.contains(&grant.path) {
            self.directories.push(grant.path.clone());
        }
        self.grants.push(grant);
    }

    pub fn permits(&self, path: &Path) -> bool {
        self.grants.iter().any(|grant| {
            grant.path == path || self.directories.contains(&grant.path) && path.starts_with(&grant.path)
        })
    }

    pub fn can_close(&mut self, id: DocumentId) -> Result<(),String> {
        if self.saving.as_ref().is_some_and(|save|save.id == id) {
            return Err("请等待文件保存完成".into());
        }
        if let Some(load) = self.loads.remove(&id) {
            load.progress.cancel();
        }
        Ok(())
    }

    pub fn open(&mut self, editor: &mut Editor, path: &Path, location: Option<Match>, layout: Layout) -> Result<usize,String> {
        if let Some(save) = &self.saving
            && save.destination.as_ref().is_some_and(|grant| grant.path == path)
            && let Some(i) = editor.index_of(save.id) {
            editor.active = Some(i);
            return Ok(i);
        }
        if !self.permits(path) || !path.is_file() || winc_config::files::canonicalize(path).as_deref().ok() != Some(path) {
            return Err("文件已移动或未授权，请重新选择".into());
        }
        let index = editor.open_resolved(path);
        let id = editor.documents[index].id;
        if let Some(loading) = self.loads.get_mut(&id) {
            if location.is_some() { loading.location = location; }
        } else if let Some(job) = editor.begin_load(index) {
            let (tx,pending) = mpsc::channel();
            let progress = job.progress();
            self.loads.insert(id,Loading{pending, progress, location, started: Instant::now()});
            background::spawn(move || { let _ = tx.send(job.run()); });
        } else if let Some(selection) = location {
            let tab = editor.active_tab_width();
            selection.select(&mut editor.documents[index],layout,tab);
        }
        Ok(index)
    }

    pub fn save(&mut self, editor: &mut Editor, id: u64, mut destination: Option<Grant>) -> Result<(),String> {
        if self.saving.is_some() { return Err("上一次保存仍在进行".into()); }
        let id = DocumentId(id);
        let index = editor.index_of(id).ok_or("待保存的标签已关闭")?;
        let doc = &editor.documents[index];
        let path = match &destination {
            Some(grant) => grant.checked(false,true)?,
            None => doc.path.clone().ok_or("请选择保存位置")?,
        };
        let same = doc.path.as_deref()==Some(path.as_path());
        if same && !self.permits(&path) { return Err("文件未授权，请重新选择".into()); }
        if !same && editor.tabs().iter().any(|d|d.path.as_ref()==Some(&path)) {
            return Err("目标文件已经打开，请选择其他名称".into());
        }
        if doc.is_pending() { return Err("文件还在打开中".into()); }
        let found = match winc_backend::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_file() && winc_config::files::canonicalize(&path).ok().as_ref()==Some(&path) => Some(meta),
            Ok(_) => return Err("保存位置已变化，请重新选择".into()),
            Err(e) if !same && e.kind()==std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("无法确认目标文件，请另存为。{e}")),
        };
        let replaced = doc.file_source().and_then(|(_,identity)|identity)
            .is_some_and(|before| found.and_then(|metadata|metadata.unix)
                .is_some_and(|now|(now.dev,now.ino)!=before));
        if same && (replaced || doc.in_conflict() || found.map(|m|(m.modified,m.len)) != Some(doc.disk_stamp())) {
            return Err("磁盘文件已被其他程序修改，请另存为后再比较".into());
        }
        if same { destination = None; }
        let job = editor.documents[index].begin_save_to(path).map_err(|e|e.to_string())?;
        let (tx,pending) = mpsc::channel();
        self.saving = Some(Saving{id,pending,destination});
        background::spawn_blocking(move || { let _ = tx.send(job.run_checked(found)); });
        Ok(())
    }

    pub fn poll(&mut self, editor:&mut Editor, layout:Layout) -> Result<bool,String> {
        let mut redraw = false;
        let mut error = None;
        let mut ready = Vec::new();
        self.loads.retain(|id,load| match load.pending.try_recv() {
            Ok(file) => {
                ready.push((file,load.location.take()));
                self.elapsed = load.started.elapsed().as_millis() as u64;
                false
            }
            Err(TryRecvError::Empty) => true,
            Err(TryRecvError::Disconnected) => {
                if let Some(index) = editor.index_of(*id) { editor.close(index); }
                error = Some(String::from("读取文件的任务中断"));
                false
            }
        });
        for (file,location) in ready {
            if let Some(index) = editor.finish_load(file) {
                redraw |= editor.active==Some(index);
                let tab = editor.active_tab_width();
                let doc = &mut editor.documents[index];
                if doc.unsupported.is_some() {
                    error = Some(format!("无法以文本打开 {}",doc.name()));
                    editor.close(index);
                    continue;
                }
                doc.show_whole_lines(true);
                if let Some(location) = location { location.select(doc,layout,tab); }
            }
        }
        if editor.active().is_none() { editor.new_untitled(); }
        if let Some(save) = &self.saving {
            match save.pending.try_recv() {
                Ok(saved) => {
                    let Some(save) = self.saving.take() else { return Ok(redraw); };
                    let index = editor.index_of(save.id).ok_or("已关闭待保存的文档")?;
                    let doc = &mut editor.documents[index];
                    doc.finish_save_as(saved).map_err(|e|format!("保存失败，请另存为。{e}"))?;
                    if let Some(grant) = save.destination { self.register(grant,false); }
                    self.saved = Some(save.id.0);
                    redraw |= editor.active==Some(index);
                }
                Err(TryRecvError::Disconnected) => {
                    self.saving = None;
                    return Err("保存任务中断，内容仍在编辑区".into());
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        match error { Some(message) => Err(message), None => Ok(redraw) }
    }
}

impl Session {
    pub(super) fn folder(&mut self, grant:Grant) -> Result<(),String> {
        let path = grant.checked(true,false)?;
        self.project.set_root(&path)?;
        self.disk.register(grant,true);
        self.page = Some(self.project.page(0));
        Ok(())
    }

    pub(super) fn browse(&mut self, mode:&str,text:&str,offset:usize) -> Result<(),String> {
        match mode {
            "toggle" => self.project.toggle(text)?,
            "quick" => self.project.quick(text),
            "search" => self.project.search(text,&self.editor),
            "tree" => self.project.cancel(),
            "refresh" => self.project.refresh(),
            "page" => {}
            _ => return Err("无法识别的项目操作".into())
        }
        self.page = Some(self.project.page(offset));
        Ok(())
    }

    pub(super) fn forget(&mut self) -> Result<(),String> {
        if self.disk.busy() { return Err("请等待文件读写结束".into()); }
        if self.editor.tabs().iter().any(|d|d.path.is_some() && d.is_dirty()) {
            return Err("请先保存或关闭有修改的文件".into());
        }
        for index in (0..self.editor.tabs().len()).rev() {
            if self.editor.documents[index].path.is_some() { self.editor.close(index); }
        }
        if self.editor.active().is_none() { self.editor.new_untitled(); }
        self.project = Project::default();
        self.page = Some(self.project.page(0));
        self.uris = self.disk.grants.iter().map(|g|g.uri.clone()).collect();
        self.disk = Disk::default();
        Ok(())
    }
}

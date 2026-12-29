//! 建索引和打分共用桌面端 FileIndex。连续输入时当前任务交回索引后只处理最后一个查询。

use winc_editor::FileIndex;

use super::*;

#[derive(Default)]
pub(super) struct Picker {
    index: Option<FileIndex>,
    pending: Option<String>,
    scoring: Option<Receiver<(FileIndex, Vec<Row>, bool)>>,
    rows: Vec<Row>,
    truncated: bool,
}

impl Drop for Picker {
    fn drop(&mut self) {
        self.cancel();
    }
}

impl Picker {
    pub(super) fn request(&mut self, text: &str) {
        self.pending = Some(text.to_owned());
        self.rows.clear();
        self.truncated = false;
    }

    pub(super) fn cancel(&mut self) {
        if let Some(index) = &self.index
            && !index.is_ready()
        {
            index.cancel();
            self.index = None;
        }
        self.scoring = None;
        self.pending = None;
        self.rows.clear();
        self.truncated = false;
    }

    pub(super) fn page(&mut self, root: &Path, rules: &Rules, offset: usize, page: &mut Page) {
        if let Some(scoring) = &self.scoring {
            match scoring.try_recv() {
                Ok((index, rows, truncated)) => {
                    self.index = Some(index);
                    if self.pending.is_none() {
                        self.rows = rows;
                        self.truncated = truncated;
                    }
                }
                Err(TryRecvError::Empty) => {
                    page.busy = true;
                    return;
                }
                Err(TryRecvError::Disconnected) => {
                    page.error = "文件名查询中断，请重新输入".into();
                }
            }
            self.scoring = None;
        }
        if self.pending.is_some() {
            page.busy = true;
            let index = self
                .index
                .get_or_insert_with(|| FileIndex::spawn_project(root, rules.clone(), || {}));
            index.poll();
            if index.is_ready()
                && let (Some(mut index), Some(text)) = (self.index.take(), self.pending.take())
            {
                self.scoring = Some(run(move || {
                    let matches = index.search(&text);
                    let truncated =
                        index.truncated() || index.matches().unwrap_or(index.len()) > matches.len();
                    let rows = matches
                        .into_iter()
                        .filter_map(|id| index.file(id))
                        .map(|file| Row {
                            path: file.path.to_owned(),
                            name: file.name.to_owned(),
                            ..Row::default()
                        })
                        .collect();
                    (index, rows, truncated)
                }));
            }
        }
        page.truncated = self.truncated;
        page.fill(&self.rows, offset);
    }
}

//! 只读取展开目录的直接子项。折叠或刷新时撤销相关接收端。

use std::collections::HashSet;
use winc_editor::{EntryKind, Listing};

use super::*;

struct ListingJob {
    path: String,
    result: Receiver<Result<Vec<Row>, String>>,
}

#[derive(Default)]
pub(super) struct Tree {
    rows: Vec<Row>,
    expanded: HashSet<String>,
    loading: Vec<ListingJob>,
    error: String,
}

impl Tree {
    pub(super) fn reset(&mut self) {
        self.rows.clear();
        self.loading.clear();
        self.error.clear();
    }

    pub(super) fn load(&mut self, root: &Path, rules: &Rules, relative: &str, depth: usize) {
        let root = root.to_owned();
        let dir = root.join(relative);
        let rules = rules.clone();
        let result = run(move || {
            if !is_direct(&dir) {
                return Err("项目目录已失效，请刷新工作区".into());
            }
            let entries = Listing::default()
                .read_project(&dir, &rules)
                .map_err(|e| format!("目录读取失败，{e}"))?;
            Ok(entries
                .into_iter()
                .filter_map(|entry| {
                    Some(Row {
                        path: winc_search::slashed(entry.path.strip_prefix(&root).ok()?)?,
                        name: entry.name,
                        dir: entry.kind == EntryKind::Dir,
                        depth,
                        ..Row::default()
                    })
                })
                .collect())
        });
        self.loading.push(ListingJob {
            path: relative.to_owned(),
            result,
        });
    }

    pub(super) fn toggle(
        &mut self,
        root: &Path,
        rules: &Rules,
        relative: &str,
    ) -> Result<(), String> {
        let index = self
            .rows
            .iter()
            .position(|row| row.dir && row.path == relative)
            .ok_or("请选择文件树中可见的目录")?;
        self.error.clear();
        let row = &mut self.rows[index];
        let depth = row.depth;
        row.expanded = !row.expanded;
        if row.expanded {
            self.expanded.insert(relative.to_owned());
            self.load(root, rules, relative, depth + 1);
        } else {
            self.expanded.remove(relative);
            self.loading
                .retain(|job| !Path::new(&job.path).starts_with(relative));
            let children = self.rows[index + 1..]
                .iter()
                .take_while(|r| r.depth > depth)
                .count();
            self.rows.drain(index + 1..index + 1 + children);
        }
        Ok(())
    }

    pub(super) fn page(&mut self, root: &Path, rules: &Rules, offset: usize, page: &mut Page) {
        for job in std::mem::take(&mut self.loading) {
            let result = match job.result.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => {
                    self.loading.push(job);
                    continue;
                }
                Err(TryRecvError::Disconnected) => Err("目录读取中断，请刷新工作区".into()),
            };
            let index = if job.path.is_empty() {
                0
            } else if let Some(position) = self
                .rows
                .iter()
                .position(|row| row.path == job.path && row.expanded)
            {
                position + 1
            } else {
                continue;
            };
            match result {
                Ok(mut rows) => {
                    for row in rows.iter_mut().filter(|row| row.dir) {
                        row.expanded = self.expanded.contains(&row.path);
                        if row.expanded {
                            self.load(root, rules, &row.path, row.depth + 1);
                        }
                    }
                    self.rows.splice(index..index, rows);
                }
                Err(message) => {
                    self.error = message;
                    if index > 0 {
                        self.rows[index - 1].expanded = false;
                        self.expanded.remove(&job.path);
                    }
                }
            }
        }
        page.error.clone_from(&self.error);
        page.busy = !self.loading.is_empty();
        page.fill(&self.rows, offset);
    }
}

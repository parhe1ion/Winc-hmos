//! 鸿蒙 PC 项目视图。每次只把一页可见行交给 ArkTS，磁盘遍历和文件名匹配都在后台进行。

mod picker;
mod tree;

use std::path::{Component, Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use ropey::Rope;
use serde::Serialize;
use winc_config::{Config, files::canonicalize, project_config_path};
use winc_editor::{
    DEFAULT_EXCLUDE, Editor, PICKER_MAX_RESULTS, ProjectSearch, Query, Rules, background,
};

use picker::Picker;
use tree::Tree;

const PAGE_SIZE: usize = PICKER_MAX_RESULTS;

#[derive(Debug, Default, Clone, Serialize)]
pub(crate) struct Row {
    pub(crate) path: String,
    pub(crate) name: String,
    pub(crate) dir: bool,
    pub(crate) depth: usize,
    pub(crate) expanded: bool,
    /// 行号和字符列均从零开始，end 为匹配结束后的列。
    pub(crate) line: usize,
    pub(crate) column: usize,
    pub(crate) end: usize,
    pub(crate) preview: String,
}

#[derive(Default, Debug, Serialize)]
pub(crate) struct Page {
    pub(crate) mode: &'static str,
    pub(crate) busy: bool,
    pub(crate) total: usize,
    pub(crate) truncated: bool,
    pub(crate) error: String,
    pub(crate) rows: Vec<Row>,
}

impl Page {
    fn fill(&mut self, rows: &[Row], offset: usize) {
        self.total = rows.len();
        self.rows = rows.iter().skip(offset).take(PAGE_SIZE).cloned().collect();
    }
}

#[derive(Default)]
enum View {
    #[default]
    Tree,
    Quick,
    Search,
}

/// 规则尚在后台加载时只保留最后一次查询及当时未保存的编辑内容。
struct Request {
    query: Query,
    dirty: Vec<(PathBuf, Rope)>,
}

#[derive(Default)]
pub(crate) struct Project {
    root: Option<PathBuf>,
    loading: Option<Receiver<Rules>>,
    rules: Rules,
    tree: Tree,
    picker: Picker,
    search: ProjectSearch,
    request: Option<Request>,
    view: View,
}

impl Project {
    pub(crate) fn set_root(&mut self, path: &Path) -> Result<(), String> {
        if !path.is_absolute() || winc_backend::is_remote(path) {
            return Err("请选择本机项目目录".into());
        }
        let root = canonicalize(path).map_err(|e| format!("无法打开项目目录，{e}"))?;
        if !root.is_dir() {
            return Err("选择的路径不是目录".into());
        }
        self.root = Some(root);
        self.tree = Tree::default();
        self.refresh();
        Ok(())
    }

    pub(crate) fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// 重新读取项目配置和已展开的目录，下次快速打开时重新建索引。
    pub(crate) fn refresh(&mut self) {
        self.cancel();
        self.picker = Picker::default();
        self.tree.reset();
        if let Some(root) = self.root.clone() {
            self.loading = Some(run(move || project_rules(&root)));
        }
    }

    pub(crate) fn toggle(&mut self, relative: &str) -> Result<(), String> {
        let root = self.root.as_deref().ok_or("请先打开项目目录")?;
        if !matches!(self.view, View::Tree) {
            return Err("请先返回文件树".into());
        }
        self.tree.toggle(root, &self.rules, relative)
    }

    /// 打开文件前再次解析路径，拒绝绝对路径、上级目录、符号链接、目录及特殊文件。
    pub(crate) fn resolve(&self, relative: &str) -> Result<PathBuf, String> {
        let root = self.root().ok_or("请先打开项目目录")?;
        let name = Path::new(relative);
        if relative.is_empty()
            || name
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err("项目相对路径无效".into());
        }
        let path = root.join(name);
        if !is_direct(&path) || !path.is_file() {
            return Err("请选择项目目录中的普通文件".into());
        }
        Ok(path)
    }

    pub(crate) fn quick(&mut self, text: &str) {
        self.search.clear();
        self.request = None;
        self.view = View::Quick;
        self.picker.request(text);
    }

    pub(crate) fn search(&mut self, text: &str, editor: &Editor) {
        self.cancel();
        self.view = View::Search;
        let dirty = editor
            .documents
            .iter()
            .filter(|document| document.is_dirty())
            .filter_map(|document| {
                let path = document.path.as_ref()?;
                path.starts_with(self.root()?).then_some(())?;
                Some((path.clone(), document.text().rope()?.clone()))
            })
            .collect();
        self.request = Some(Request {
            query: Query {
                text: text.to_owned(),
                ..Query::default()
            },
            dirty,
        });
    }

    pub(crate) fn cancel(&mut self) {
        self.request = None;
        self.search.clear();
        self.picker.cancel();
        self.view = View::Tree;
    }

    /// 只接收当前任务的结果。切换项目时丢弃旧接收端，已排队的回调无法写入新项目。
    pub(crate) fn page(&mut self, offset: usize) -> Page {
        let mut page = Page {
            mode: match self.view {
                View::Tree => "tree",
                View::Quick => "quick",
                View::Search => "search",
            },
            ..Page::default()
        };
        let Some(root) = self.root.as_deref() else {
            if !matches!(self.view, View::Tree) {
                page.error = "请先打开项目目录".into();
            }
            return page;
        };
        if let Some(loading) = &self.loading {
            match loading.try_recv() {
                Ok(rules) => self.rules = rules,
                Err(TryRecvError::Empty) => {
                    page.busy = true;
                    return page;
                }
                Err(TryRecvError::Disconnected) => {
                    page.error = "项目配置读取中断，请刷新工作区".into();
                    return page;
                }
            }
            self.loading = None;
            self.tree.load(root, &self.rules, "", 0);
        }
        match self.view {
            View::Tree => self.tree.page(root, &self.rules, offset, &mut page),
            View::Quick => self.picker.page(root, &self.rules, offset, &mut page),
            View::Search => {
                if let Some(request) = self.request.take() {
                    self.search.start_project(
                        root,
                        self.rules.clone(),
                        &request.query,
                        request.dirty,
                        || {},
                    );
                }
                self.search.poll();
                page.busy = self.search.is_running();
                page.total = self.search.total();
                page.truncated = self.search.is_truncated() || self.search.gave_up();
                page.error = self.search.error().unwrap_or_default().to_owned();
                page.rows = self
                    .search
                    .results
                    .iter()
                    .flat_map(|file| file.matches.iter().map(move |hit| (file, hit)))
                    .skip(offset)
                    .take(PAGE_SIZE)
                    .map(|(file, hit)| Row {
                        path: file.relative.clone(),
                        name: file
                            .relative
                            .rsplit('/')
                            .next()
                            .unwrap_or_default()
                            .to_owned(),
                        line: hit.line,
                        column: hit.cols.start,
                        end: hit.cols.end,
                        preview: hit.preview.clone(),
                        ..Row::default()
                    })
                    .collect();
            }
        }
        page
    }
}

fn run<T: Send + 'static>(task: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let (sender, receiver) = mpsc::channel();
    background::spawn(move || {
        let _ = sender.send(task());
    });
    receiver
}

fn is_direct(path: &Path) -> bool {
    canonicalize(path).is_ok_and(|real| real == path)
}

fn project_rules(root: &Path) -> Rules {
    let path = project_config_path(root);
    if !is_direct(&path) || !path.is_file() {
        return Rules::default();
    }
    let Some(extra) = Config::load_project(root).and_then(|(config, _)| config?.files_exclude)
    else {
        return Rules::default();
    };
    let mut patterns: Vec<_> = DEFAULT_EXCLUDE
        .iter()
        .map(|name| (*name).to_owned())
        .collect();
    patterns.extend(extra);
    Rules::compile(root, &patterns).0
}

#[cfg(test)]
mod tests;

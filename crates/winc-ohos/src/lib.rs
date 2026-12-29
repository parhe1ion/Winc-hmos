//! Winc 鸿蒙 PC 前端。文档属于 UI 线程上的会话，窗口销毁只释放 CPUI 像素缓冲区和字形缓存。

mod disk;
mod find;
mod input;
mod project;
mod recovery;
mod view;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::ffi::{CString, c_char};
use std::ptr;

use serde::{Deserialize, Serialize};
use winc_core::Lines;
use winc_editor::{Command, Document, DocumentId, Editor, encoding};

use disk::{Disk,Grant};
use recovery::Recovery;
use input::{Composition, Surrounding};
use view::{Caret, Pointer, View};

const SOURCE: &str = include_str!("../../winc-core/src/editing/selection.rs");

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Event {
    State,
    Boot { folder: std::path::PathBuf },
    Restore { grants: Vec<Grant> },
    Checkpoint { #[serde(default)] wait: bool },
    Folder { grant: Grant },
    Open { grant: Grant },
    Save { id: u64, destination: Option<Grant> },
    Forget,
    Find { text:String, #[serde(default)] backwards:bool },
    Browse { mode:String, #[serde(default)] text:String, #[serde(default)] offset:usize },
    Pick { path:String, location:Option<disk::Match> },
    Poll,
    New,
    Activate {
        id: u64,
    },
    Close {
        id: u64,
        #[serde(default)]
        discard: bool,
    },
    Edit {
        name: String,
        #[serde(default)]
        word: bool,
        #[serde(default)]
        extend: bool,
    },
    Input {
        text: String,
    },
    Preview {
        text: String,
        start: i32,
        end: i32,
    },
    Cancel,
    Finish,
    Select {
        start: usize,
        end: usize,
    },
    Delete {
        left: bool,
        length: usize,
    },
    Copy,
    Cut {
        guard: String,
    },
    Paste {
        guard: String,
        text: String,
    },
    Scroll {
        lines: f64,
        #[serde(default)]
        cells: f32,
    },
    Pointer {
        #[serde(flatten)]
        event: Pointer,
    },
    Theme {
        dark: bool,
    },
    Zoom {
        font: f32,
    },
}

#[derive(Serialize)]
struct Tab {
    id: u64,
    title: String,
    path: String,
    dirty: bool,
    readonly: bool,
    pending: bool,
}

#[derive(Serialize)]
struct State {
    tabs: Vec<Tab>,
    root: String,
    page: Option<project::Page>,
    busy: bool,
    progress: Option<f32>,
    elapsed: u64,
    saved: Option<u64>,
    restore: bool,
    uris: Vec<String>,
    grants: usize,
    active: u64,
    line: usize,
    column: usize,
    count: usize,
    language: &'static str,
    encoding: &'static str,
    ending: &'static str,
    caret: Caret,
    ime: Surrounding,
    composing: bool,
    guard: String,
    dark: bool,
    font: f32,
    clipboard: String,
    error: String,
}

struct Session {
    editor: Editor,
    disk: Disk,
    recovery: Option<Recovery>,
    uris: Vec<String>,
    project: project::Project,
    page: Option<project::Page>,
    view: View,
    ime: Composition,
    font: f32,
    clipboard: String,
    error: String,
    json: CString,
}

impl Default for Session {
    fn default() -> Self {
        let mut editor = Editor::default();
        editor.set_align_columns(false);
        editor.set_render_controls(false);
        editor.open_untitled_with("selection.rs", SOURCE);
        editor.choose_active_language(winc_syntax::detect("selection.rs"));
        Self {
            editor,
            disk: Disk::default(),
            recovery: None,
            uris: Vec::new(),
            project: project::Project::default(),
            page: None,
            view: View::default(),
            ime: Composition::default(),
            font: 15.0,
            clipboard: String::new(),
            error: String::new(),
            json: CString::default(),
        }
    }
}

fn guard(doc: &Document) -> String {
    format!(
        "{}/{}/{}/{}",
        doc.id.0, doc.revision, doc.selection.anchor, doc.selection.head
    )
}

fn check_guard(doc: &Document, expected: &str) -> Result<(), String> {
    if guard(doc) == expected {
        Ok(())
    } else {
        Err("文档或选区已变化，请重新操作".into())
    }
}

impl Session {
    fn index(&self, id: u64) -> Result<usize, String> {
        self.editor
            .index_of(DocumentId(id))
            .ok_or_else(|| "标签已关闭".into())
    }

    fn state(&mut self) -> Option<State> {
        let doc = self.editor.active()?;
        let tab = self.editor.active_tab_width();
        let (line, col) = doc.text().pos_to_line_col(doc.selection.head);
        let tabs = self
            .editor
            .tabs()
            .iter()
            .map(|d| Tab {
                id: d.id.0,
                title: d.name().into_owned(),
                path: d
                    .path
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                dirty: if d.in_provisional() {
                    d.was_dirty()
                } else {
                    d.is_dirty()
                },
                readonly: d.readonly_reason().is_some(),
                pending: d.is_pending(),
            })
            .collect();
        Some(State {
            tabs,
            root:self.project.root().map(|p|p.to_string_lossy().into_owned()).unwrap_or_default(),
            page:self.page.take(),
            busy:self.disk.busy(),
            progress:self.disk.progress(doc.id),
            elapsed:std::mem::take(&mut self.disk.elapsed),
            saved:self.disk.saved.take(),
            restore:self.recovery.as_ref().is_some_and(Recovery::restoring),
            uris:std::mem::take(&mut self.uris),
            grants:self.disk.grants.len(),
            active: doc.id.0,
            line: line + 1,
            column: col + 1,
            count: doc.text().line_count(),
            language: doc.highlighter.language().name,
            encoding: encoding::label(doc.encoding),
            ending: doc.line_ending.label(),
            caret: self.view.layout.caret(doc, tab),
            ime: Surrounding::new(doc),
            composing: doc.in_provisional(),
            guard: guard(doc),
            dark: self.view.dark,
            font: self.font,
            clipboard: std::mem::take(&mut self.clipboard),
            error: std::mem::take(&mut self.error),
        })
    }

    fn draw(&mut self, width: u32, height: u32, density: f32) -> Option<*const u32> {
        let tab = self.editor.active_tab_width();
        let doc = self.editor.active_mut()?;
        self.view.draw(
            doc,
            tab,
            self.ime.range(doc),
            (width, height),
            density,
            self.font,
        )
    }

    fn handle(&mut self, event: Event) -> Result<bool, String> {
        let layout = self.view.layout;
        let tab = self.editor.active_tab_width();
        let doc = self.editor.active_mut().ok_or("没有打开的文档")?;
        if !matches!(
            event,
            Event::State
                | Event::Checkpoint { .. }
                | Event::Poll
                | Event::Browse { .. }
                | Event::Scroll { .. }
                | Event::Preview { .. }
                | Event::Input { .. }
                | Event::Finish
                | Event::Theme { .. }
                | Event::Zoom { .. }
        ) {
            self.ime.cancel(doc);
        }
        match event {
            Event::State => return Ok(false),
            Event::Boot { folder } => {
                if self.recovery.is_none() {
                    let r = Recovery::open(&folder)?;
                    self.uris = r.uris();
                    self.recovery = Some(r);
                }
                return Ok(false);
            }
            Event::Restore { grants } => { self.restore(grants)?; }
            Event::Checkpoint { wait } => {
                self.checkpoint(wait)?;
                return Ok(false);
            }
            Event::Folder { grant } => self.folder(grant)?,
            Event::Open { grant } => {
                let path = grant.checked(false,false)?;
                self.disk.register(grant,false);
                self.disk.open(&mut self.editor,&path,None,layout)?;
            }
            Event::Pick { path,location } => {
                let path = self.project.resolve(&path)?;
                self.disk.open(&mut self.editor,&path,location,layout)?;
            }
            Event::Save { id,destination } => {
                self.disk.save(&mut self.editor,id,destination)?;
                return Ok(false);
            }
            Event::Poll => {
                let result = self.disk.poll(&mut self.editor,layout);
                self.restore_positions();
                return result;
            }
            Event::Find { text,backwards } => {
                find::find(doc,&text,backwards)?;
                layout.reveal(doc,tab);
            }
            Event::Forget => { self.forget()?; self.checkpoint(true)?; }
            Event::Browse { mode,text,offset } => {
                self.browse(&mode,&text,offset)?;
                return Ok(false);
            }
            Event::New => {
                self.editor.new_untitled();
            }
            Event::Activate { id } => {
                self.editor.active = Some(self.index(id)?);
            }
            Event::Close { id, discard } => {
                let index = self.index(id)?;
                if !discard && self.editor.tabs()[index].is_dirty() {
                    return Err("请先保存修改，或确认放弃更改".into());
                }
                self.disk.can_close(DocumentId(id))?;
                self.editor.close(index);
                if self.editor.active().is_none() {
                    self.editor.new_untitled();
                }
            }
            Event::Edit { name, word, extend } => {
                input::execute(doc, input::command(&name, word, extend)?, layout, tab)?
            }
            Event::Input { text } => self.ime.commit(doc, text, layout, tab)?,
            Event::Preview { text, start, end } => {
                self.ime.preview(doc, text, start, end, layout, tab)?
            }
            Event::Cancel => {}
            Event::Finish => {
                if let Some(range) = self.ime.range(doc) {
                    let text = doc.text().substring(range.start, range.end);
                    self.ime.commit(doc, text, layout, tab)?;
                }
            }
            Event::Select { start, end } => {
                let selection = Surrounding::new(doc).selection(doc, start, end);
                doc.set_primary(selection);
                layout.reveal(doc, tab);
            }
            Event::Delete { left, length } => input::delete(doc, left, length, layout, tab)?,
            Event::Copy => {
                let range = if doc.selection.is_empty() {
                    doc.text().line_span(doc.text().line_of(doc.selection.head))
                } else {
                    doc.selection.range()
                };
                self.clipboard = doc
                    .text_range(range.start, range.end)
                    .ok_or("选区过大，无法复制")?;
                return Ok(false);
            }
            Event::Cut { guard } => {
                check_guard(doc, &guard)?;
                let cmd = if doc.selection.is_empty() {
                    Command::DeleteLine
                } else {
                    Command::Delete { word: false }
                };
                input::execute(doc, cmd, layout, tab)?;
            }
            Event::Paste { guard, text } => {
                check_guard(doc, &guard)?;
                if !text.is_empty() {
                    input::execute(doc, Command::Paste(text), layout, tab)?;
                }
            }
            Event::Scroll { lines, cells } => {
                let before = (doc.scroll_line, doc.scroll_x);
                layout.scroll(doc, lines, cells, tab);
                return Ok(before != (doc.scroll_line, doc.scroll_x));
            }
            Event::Pointer { event } => layout.pointer(doc, tab, &mut self.view.drag, event),
            Event::Theme { dark } => self.view.dark = dark,
            Event::Zoom { font } => self.font = font.clamp(10.0, 30.0),
        }
        Ok(true)
    }

    fn dispatch(&mut self, bytes: &[u8]) -> bool {
        let event = serde_json::from_slice(bytes).map_err(|e| format!("编辑器请求无效，{e}"));
        match event.and_then(|e| self.handle(e)) {
            Ok(redraw) => redraw,
            Err(error) => {
                self.error = error;
                true
            }
        }
    }
}

thread_local! {
    static SESSION: RefCell<Option<Session>> = const { RefCell::new(None) };
}

fn with_session<T>(f: impl FnOnce(&mut Session) -> T) -> T {
    SESSION.with_borrow_mut(|s| f(s.get_or_insert_with(Session::default)))
}

// C++ 在 UI 线程同步复制像素和状态，指针在下次请求相应数据或释放之前有效。
#[allow(unsafe_code, reason = "向鸿蒙原生窗口导出 C 接口")]
#[unsafe(no_mangle)]
extern "C" fn winc_draw(width: u32, height: u32, density: f32) -> *const u32 {
    if width == 0
        || height == 0
        || u64::from(width) * u64::from(height) > 33_554_432
        || !(0.1..=16.0).contains(&density)
    {
        return ptr::null();
    }
    with_session(|s| s.draw(width, height, density).unwrap_or(ptr::null()))
}

#[allow(unsafe_code, reason = "接收 ArkTS 传来的 UTF-8 事件")]
#[unsafe(no_mangle)]
unsafe extern "C" fn winc_dispatch(data: *const u8, len: usize) -> bool {
    if data.is_null() || len > isize::MAX as usize {
        return false;
    }
    // SAFETY: C++ 传入当前调用内有效的 std::string 缓冲区，长度是实际写入的 UTF-8 字节数。
    let bytes = unsafe { std::slice::from_raw_parts(data, len) };
    with_session(|s| s.dispatch(bytes))
}

#[allow(unsafe_code, reason = "向 ArkTS 返回 UTF-8 状态")]
#[unsafe(no_mangle)]
extern "C" fn winc_state() -> *const c_char {
    with_session(|s| {
        let Some(state) = s.state() else {
            return ptr::null();
        };
        let Ok(json) = serde_json::to_vec(&state) else {
            return ptr::null();
        };
        let Ok(string) = CString::new(json) else {
            return ptr::null();
        };
        s.json = string;
        s.json.as_ptr()
    })
}

#[allow(unsafe_code, reason = "与鸿蒙窗口的生命周期同步")]
#[unsafe(no_mangle)]
extern "C" fn winc_release() {
    SESSION.with_borrow_mut(|session| {
        if let Some(s) = session {
            s.view.renderer = None;
            s.view.drag = None;
        }
    });
}

//! 鸿蒙 PC 系统接口。桌面工作区只创建一个 App，绘图表面重建时保留整个窗口状态。

mod disk;
mod input;
mod recovery;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

use crate::app::embedded::{Embedded, FilePanel, PointerButton};
use cpui_render::FontSet;
use serde::{Deserialize, Serialize};
use winc_config::Config;
use winc_editor::DocumentId;

use disk::{Disk, Grant};
use recovery::Recovery;

/// 将 Git 和 SSH 的询问转交给当前工作区的桌面对话框。
pub fn run_askpass() -> i32 {
    crate::askpass::helper().unwrap_or(1)
}

/// `UIAbility` 由系统进程加载。系统提供已解压的签名程序目录，不能通过当前进程名推导。
#[cfg(target_env = "ohos")]
static NATIVE_LIBS: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// 将启动交给调用方，以便区分安装包缺失文件和系统拒绝执行。
#[cfg(target_env = "ohos")]
pub(crate) fn bundled_helper(name: &str) -> Option<PathBuf> {
    Some(NATIVE_LIBS.get()?.join(name))
}

// 原型会话中的内置示例也是可恢复的未命名标签。
const SOURCE: &str = include_str!("../../winc-core/src/editing/selection.rs");

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
enum Event {
    Boot {
        folder: PathBuf,
        #[cfg(target_env = "ohos")]
        native_libs: PathBuf,
        dark: bool,
        language: Option<String>,
    },
    Restore {
        grants: Vec<Grant>,
    },
    Checkpoint {
        #[serde(default)]
        wait: bool,
    },
    State,
    Poll,
    Focus {
        active: bool,
    },
    Theme {
        dark: bool,
    },
    Quit,
    Forget,
    Revoked {
        uris: Vec<String>,
    },
    Picked {
        grant: Option<Grant>,
    },
    Clipboard {
        id: u64,
        success: bool,
        text: Option<String>,
    },
    Key {
        name: String,
        pressed: bool,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        alt: bool,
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
    Scroll {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        first: bool,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        shift: bool,
    },
    Pointer {
        kind: String,
        x: f32,
        y: f32,
        button: Option<String>,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        ctrl: bool,
    },
    Leave,
}

#[derive(Serialize)]
struct Panel {
    kind: &'static str,
    name: String,
}

#[derive(Serialize)]
struct Clipboard {
    id: u64,
    text: Option<String>,
}

#[derive(Serialize)]
struct Context {
    text: String,
    start: usize,
    end: usize,
    allowed: bool,
    x: f32,
    y: f32,
    height: f32,
}

#[derive(Default, Serialize)]
struct State {
    delay: u64,
    loaded_ms: Option<u64>,
    ime: Option<Context>,
    panel: Option<Panel>,
    clipboard: Option<Clipboard>,
    restore: bool,
    restore_window: bool,
    uris: Vec<String>,
    revoke: Vec<String>,
    error: String,
    quit: bool,
    changed: bool,
}

struct Session {
    desktop: Embedded,
    recovery: Option<Recovery>,
    disk: Disk,
    picking: Option<(bool, bool)>,
    uris: Vec<String>,
    sync_revocations: bool,
    error: String,
    sync_ime: bool,
    changed: bool,
    loading: Option<(DocumentId, std::time::Instant)>,
    loaded_ms: Option<u64>,
}

#[cfg(target_env = "ohos")]
fn system_fonts() -> FontSet {
    use cpui_render::FontSpec::Path;
    let chinese = Path("/system/fonts/HarmonyOS_Sans_SC.ttf".into());
    let emoji = Path("/system/fonts/HMOSColorEmojiCompat.ttf".into());
    let mut fonts = FontSet::default();
    fonts.mono = vec![
        Path("/system/fonts/NotoSansMono[wdth,wght].ttf".into()),
        chinese.clone(),
        emoji.clone(),
    ];
    fonts.ui = vec![
        Path("/system/fonts/HarmonyOS_Sans.ttf".into()),
        chinese,
        emoji,
    ];
    fonts
}

#[cfg(not(target_env = "ohos"))]
fn system_fonts() -> FontSet {
    FontSet::default()
}

impl Session {
    fn new(folder: &Path, dark: bool) -> Result<Self, String> {
        #[cfg(target_env = "ohos")]
        {
            winc_config::files::set_application_dir(folder).map_err(|e| e.to_string())?;
            crate::init_remote_ui();
        }
        let mut recovery = Recovery::open(folder)?;
        #[cfg(target_env = "ohos")]
        winc_backend::fs::set_document_backup_dir(folder).map_err(|e| e.to_string())?;
        let path = folder.join("config.json");
        let (config, _) = Config::load_from(&path);
        #[cfg(target_env = "ohos")]
        crate::app::remote::hosts::install(&config);
        let disk = recovery.prepare_access(config.restore_folder != Some(false));
        if let Some(choice) = &config.language
            && !matches!(choice, winc_i18n::LocaleChoice::Auto)
        {
            winc_i18n::set_locale(choice.resolve());
        }
        let mut desktop =
            Embedded::new(config, Some(path), system_fonts()).map_err(|e| e.to_string())?;
        desktop.theme(dark);
        Ok(Self {
            desktop,
            uris: recovery.uris(),
            disk,
            recovery: Some(recovery),
            sync_revocations: true,
            picking: None,
            error: String::new(),
            sync_ime: true,
            changed: false,
            loading: None,
            loaded_ms: None,
        })
    }

    fn apply(&mut self, event: Event) -> Result<(), String> {
        match event {
            Event::Boot { dark, .. } => {
                self.desktop.theme(dark);
                self.sync_revocations = true;
                if let Some(recovery) = &self.recovery {
                    self.uris = recovery.uris();
                }
            }
            Event::Restore { grants } => self.restore(grants)?,
            Event::Checkpoint { wait } => {
                if wait {
                    self.desktop.wait_for_saves();
                }
                self.checkpoint(wait)?;
            }
            Event::Focus { active } => self.desktop.focus(active),
            Event::Theme { dark } => self.desktop.theme(dark),
            Event::Quit => self.desktop.quit(),
            Event::Forget => self.forget()?,
            Event::Revoked { uris } => {
                self.disk.pending_revoke.retain(|uri| !uris.contains(uri));
                self.checkpoint(true)?;
            }
            Event::Picked { grant } => self.picked(grant)?,
            Event::Clipboard { id, success, text } => {
                self.desktop.finish_clipboard(id, success, text)
            }
            Event::Key {
                name,
                ctrl,
                shift,
                alt,
                pressed,
            } => self.desktop.key(&name, ctrl, shift, alt, pressed),
            Event::Edit { name, word, extend } => self.press(&name, word, extend),
            Event::Input { text } => self.desktop.commit(text),
            Event::Preview { text, start, end } => self.preview(text, start, end)?,
            Event::Cancel => self.desktop.preview(String::new()),
            Event::Finish => {
                let text = self.desktop.preedit().to_owned();
                if !text.is_empty() {
                    self.desktop.commit(text);
                }
            }
            Event::Select { start, end } => self.desktop.select(start, end),
            Event::Delete { left, length } => self.delete(left, length),
            Event::Scroll {
                x,
                y,
                dx,
                dy,
                first,
                ctrl,
                shift,
            } => {
                self.desktop.pointer(x, y, None, shift, ctrl);
                self.desktop.scroll(-dx, -dy, first);
            }
            Event::Pointer {
                kind,
                x,
                y,
                button,
                shift,
                ctrl,
            } => {
                let button = match button.as_deref() {
                    Some("right") => PointerButton::Right,
                    Some("middle") => PointerButton::Middle,
                    _ => PointerButton::Left,
                };
                let action = match kind.as_str() {
                    "down" => Some((button, true)),
                    "up" => Some((button, false)),
                    _ => None,
                };
                self.desktop.pointer(x, y, action, shift, ctrl);
            }
            Event::Leave => self.desktop.leave(),
            Event::State | Event::Poll => {}
        }
        Ok(())
    }

    fn dispatch(&mut self, event: Event) -> bool {
        let poll = matches!(event, Event::Poll);
        let checkpoint = matches!(event, Event::Checkpoint { .. });
        let changed = !matches!(
            &event,
            Event::State
                | Event::Poll
                | Event::Boot { .. }
                | Event::Checkpoint { .. }
                | Event::Leave
        ) && !matches!(&event, Event::Pointer{kind,..} if kind == "move");
        let busy = self.desktop.busy();
        if let Err(error) = self.apply(event) {
            self.error = error;
        }
        let draw = self.desktop.pump();
        self.migrate_positions();
        if let Some(doc) = self.desktop.editor().active().filter(|d| d.is_pending()) {
            if !self.loading.is_some_and(|(id, _)| id == doc.id) {
                self.loading = Some((doc.id, std::time::Instant::now()));
            }
        } else if let Some((id, start)) = self.loading.take()
            && self
                .desktop
                .editor()
                .active()
                .is_some_and(|doc| doc.id == id)
        {
            self.loaded_ms = u64::try_from(start.elapsed().as_millis()).ok();
        }
        self.changed |= changed || busy != self.desktop.busy();
        self.sync_ime |= draw || !(poll || checkpoint);
        draw
    }

    fn state(&mut self) -> State {
        let panel = self.desktop.file_panel().map(|request| {
            self.picking = Some((
                matches!(request, FilePanel::Folder),
                matches!(request, FilePanel::Save(_)),
            ));
            let (kind, name) = match request {
                FilePanel::File => ("file", String::new()),
                FilePanel::Folder => ("folder", String::new()),
                FilePanel::Save(name) => ("save", name),
            };
            Panel { kind, name }
        });
        let ime = std::mem::take(&mut self.sync_ime).then(|| {
            let context = self.desktop.ime_context();
            let (x, y, height) = context
                .cursor
                .map_or((0., 0., 16.), |area| (area.x, area.y, area.h));
            Context {
                text: context.text,
                start: context.start,
                end: context.end,
                allowed: context.allowed,
                x,
                y,
                height,
            }
        });
        State {
            delay: self.desktop.delay_ms(),
            loaded_ms: self.loaded_ms.take(),
            ime,
            panel,
            clipboard: self
                .desktop
                .clipboard()
                .map(|(id, text)| Clipboard { id, text }),
            restore: self.recovery.as_ref().is_some_and(Recovery::restoring),
            restore_window: self.desktop.restore_window(),
            uris: std::mem::take(&mut self.uris),
            revoke: if std::mem::take(&mut self.sync_revocations) {
                self.disk.pending_revoke.clone()
            } else {
                Vec::new()
            },
            error: std::mem::take(&mut self.error),
            quit: self.desktop.can_quit(),
            changed: std::mem::take(&mut self.changed),
        }
    }
}

/// 单个鸿蒙窗口的工作区。宿主保留它直到进程退出，表面重建不会丢失编辑状态。
#[derive(Default)]
pub struct Window {
    session: Option<Session>,
    error: String,
}

impl Window {
    /// 处理一个 `ArkTS` 事件。返回真表示应当绘制并提交新帧。
    pub fn dispatch(&mut self, bytes: &[u8]) -> bool {
        let Ok(event) = serde_json::from_slice(bytes) else {
            self.error = winc_i18n::t!("ohos-bad-event").into();
            return false;
        };
        if self.session.is_none()
            && let Event::Boot {
                folder,
                #[cfg(target_env = "ohos")]
                native_libs,
                dark,
                language,
            } = &event
        {
            if let Some(locale) = language.as_deref().and_then(winc_i18n::Locale::matching) {
                winc_i18n::set_locale(locale);
            }
            #[cfg(target_env = "ohos")]
            if native_libs.is_absolute() {
                NATIVE_LIBS.get_or_init(|| native_libs.clone());
            }
            match Session::new(folder, *dark) {
                Ok(session) => self.session = Some(session),
                Err(error) => self.error = error,
            }
        }
        self.session.as_mut().is_some_and(|s| s.dispatch(event))
    }

    /// 尺寸是物理像素。返回缓冲区的有效期截止到宿主再次操作本窗口。
    pub fn draw(&mut self, width: u32, height: u32, density: f32) -> Option<&[u32]> {
        let s = self.session.as_mut()?;
        s.sync_ime = true;
        s.desktop.draw(width, height, density)
    }

    /// 绘制后取出需要同步给宿主的状态和一次性请求。
    pub fn state(&mut self) -> Option<Vec<u8>> {
        let mut state = self
            .session
            .as_mut()
            .map(Session::state)
            .unwrap_or_default();
        if !self.error.is_empty() {
            state.error = std::mem::take(&mut self.error);
        }
        serde_json::to_vec(&state).ok()
    }

    /// 窗口表面被销毁时释放渲染缓冲区。
    pub fn detach(&mut self) {
        if let Some(s) = &mut self.session {
            s.desktop.detach();
        }
    }
}

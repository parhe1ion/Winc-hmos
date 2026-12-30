//! 将同一个桌面窗口交给提供绘图表面和事件循环的宿主。所有布局、命中测试和命令仍由 App 处理。

mod clipboard;
mod files;
mod input;
mod session;

use super::*;
use crate::winc::{Request, WindowProxy};
pub use files::FilePanel;
pub use input::PointerButton;
use std::sync::mpsc::Receiver;
use winc_i18n::t;

#[derive(Default)]
pub(crate) struct Host {
    pub(super) system_theme: Option<Theme>,
    pub(super) fonts: FontSet,
    clipboard: clipboard::Clipboard,
    picker: Option<Pick>,
    panel: Option<FilePanel>,
    files: files::Access,
}

/// 系统窗口中的一个 Winc 工作区。只在创建它的 UI 线程上使用。
pub struct Embedded {
    app: Box<App>,
    events: Receiver<UserEvent>,
    fonts: FontSet,
    surface: Option<(u32, u32, f32)>,
    wake: Option<Instant>,
}

impl Embedded {
    /// 用宿主提供的字体、设置和私有配置路径创建工作区，不创建原生窗口或第二个事件循环。
    ///
    /// # Errors
    ///
    /// 字体加载失败时返回渲染器错误。
    pub fn new(
        mut config: Config,
        path: Option<PathBuf>,
        fallback: FontSet,
    ) -> Result<Self, cpui_render::Error> {
        App::limit_embedded_services(&mut config);
        winc_keymap::install_from(&config);
        let fonts = lifecycle::appearance::embedded_fonts(&config, &fallback);
        let (proxy, events) = WindowProxy::embedded();
        let mut app = Box::new(App::new(
            Editor::for_authorized_files(),
            Some(proxy),
            Bench::from_env(),
            config,
            FontSystem::new(&fonts)?,
            Arc::new(Themes::built_in()),
        ));
        app.store.config_path = path;
        app.host = Some(Host {
            fonts: fallback,
            ..Host::default()
        });
        app.window.focused = true;
        Ok(Self {
            app,
            events,
            fonts,
            surface: None,
            wake: None,
        })
    }

    /// 工作区的文档和目录。
    pub fn editor(&self) -> &Editor {
        &self.app.editor
    }

    /// 恢复工作区时装入草稿和位置。交互中的文档修改通过按键和输入法事件执行。
    pub fn editor_mut(&mut self) -> &mut Editor {
        &mut self.app.editor
    }

    /// 接收后台结果，推进搜索、目录索引、动画和光标闪烁。返回本轮是否需要重绘。
    pub fn pump(&mut self) -> bool {
        let app = &mut *self.app;
        // 一轮内给输入和绘制留出机会，未取的消息在下一轮继续。
        for event in self.events.try_iter().take(128) {
            app.handle_event(event);
            app.settle_focus();
        }
        for request in app.link.shared.take_requests() {
            match request {
                Request::NewWindow(_) | Request::NewWindowFile(_) => app.flash(t!(
                    "common-action-unavailable",
                    action = t!("cmd-new-window")
                )),
                Request::OpenOutside(path) => app.open_path(&path),
                Request::Moved(from, to) => app.moved_elsewhere(&from, &to),
                _ => {}
            }
        }
        app.settle_focus();
        // 桌面端由多窗口事件循环统一回收空闲服务，并投递会话解除等消息。
        let hub = app.lsp_hub();
        let idle = hub.borrow_mut().stop_idle(Instant::now());
        if hub.borrow().has_mail(app.lsp_owner()) {
            app.receive_lsp();
        }
        self.wake = app.tick().into_iter().chain(idle).min();
        app.frame.dirty
    }

    /// 下一轮事件的建议等待时间。外层没有系统消息代理时亦需定期接收后台结果。
    pub fn delay_ms(&self) -> u64 {
        if self.app.frame.dirty {
            return 16;
        }
        let wake = self.wake.into_iter().chain(self.app.frame.next_frame).min();
        wake.map_or(80, |at| {
            u64::try_from(at.saturating_duration_since(Instant::now()).as_millis())
                .unwrap_or(80)
                .clamp(8, 80)
        })
    }

    /// 绘制一帧。尺寸为物理像素，返回连续的像素行，借用期间宿主可以复制到系统缓冲区。
    pub fn draw(&mut self, width: u32, height: u32, density: f32) -> Option<&[u32]> {
        if !density.is_finite()
            || !(0.5..=8.0).contains(&density)
            || width == 0
            || height == 0
            || width.checked_mul(height)? > 32 * 1024 * 1024
        {
            return None;
        }
        let app = &mut *self.app;
        if self.surface != Some((width, height, density)) {
            // CPUI 对逻辑尺寸乘缩放后向下取整，取物理像素中心消除非整数缩放的舍入误差。
            let logical = |px: u32| (px as f32 + 0.5) / density;
            let mut renderer = Renderer::offscreen_with(
                logical(width),
                logical(height),
                density,
                app.palette.frame_bg,
                &self.fonts,
            )
            .ok()?;
            renderer.set_font_system(app.frame.fonts.clone());
            #[cfg(test)]
            let renderer = super::snapshot::OffscreenRenderer::unpooled(renderer);
            app.frame.renderer = Some(renderer);
            self.surface = Some((width, height, density));
            app.sync_zoom();
            app.relayout();
            app.request_redraw();
        }
        app.redraw();
        let image = app.frame.renderer.as_ref()?.snapshot()?;
        (image.width == width && image.height == height).then_some(&image.pixels)
    }

    /// 只释放绘图表面，保留窗口中的标签、选区和未保存的修改。
    pub fn detach(&mut self) {
        self.app.frame.renderer = None;
        self.surface = None;
    }

    /// 系统外观变化。仅在设置为跟随系统时改变配色。
    pub fn theme(&mut self, dark: bool) {
        let theme = if dark { Theme::Dark } else { Theme::Light };
        if let Some(host) = &mut self.app.host {
            host.system_theme = Some(theme);
        }
        self.app.system_theme_changed(theme);
    }

    /// 通知窗口焦点变化，重新检查磁盘内容或结束输入。
    pub fn focus(&mut self, focused: bool) {
        if !focused {
            self.app.cancel_clipboard_target();
            self.app.on_ime(winit::event::Ime::Disabled);
            self.app.reset_embedded_keys();
        }
        self.app.focus_changed(focused);
    }

    /// 取出一条系统剪贴板请求。有文本时写入，其他情况读取。
    pub fn clipboard(&mut self) -> Option<(u64, Option<String>)> {
        self.app.take_clipboard_request()
    }

    /// 交回系统剪贴板结果。
    pub fn finish_clipboard(&mut self, id: u64, success: bool, text: Option<String>) {
        self.app.finish_clipboard(id, success, text);
    }
}

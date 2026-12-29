//! 键盘事件的共享表示和桌面窗口的事件转换。

use super::*;
use winit::keyboard::SmolStr;
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;

/// 桌面窗口和嵌入宿主共用的按键。快捷键使用去掉修饰键的键值，文字输入使用实际提交的文本。
#[derive(Clone)]
pub(in crate::app) struct KeyEvent {
    pub logical_key: Key,
    pub plain: Key,
    pub physical_key: PhysicalKey,
    pub location: KeyLocation,
    pub state: ElementState,
    pub repeat: bool,
    pub text: Option<SmolStr>,
}

/// 返回美式布局上按住 `Shift` 时字符 `c` 所在的键产生的字符。
pub(in crate::app) fn us_shifted(c: char) -> char {
    const PLAIN: &str = "`1234567890-=[]\\;',./";
    const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
    match PLAIN.find(c) {
        Some(index) => SHIFTED[index..].chars().next().unwrap_or(c),
        None => c.to_ascii_uppercase(),
    }
}

impl App {
    /// 处理键盘事件 `event`。先处理拖动与浮层，再按键位表和焦点分发。
    ///
    /// 要退出时置 `Closing::quit_requested`，由应用层结束事件循环。
    pub(in crate::app) fn on_key(&mut self, event: &winit::event::KeyEvent) {
        self.dispatch_key(&KeyEvent {
            logical_key: event.logical_key.clone(),
            plain: event.key_without_modifiers(),
            physical_key: event.physical_key,
            location: event.location,
            state: event.state,
            repeat: event.repeat,
            text: event.text.clone(),
        });
    }
}

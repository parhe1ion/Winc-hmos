//! 鸿蒙 PC 原生窗口的 C 接口。工作区和绘制逻辑由 winc-app 管理。

use std::cell::RefCell;
use std::ffi::{CString, c_char};
use std::ptr;
use winc_app::ohos::Window;

thread_local! {
    static WINDOW: RefCell<Window> = RefCell::default();
    static REPLY: RefCell<CString> = RefCell::default();
}

// C++ 在 UI 线程同步复制像素和状态。下次进入 Rust 后指针可能失效。
#[allow(unsafe_code, reason = "向鸿蒙原生窗口导出 C 接口")]
#[unsafe(no_mangle)]
extern "C" fn winc_draw(width: u32, height: u32, density: f32) -> *const u32 {
    WINDOW.with_borrow_mut(|window| {
        window
            .draw(width, height, density)
            .map_or(ptr::null(), <[u32]>::as_ptr)
    })
}

#[allow(unsafe_code, reason = "接收 ArkTS 传来的 UTF-8 事件")]
#[unsafe(no_mangle)]
unsafe extern "C" fn winc_dispatch(data: *const u8, len: usize) -> bool {
    if data.is_null() || len > isize::MAX as usize {
        return false;
    }
    // SAFETY: C++ 传入当前调用内有效的 std::string 缓冲区，长度是实际写入的 UTF-8 字节数。
    let bytes = unsafe { std::slice::from_raw_parts(data, len) };
    WINDOW.with_borrow_mut(|window| window.dispatch(bytes))
}

#[allow(unsafe_code, reason = "向 ArkTS 返回 UTF-8 状态")]
#[unsafe(no_mangle)]
extern "C" fn winc_state() -> *const c_char {
    let Some(value) = WINDOW
        .with_borrow_mut(Window::state)
        .and_then(|json| CString::new(json).ok())
    else {
        return ptr::null();
    };
    REPLY.with_borrow_mut(|reply| {
        *reply = value;
        reply.as_ptr()
    })
}

#[allow(unsafe_code, reason = "与鸿蒙窗口的生命周期同步")]
#[unsafe(no_mangle)]
extern "C" fn winc_release() {
    WINDOW.with_borrow_mut(Window::detach);
}

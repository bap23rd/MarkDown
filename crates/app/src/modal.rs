//! Showing a Windows dialog from inside an event handler.
//!
//! A repaint asked for while the handler is busy is put straight back by winit,
//! over and over. Windows waits for a quiet moment to show a dialog, so none
//! comes: the prompt stays invisible and the window stays locked. While a dialog
//! is up, repaints are therefore answered here and never reach winit.

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

type Procedure = unsafe extern "system" fn(isize, u32, usize, isize, usize, usize) -> isize;

#[link(name = "comctl32")]
unsafe extern "system" {
    fn SetWindowSubclass(window: isize, with: Procedure, id: usize, data: usize) -> i32;
    fn RemoveWindowSubclass(window: isize, with: Procedure, id: usize) -> i32;
    fn DefSubclassProc(window: isize, message: u32, w: usize, l: isize) -> isize;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn ValidateRect(window: isize, rect: *const u8) -> i32;
}

unsafe extern "system" fn hold(
    window: isize,
    message: u32,
    w: usize,
    l: isize,
    _: usize,
    _: usize,
) -> isize {
    const WM_PAINT: u32 = 0x000F;
    // SAFETY: passes on, or answers, what Windows has just given us.
    unsafe {
        if message == WM_PAINT {
            ValidateRect(window, std::ptr::null());
            return 0;
        }
        DefSubclassProc(window, message, w, l)
    }
}

/// Run `dialog`, which belongs to `window`.
pub fn modal<T>(window: &Window, dialog: impl FnOnce() -> T) -> T {
    let handle = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(handle)) => handle.hwnd.get(),
        _ => return dialog(),
    };
    // SAFETY: the window is alive, and this is the thread that owns it.
    unsafe { SetWindowSubclass(handle, hold, 1, 0) };
    let answer = dialog();
    // SAFETY: as above.
    unsafe { RemoveWindowSubclass(handle, hold, 1) };
    window.request_redraw();
    answer
}

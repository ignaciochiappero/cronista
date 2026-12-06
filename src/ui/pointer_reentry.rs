//! Keeps clicks from being lost when the cursor comes back to the window at the pixel it left
//! from.
//!
//! On Windows, winit ignores a mouse move to the position it saw last, and it keeps that position
//! after the cursor leaves the window. egui-winit forgets the pointer when the cursor leaves, and
//! it drops button presses until a move says where the pointer is. So when the window came back
//! under a cursor that had not moved (for example when it was restored after being minimized),
//! clicks did nothing until the mouse moved.
//!
//! So once the pointer has left, the window is sent a mouse move far outside it
//! ([`forget_cursor_position`]), and the next real move never looks like a repeat. egui is told
//! that the pointer is gone instead of seeing that far position ([`on_raw_input`]).

/// Where the far mouse move goes, in physical pixels from the window's top-left corner, on both
/// axes. No cursor is ever there, and it fits the signed 16-bit coordinates of a mouse move.
pub const FAR_OUTSIDE: i16 = -32000;

/// A move with both coordinates at or below this many points is the far move: it is where
/// [`FAR_OUTSIDE`] lands at up to 500 % display scaling, and no real cursor is that far above and
/// to the left of the window.
const FAR_OUTSIDE_POINTS: f32 = FAR_OUTSIDE as f32 / 5.0;

/// The `lParam` of a mouse move to [`FAR_OUTSIDE`]: x in the low word and y in the high word.
pub fn far_outside_lparam() -> isize {
    let word = FAR_OUTSIDE as u16 as isize;
    (word << 16) | word
}

/// Call from `App::raw_input_hook`. Turns the far mouse move into [`egui::Event::PointerGone`],
/// and returns whether the pointer left the window in this input.
pub fn on_raw_input(raw: &mut egui::RawInput) -> bool {
    let left = raw
        .events
        .iter()
        .any(|event| matches!(event, egui::Event::PointerGone));
    for event in &mut raw.events {
        if matches!(event, egui::Event::PointerMoved(pos)
            if pos.x <= FAR_OUTSIDE_POINTS && pos.y <= FAR_OUTSIDE_POINTS)
        {
            *event = egui::Event::PointerGone;
        }
    }
    left
}

/// Call from `App::logic` once the pointer has left the window: sends the window the far mouse
/// move, so winit forgets where the cursor was. Does nothing while the cursor is over the window,
/// or while a mouse button is held, because a drag that left the window still reports where the
/// cursor is.
#[cfg(windows)]
pub fn forget_cursor_position(frame: &eframe::Frame) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, PostMessageW, WindowFromPoint, WM_MOUSEMOVE,
    };

    let Ok(handle) = frame.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut std::ffi::c_void);

    // SAFETY: these calls only read the cursor and the mouse buttons, and post a message to this
    // app's own window.
    unsafe {
        let mut cursor = POINT::default();
        if GetCursorPos(&mut cursor).is_err() || WindowFromPoint(cursor) == hwnd {
            return;
        }
        let button_held = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
            .iter()
            .any(|key| GetAsyncKeyState(i32::from(key.0)) < 0);
        if button_held {
            return;
        }
        let _ = PostMessageW(hwnd, WM_MOUSEMOVE, WPARAM(0), LPARAM(far_outside_lparam()));
    }
}

/// Only Windows needs this.
#[cfg(not(windows))]
pub fn forget_cursor_position(_frame: &eframe::Frame) {}

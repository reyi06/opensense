//! What the main window does that windows-reactor leaves to the app, through a subclass of its window procedure:
//!
//! - Closing it (the close button, Alt+F4, the taskbar) asks the app ([`crate::app::Msg::CloseRequested`]), which hides
//!   the window to the notification area or quits. Once the app is quitting, the window closes normally.
//! - Showing and hiding it tells the app, which shows important notices as toasts only while it is hidden.
//! - In a start into the notification area ([`super::hidden_start`]) the window is hidden the moment it is first shown.

use std::cell::{Cell, RefCell};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_F11};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOTOWNER, GWL_STYLE, GetAncestor, GetForegroundWindow, GetWindowLongPtrW, GetWindowPlacement, HWND_NOTOPMOST,
    HWND_TOPMOST, IsIconic, IsWindowVisible, SIZE_MAXIMIZED, SIZE_MINIMIZED, SIZE_RESTORED, SW_HIDE, SW_RESTORE,
    SW_SHOW, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, ShowWindow, WINDOWPLACEMENT, WM_CLOSE, WM_KEYDOWN,
    WM_NCDESTROY, WM_SHOWWINDOW, WM_SIZE, WM_SYSKEYDOWN, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};

use crate::app::{Msg, send};

const SUBCLASS_ID: usize = 0x4F53; // "OS"

thread_local! {
    static EXITING: Cell<bool> = const { Cell::new(false) };
    static WINDOW: Cell<isize> = const { Cell::new(0) };
    /// Borderless fullscreen is on, with the style and placement the window had before it.
    static FULLSCREEN: Cell<bool> = const { Cell::new(false) };
    static SAVED: RefCell<Option<(isize, WINDOWPLACEMENT)>> = const { RefCell::new(None) };
}

/// Borderless fullscreen ("windowed fullscreen"): the window fills its monitor with no title bar or frame, and is
/// still a normal window. F11 toggles it; Escape leaves it.
pub fn set_fullscreen(hwnd: isize, on: bool) {
    let window = HWND(hwnd as *mut _);
    unsafe {
        if FULLSCREEN.with(Cell::get) == on {
            return;
        }
        FULLSCREEN.with(|state| state.set(on));
        if on {
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            let _ = GetWindowPlacement(window, &mut placement);
            let style = GetWindowLongPtrW(window, GWL_STYLE);
            SAVED.with(|saved| *saved.borrow_mut() = Some((style, placement)));
            let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                let area = info.rcMonitor;
                let borderless =
                    (style & !(WS_OVERLAPPEDWINDOW.0 as isize)) | WS_POPUP.0 as isize | WS_VISIBLE.0 as isize;
                SetWindowLongPtrW(window, GWL_STYLE, borderless);
                let _ = SetWindowPos(
                    window,
                    Some(HWND_TOPMOST),
                    area.left,
                    area.top,
                    area.right - area.left,
                    area.bottom - area.top,
                    SWP_FRAMECHANGED | SWP_SHOWWINDOW,
                );
            }
        } else if let Some((style, placement)) = SAVED.with(|saved| saved.borrow_mut().take()) {
            SetWindowLongPtrW(window, GWL_STYLE, style);
            let _ = SetWindowPlacement(window, &placement);
            let _ = SetWindowPos(
                window,
                Some(HWND_NOTOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
            let _ = SetForegroundWindow(window);
        }
    }
}

/// Subclasses the main window (once).
pub fn install(hwnd: isize) {
    if WINDOW.with(|window| window.replace(hwnd)) == hwnd {
        return;
    }
    let window = HWND(hwnd as *mut _);
    unsafe {
        if !SetWindowSubclass(window, Some(procedure), SUBCLASS_ID, 0).as_bool() {
            log::error!("Could not subclass the main window: closing it will quit the app");
        }
    }
    super::hidden_start::window_created(window);
    let visible = !super::hidden_start::is_active()
        && unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() };
    send(Msg::WindowVisibility(visible));
}

/// From now on the window closes when asked: the app is quitting.
pub fn set_exiting() {
    EXITING.with(|exiting| exiting.set(true));
}

/// Shows the window from the notification area (or a minimized one) and brings it to the front.
pub fn show(hwnd: isize) {
    let window = HWND(hwnd as *mut _);
    unsafe {
        if IsIconic(window).as_bool() {
            _ = ShowWindow(window, SW_RESTORE);
        } else if !IsWindowVisible(window).as_bool() {
            _ = ShowWindow(window, SW_SHOW);
        }
        // Windows may refuse the foreground under its focus-stealing rules (it flashes the taskbar button instead).
        _ = SetForegroundWindow(window);
    }
}

/// Hides the window to the notification area.
pub fn hide(hwnd: isize) {
    unsafe {
        _ = ShowWindow(HWND(hwnd as *mut _), SW_HIDE);
    }
}

/// The window is open on screen (not hidden, cloaked for a hidden start, or minimized) and in the foreground.
pub fn is_foreground(hwnd: isize) -> bool {
    if super::hidden_start::is_active() {
        return false;
    }
    let window = HWND(hwnd as *mut _);
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return false;
        }
        let fg = GetForegroundWindow();
        fg == window || (!fg.0.is_null() && GetAncestor(fg, GA_ROOTOWNER) == window)
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    match message {
        WM_CLOSE if !EXITING.with(Cell::get) => {
            send(Msg::CloseRequested);
            return LRESULT(0);
        }
        WM_SHOWWINDOW => {
            let visible = wparam.0 != 0;
            if !(visible && super::hidden_start::hide_on_show(hwnd)) {
                let visible = visible && !unsafe { IsIconic(hwnd) }.as_bool();
                send(Msg::WindowVisibility(visible));
            }
        }
        WM_SIZE => match wparam.0 as u32 {
            SIZE_MINIMIZED => send(Msg::WindowVisibility(false)),
            SIZE_RESTORED | SIZE_MAXIMIZED => {
                let visible = !super::hidden_start::is_active() && unsafe { IsWindowVisible(hwnd) }.as_bool();
                send(Msg::WindowVisibility(visible));
            }
            _ => {}
        },
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let key = wparam.0 as u32;
            if key == VK_F11.0 as u32 {
                send(Msg::ToggleFullscreen);
                return LRESULT(0);
            }
            if key == VK_ESCAPE.0 as u32 && FULLSCREEN.with(Cell::get) {
                send(Msg::ExitFullscreen);
                return LRESULT(0);
            }
        }
        WM_NCDESTROY => unsafe {
            FULLSCREEN.with(|state| state.set(false));
            SAVED.with(|saved| {
                let _ = saved.borrow_mut().take();
            });
            _ = RemoveWindowSubclass(hwnd, Some(procedure), SUBCLASS_ID);
        },
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, message, wparam, lparam) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::message_window::{MessageWindow, WindowOptions};

    #[test]
    fn hidden_window_and_active_hidden_start_are_not_foreground() {
        assert!(!is_foreground(0));

        let hidden = MessageWindow::new(
            "OpenSense.TestHiddenWindow",
            WindowOptions {
                message_only: false,
                ..Default::default()
            },
            |_, _, _, _| None,
        )
        .unwrap();
        assert!(!is_foreground(hidden.hwnd().0 as isize));

        // Even for a visible foreground window, a pending hidden start counts as not foreground.
        let foreground = unsafe { GetForegroundWindow() };
        super::super::hidden_start::begin();
        assert!(super::super::hidden_start::is_active());
        assert!(!is_foreground(foreground.0 as isize));
        super::super::hidden_start::cancel();
        assert!(!super::super::hidden_start::is_active());
    }
}

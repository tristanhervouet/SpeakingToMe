//! The floating microphone button: a small always-on-top window that can be
//! dragged anywhere. A click starts or finishes a hands-free dictation.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::{AppHandle, LogicalSize, Manager, PhysicalPosition, WindowEvent};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow, STYLESTRUCT,
    WM_NCACTIVATE, WM_NCPAINT, WM_STYLECHANGING,
    WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU,
    WS_THICKFRAME,
};

/// Logical size of the button window (the button itself is 16 px smaller).
fn window_size(size: &str) -> f64 {
    match size {
        "small" => 52.0,
        "large" => 80.0,
        _ => 64.0,
    }
}

use crate::AppState;

const LABEL: &str = "bubble";

/// Frame styles that would give the window a title bar.
const FRAME: u32 = WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0;

/// Keeps Windows from drawing a title bar over the button: the window
/// library puts the frame styles back from time to time, and Windows then
/// paints the caption when the button is hovered or clicked.
unsafe extern "system" fn no_frame_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
    unsafe {
        match msg {
            WM_STYLECHANGING if wp.0 as i32 == GWL_STYLE.0 => {
                let s = &mut *(lp.0 as *mut STYLESTRUCT);
                s.styleNew &= !FRAME;
                DefSubclassProc(h, msg, wp, lp)
            }
            // -1: change the activation state without painting the frame.
            WM_NCACTIVATE => DefSubclassProc(h, msg, wp, LPARAM(-1)),
            WM_NCPAINT => LRESULT(0),
            _ => DefSubclassProc(h, msg, wp, lp),
        }
    }
}

/// Counts moves, so only the last one of a drag is saved.
static MOVES: AtomicU64 = AtomicU64::new(0);

fn hwnd(app: &AppHandle) -> Option<HWND> {
    let w = app.get_webview_window(LABEL)?;
    Some(HWND(w.hwnd().ok()?.0 as isize as *mut _))
}

pub fn raw_hwnd(app: &AppHandle) -> Option<isize> {
    hwnd(app).map(|h| h.0 as isize)
}

pub fn setup(app: &AppHandle) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    if let Some(h) = hwnd(app) {
        make_frameless_tool(h);
    }
    let handle = app.clone();
    w.on_window_event(move |e| {
        if let WindowEvent::Moved(p) = e {
            let n = MOVES.fetch_add(1, Ordering::Relaxed) + 1;
            let (app, pos) = (handle.clone(), (p.x, p.y));
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(700));
                if MOVES.load(Ordering::Relaxed) == n {
                    save_position(&app, pos);
                }
            });
        }
    });
    apply(app);
}

/// A small always-on-top window that never takes the activation and never
/// shows a title bar (the floating button, the microphone menu).
pub fn make_frameless_tool(h: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let add = (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize;
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex | add);
        // Without these frame styles Windows allows a window narrower
        // than a title bar (it was forced to about 130 px wide).
        let style = GetWindowLongPtrW(h, GWL_STYLE);
        SetWindowLongPtrW(h, GWL_STYLE, style & !(FRAME as isize));
        if !SetWindowSubclass(h, Some(no_frame_proc), 1, 0).as_bool() {
            crate::log::write("frameless window: subclass failed");
        }
        // Make Windows drop the old frame, otherwise it can still paint
        // a title bar with the window title behind the button.
        let _ = SetWindowTextW(h, windows::core::w!(""));
        let _ = SetWindowPos(
            h,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

fn save_position(app: &AppHandle, pos: (i32, i32)) {
    let st = app.state::<Arc<AppState>>();
    let mut s = st.settings.lock().unwrap();
    if s.floating_button && s.button_position != Some(pos) {
        s.button_position = Some(pos);
        let _ = s.save(&st.dir.join("settings.json"));
    }
}

/// Default place: bottom centre of the main screen, just under the pill.
fn default_position(app: &AppHandle) -> Option<PhysicalPosition<i32>> {
    let w = app.get_webview_window(LABEL)?;
    let m = w.primary_monitor().ok()??;
    let size = w.outer_size().ok()?;
    let area = m.work_area();
    let margin = (6.0 * m.scale_factor()) as i32;
    Some(PhysicalPosition::new(
        area.position.x + (area.size.width as i32 - size.width as i32) / 2,
        area.position.y + area.size.height as i32 - size.height as i32 - margin,
    ))
}

/// A saved position is used only if it is still on a screen.
fn on_screen(app: &AppHandle, (x, y): (i32, i32)) -> bool {
    app.available_monitors().unwrap_or_default().iter().any(|m| {
        let (p, s) = (m.position(), m.size());
        x >= p.x && y >= p.y && x < p.x + s.width as i32 - 20 && y < p.y + s.height as i32 - 20
    })
}

/// Shows or hides the button according to the settings.
pub fn apply(app: &AppHandle) {
    let (show, saved, size) = {
        let st = app.state::<Arc<AppState>>();
        let s = st.settings.lock().unwrap();
        (s.floating_button, s.button_position, window_size(&s.button_size))
    };
    let (Some(w), Some(h)) = (app.get_webview_window(LABEL), hwnd(app)) else { return };
    if !show {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
        return;
    }
    let _ = w.set_size(LogicalSize::new(size, size));
    let pos = saved
        .filter(|p| on_screen(app, *p))
        .map(|(x, y)| PhysicalPosition::new(x, y))
        .or_else(|| default_position(app));
    if let Some(p) = pos {
        let _ = w.set_position(p);
    }
    unsafe {
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
    }
}

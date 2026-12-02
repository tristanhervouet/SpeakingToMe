//! The recording pill: a small always-on-top window at the bottom of the
//! screen. It must never take the focus, or the paste would land in it.
//!
//! The window is shown and hidden with Win32 calls (Tauri's own calls would
//! activate it), so the web view must be told separately; otherwise, after
//! a long time hidden, it could stay asleep and the pill showed nothing.
//! As a safety net, each show is checked: if the page does not answer, it
//! is reloaded.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, IsWindowVisible, SW_HIDE, SW_SHOWNOACTIVATE, SetWindowLongPtrW, ShowWindow,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

const LABEL: &str = "pill";
/// Gap between the pill and the bottom of the work area (logical pixels),
/// leaving room for the floating button under it.
const BOTTOM_GAP: f64 = 84.0;
/// Time the page has to answer a show before it is reloaded.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(2000);

/// Number of shows, and the last one the page answered.
static SHOWS: AtomicU64 = AtomicU64::new(0);
static ANSWERED: AtomicU64 = AtomicU64::new(0);

fn hwnd(app: &AppHandle) -> Option<HWND> {
    let w = app.get_webview_window(LABEL)?;
    let raw = w.hwnd().ok()?.0 as isize;
    Some(HWND(raw as *mut _))
}

/// Makes the pill non-activating and click-through. Called once at startup.
pub fn setup(app: &AppHandle) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    let _ = w.set_ignore_cursor_events(true);
    if let Some(h) = hwnd(app) {
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let add = (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0) as isize;
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex | add);
        }
    }
}

/// Bottom centre of the monitor under the mouse cursor.
fn place(app: &AppHandle) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| w.primary_monitor().ok().flatten());
    let (Some(m), Ok(size)) = (monitor, w.outer_size()) else { return };
    let area = m.work_area();
    let x = area.position.x + (area.size.width as i32 - size.width as i32) / 2;
    let y = area.position.y + area.size.height as i32 - size.height as i32 - (BOTTOM_GAP * m.scale_factor()) as i32;
    let _ = w.set_position(PhysicalPosition::new(x, y));
}

/// Tells the web view whether it is on screen, so it renders again.
fn set_webview_visible(app: &AppHandle, visible: bool) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    let _ = w.with_webview(move |wv| unsafe {
        if let Err(e) = wv.controller().SetIsVisible(visible) {
            crate::log::write(format!("pill: SetIsVisible({visible}) failed: {e}"));
        }
    });
}

pub fn show(app: &AppHandle) {
    place(app);
    let Some(h) = hwnd(app) else { return };
    let already = unsafe { IsWindowVisible(h).as_bool() };
    unsafe {
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
    }
    if already {
        return;
    }
    set_webview_visible(app, true);
    let n = SHOWS.fetch_add(1, Ordering::Relaxed) + 1;
    let _ = app.emit_to(LABEL, "pill-ping", n);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(ANSWER_TIMEOUT);
        let still_shown = hwnd(&app).is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() });
        if SHOWS.load(Ordering::Relaxed) == n && ANSWERED.load(Ordering::Relaxed) < n && still_shown {
            crate::log::write("pill: page did not answer, reloading it");
            if let Some(w) = app.get_webview_window(LABEL) {
                let _ = w.reload();
            }
        }
    });
}

pub fn hide(app: &AppHandle) {
    if let Some(h) = hwnd(app) {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
    set_webview_visible(app, false);
}

/// The page received the ping of show number `n`.
pub fn answered(n: u64) {
    ANSWERED.fetch_max(n, Ordering::Relaxed);
}

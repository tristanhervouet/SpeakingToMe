//! The recording pill: a small always-on-top window at the bottom of the
//! screen. It must never take the focus, or the paste would land in it.
//!
//! The window is shown and hidden with Win32 calls (Tauri's own calls would
//! activate it), so the web view must be told separately; otherwise, after
//! a long time hidden, it could stay asleep and the pill showed nothing.
//! As a safety net, each show is checked: if the page does not answer, it
//! is reloaded. Each show also puts the pill back above all windows.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};

use crate::caret::Target;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, IsWindowVisible, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

const LABEL: &str = "pill";
/// Gap between the pill and the bottom of the work area (logical pixels),
/// leaving room for the floating button under it.
const BOTTOM_GAP: f64 = 84.0;
/// Time the page has to answer a show before it is reloaded.
const ANSWER_TIMEOUT: Duration = Duration::from_millis(2000);
/// Fields up to this height (logical pixels) count as small.
const SMALL_FIELD: f64 = 160.0;
/// Gap between the field and the pill window (logical pixels; the window
/// has a transparent margin of 6 px around the pill).
const FIELD_GAP: f64 = 2.0;

/// Number of shows, and the last one the page answered.
static SHOWS: AtomicU64 = AtomicU64::new(0);
static ANSWERED: AtomicU64 = AtomicU64::new(0);

fn hwnd(app: &AppHandle) -> Option<HWND> {
    let w = app.get_webview_window(LABEL)?;
    let raw = w.hwnd().ok()?.0 as isize;
    Some(HWND(raw as *mut _))
}

/// The bubble that shows a correction before it is applied: it takes clicks
/// but never the focus, so the text stays selected in the app.
const PROPOSAL: &str = "proposal";

fn proposal_hwnd(app: &AppHandle) -> Option<HWND> {
    let w = app.get_webview_window(PROPOSAL)?;
    Some(HWND(w.hwnd().ok()?.0))
}

/// Shows the correction bubble, `height` logical pixels high, next to the field.
pub fn show_proposal(app: &AppHandle, target: Option<Target>, height: f64) {
    let (Some(w), Some(h)) = (app.get_webview_window(PROPOSAL), proposal_hwnd(app)) else { return };
    let _ = w.set_size(tauri::LogicalSize::new(PROPOSAL_WIDTH, height));
    let s = w.scale_factor().unwrap_or(1.0);
    let (pw, ph) = ((PROPOSAL_WIDTH * s) as i32, (height * s) as i32);
    match target.and_then(|t| next_to(app, &t, pw, ph)) {
        Some((x, y)) => {
            let _ = w.set_position(PhysicalPosition::new(x, y));
        }
        None => {
            if let Some(m) = w.primary_monitor().ok().flatten() {
                let area = m.work_area();
                let x = area.position.x + (area.size.width as i32 - pw) / 2;
                let y = area.position.y + area.size.height as i32 - ph - (BOTTOM_GAP * m.scale_factor()) as i32;
                let _ = w.set_position(PhysicalPosition::new(x, y));
            }
        }
    }
    show_on_top(h);
}

/// Wakes the bubble's page before it is sent a correction.
pub fn prepare_proposal(app: &AppHandle) {
    set_webview_visible(app, PROPOSAL, true);
}

pub fn hide_proposal(app: &AppHandle) {
    if let Some(h) = proposal_hwnd(app) {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
    set_webview_visible(app, PROPOSAL, false);
}

/// Width of the correction bubble's window (logical pixels).
const PROPOSAL_WIDTH: f64 = 480.0;

/// Makes the pill non-activating and click-through, and the correction
/// bubble non-activating. Called once at startup.
pub fn setup(app: &AppHandle) {
    if let Some(h) = proposal_hwnd(app) {
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize);
        }
    }
    let Some(w) = app.get_webview_window(LABEL) else { return };
    let _ = w.set_ignore_cursor_events(true);
    if let Some(h) = hwnd(app) {
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let add = (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize;
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex | add);
        }
    }
}

/// Shows a window without activating it, above all others. Its place among
/// the always-on-top windows is asked again each time: after a start with
/// Windows, the pill could lose it and show behind the other windows.
pub fn show_on_top(h: HWND) {
    unsafe {
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Where the user is typing, found when the dictation starts.
static TARGET: Mutex<Option<Target>> = Mutex::new(None);

pub fn set_target(target: Option<Target>) {
    *TARGET.lock().unwrap() = target;
}

/// Next to the input field: just under it, or above it when there is no
/// room. Falls back to the bottom centre of the screen.
fn place(app: &AppHandle) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    let Ok(size) = w.outer_size() else { return };
    let (pw, ph) = (size.width as i32, size.height as i32);
    let target = *TARGET.lock().unwrap();
    if let Some((x, y)) = target.and_then(|t| next_to(app, &t, pw, ph)) {
        let _ = w.set_position(PhysicalPosition::new(x, y));
        return;
    }
    let monitor = app
        .cursor_position()
        .ok()
        .and_then(|p| app.monitor_from_point(p.x, p.y).ok().flatten())
        .or_else(|| w.primary_monitor().ok().flatten());
    let Some(m) = monitor else { return };
    let area = m.work_area();
    let x = area.position.x + (area.size.width as i32 - pw) / 2;
    let y = area.position.y + area.size.height as i32 - ph - (BOTTOM_GAP * m.scale_factor()) as i32;
    let _ = w.set_position(PhysicalPosition::new(x, y));
}

/// Position of the pill window next to `t`, if it fits on the screen.
fn next_to(app: &AppHandle, t: &Target, pw: i32, ph: i32) -> Option<(i32, i32)> {
    let probe = t.caret.or(t.field)?;
    let (cx, cy) = ((probe.left + probe.right) / 2, (probe.top + probe.bottom) / 2);
    let m = app.monitor_from_point(cx as f64, cy as f64).ok().flatten()?;
    let s = m.scale_factor();
    // A small field (a search box, a chat box): stay clear of all of it.
    // A large one (a document): stay clear of the line being typed.
    let small = |r: &RECT| (r.bottom - r.top) as f64 <= SMALL_FIELD * s;
    let around = match (t.field, t.caret) {
        (Some(f), _) if small(&f) => f,
        (_, Some(c)) => c,
        _ => return None,
    };
    let area = m.work_area();
    let (top, bottom) = (area.position.y, area.position.y + area.size.height as i32);
    let (left, right) = (area.position.x, area.position.x + area.size.width as i32);
    let gap = (FIELD_GAP * s) as i32;
    let y = if around.bottom + gap + ph <= bottom {
        around.bottom + gap
    } else if around.top - gap - ph >= top {
        around.top - gap - ph
    } else {
        return None;
    };
    // Centred on the text cursor when known, else on the field.
    let anchor_x = match t.caret {
        Some(c) if t.field.is_none_or(|f| c.left >= f.left && c.right <= f.right) => (c.left + c.right) / 2,
        _ => (around.left + around.right) / 2,
    };
    let x = (anchor_x - pw / 2).clamp(left, (right - pw).max(left));
    Some((x, y))
}

/// Tells a web view whether it is on screen, so it renders again.
pub fn set_webview_visible(app: &AppHandle, label: &str, visible: bool) {
    let Some(w) = app.get_webview_window(label) else { return };
    let label = label.to_string();
    let _ = w.with_webview(move |wv| unsafe {
        if let Err(e) = wv.controller().SetIsVisible(visible) {
            crate::log::write(format!("{label}: SetIsVisible({visible}) failed: {e}"));
        }
    });
}

/// The visible pill inside its window (logical pixels: x, y, width, height),
/// as the page reports it.
static BOX: Mutex<Option<[f64; 4]>> = Mutex::new(None);

pub fn set_box(b: [f64; 4]) {
    *BOX.lock().unwrap() = Some(b);
}

/// The visible pill on the screen (physical pixels), when it is shown.
pub fn screen_box(app: &AppHandle) -> Option<RECT> {
    let h = hwnd(app)?;
    let b = (*BOX.lock().unwrap())?;
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).ok()?;
        let s = GetDpiForWindow(h) as f64 / 96.0;
        let left = r.left + (b[0] * s) as i32;
        let top = r.top + (b[1] * s) as i32;
        Some(RECT { left, top, right: left + (b[2] * s) as i32, bottom: top + (b[3] * s) as i32 })
    }
}

/// A hide asked for while the microphone menu is open on the pill: done
/// when the menu closes.
static HIDE_PENDING: AtomicBool = AtomicBool::new(false);

/// The menu opened (true) or closed (false) on the pill.
pub fn hold(app: &AppHandle, held: bool) {
    let _ = app.emit_to(LABEL, "pill-held", held);
    if !held && HIDE_PENDING.swap(false, Ordering::Relaxed) {
        hide(app);
    }
}

pub fn show(app: &AppHandle) {
    HIDE_PENDING.store(false, Ordering::Relaxed);
    if crate::menu::open_on_pill() {
        // The pill stays where it is, under the mouse.
        if let Some(h) = hwnd(app) {
            show_on_top(h);
        }
        return;
    }
    place(app);
    let Some(h) = hwnd(app) else { return };
    let already = unsafe { IsWindowVisible(h).as_bool() };
    show_on_top(h);
    if already {
        return;
    }
    set_webview_visible(app, LABEL, true);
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
    if crate::menu::open_on_pill() {
        HIDE_PENDING.store(true, Ordering::Relaxed);
        return;
    }
    if let Some(h) = hwnd(app) {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
    set_webview_visible(app, LABEL, false);
}

/// The page received the ping of show number `n`.
pub fn answered(n: u64) {
    ANSWERED.fetch_max(n, Ordering::Relaxed);
}

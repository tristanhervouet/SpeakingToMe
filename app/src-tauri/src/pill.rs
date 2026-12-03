//! The recording pill: a small always-on-top window at the bottom of the
//! screen. It must never take the focus, or the paste would land in it.
//!
//! The window is shown and hidden with Win32 calls (Tauri's own calls would
//! activate it), so the web view must be told separately; otherwise, after
//! a long time hidden, it could stay asleep and the pill showed nothing.
//! As a safety net, each show is checked: if the page does not answer, it
//! is reloaded.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition};

use crate::caret::Target;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, IsWindowVisible, SW_HIDE, SW_SHOWNOACTIVATE, SetWindowLongPtrW, ShowWindow,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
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

/// Makes the pill non-activating and click-through, and plans its rebuild.
/// Called once at startup.
pub fn setup(app: &AppHandle) {
    style(app);
    let app = app.clone();
    std::thread::spawn(move || rebuild_when_idle(app));
}

/// Launched with Windows, the pill could stay blank until the app was
/// restarted: its page ran, but nothing reached the screen. The window is
/// built again once the system has settled, when no dictation is under way.
const REBUILD_AFTER: Duration = Duration::from_secs(60);

fn rebuild_when_idle(app: AppHandle) {
    std::thread::sleep(REBUILD_AFTER);
    loop {
        let shown = hwnd(&app).is_some_and(|h| unsafe { IsWindowVisible(h).as_bool() });
        if crate::dictation::current_state().state == "idle" && !shown && !crate::menu::open_on_pill() {
            break;
        }
        std::thread::sleep(Duration::from_secs(5));
    }
    let Some(config) = app.config().app.windows.iter().find(|w| w.label == LABEL).cloned() else { return };
    if let Some(old) = app.get_webview_window(LABEL) {
        let _ = old.destroy();
    }
    // The label is free only once the old window is gone.
    for _ in 0..50 {
        if app.get_webview_window(LABEL).is_none() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    match tauri::WebviewWindowBuilder::from_config(&app, &config).and_then(|b| b.build()) {
        Ok(_) => {
            style(&app);
            crate::log::write("pill: window rebuilt");
        }
        Err(e) => crate::log::write(format!("pill: rebuild failed: {e}")),
    }
}

fn style(app: &AppHandle) {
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
            unsafe {
                let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            }
        }
        return;
    }
    place(app);
    let Some(h) = hwnd(app) else { return };
    let already = unsafe { IsWindowVisible(h).as_bool() };
    unsafe {
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
    }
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

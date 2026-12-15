//! A short visual effect over the text that was just inserted: a highlight
//! that fades out after a dictation; for a correction, the old words are
//! struck out, then the new ones fade in green.
//!
//! The text itself is pasted as usual: the effect is drawn by a transparent,
//! click-through window laid over the field, which never takes the focus.
//! When the field cannot say where the text is, a glow at the cursor stands in.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, SW_HIDE, SetWindowLongPtrW, ShowWindow, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

use crate::caret::{self, Marks};

const LABEL: &str = "flash";
/// The window stays this long after the last effect (the longest one lasts 900 ms).
const LINGER: Duration = Duration::from_millis(1300);
/// Room around the field, so a highlight a little wider than the text shows whole.
const MARGIN: i32 = 12;
/// Lines drawn at most.
const MAX_LINES: usize = 60;

static APP: OnceLock<AppHandle> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(true);
/// Effects shown, so that only the last one hides the window.
static SHOWN: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    /// Dictated text.
    Insert,
    /// Words about to be replaced.
    Old,
    /// Words that replaced them.
    New,
    /// Only the cursor is known.
    Caret,
}

#[derive(Serialize, Clone)]
struct Flash {
    id: u64,
    kind: Kind,
    /// The window's top-left corner and the screen's scale, so the page puts
    /// each line (physical screen pixels) in its place.
    origin: [i32; 2],
    scale: f64,
    lines: Vec<[i32; 4]>,
}

fn hwnd(app: &AppHandle) -> Option<HWND> {
    let w = app.get_webview_window(LABEL)?;
    Some(HWND(w.hwnd().ok()?.0))
}

/// Makes the window click-through and non-activating. Called once at startup.
pub fn setup(app: &AppHandle) {
    let _ = APP.set(app.clone());
    let Some(w) = app.get_webview_window(LABEL) else { return };
    let _ = w.set_ignore_cursor_events(true);
    if let Some(h) = hwnd(app) {
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0) as isize);
        }
    }
    // The page stays awake while hidden, so the first frame is not late.
    crate::pill::set_webview_visible(app, LABEL, true);
}

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed) && APP.get().is_some()
}

/// Waits for the app to have pasted `text`, then finds where it is.
fn measure(text: &str) -> Option<Marks> {
    for wait in [40, 80, 120] {
        std::thread::sleep(Duration::from_millis(wait));
        if let Some(m) = caret::pasted_marks(text) {
            return Some(m);
        }
    }
    None
}

/// After a dictation was pasted. Blocks up to about 250 ms.
pub fn inserted(text: &str) {
    if enabled() {
        after_paste(text, Kind::Insert);
    }
}

/// After a correction was pasted over the selected words.
pub fn replaced(text: &str) {
    if enabled() {
        after_paste(text, Kind::New);
    }
}

fn after_paste(text: &str, kind: Kind) {
    // Words removed, nothing new to show.
    if text.trim().is_empty() {
        return;
    }
    match measure(text) {
        Some(m) => show(kind, &m),
        None => {
            crate::log!("flash: text not found, glow at the cursor");
            if let Some(c) = caret::find().and_then(|t| t.caret) {
                show(Kind::Caret, &Marks { field: None, lines: vec![c] });
            }
        }
    }
}

/// Strikes out the selected words before they are replaced. True if it did:
/// the caller then waits [`STRIKE`] before pasting, so it can be seen.
pub fn removing() -> bool {
    if !enabled() {
        return false;
    }
    match caret::selection_marks() {
        Some(m) => {
            show(Kind::Old, &m);
            true
        }
        None => false,
    }
}

/// Development check, without dictating: `STM_FLASH_TEST=<window title>`
/// pastes a sentence then corrects a word in it, but only if the foreground
/// window's title starts with that title (a test window, never a real one).
#[cfg(debug_assertions)]
pub fn start_test() {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};
    let Ok(title) = std::env::var("STM_FLASH_TEST") else { return };
    std::thread::spawn(move || {
        let in_front = || {
            let mut buf = [0u16; 256];
            let n = unsafe { GetWindowTextW(GetForegroundWindow(), &mut buf) } as usize;
            String::from_utf16_lossy(&buf[..n]).starts_with(&title)
        };
        // Once per test window: wait for one to come to the front, run, then
        // wait for it to leave the front.
        loop {
            while !(in_front() && {
                std::thread::sleep(Duration::from_millis(300));
                in_front()
            }) {
                std::thread::sleep(Duration::from_millis(500));
            }
            run_test(&in_front);
            while in_front() {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    });
}

#[cfg(debug_assertions)]
fn run_test(in_front: &dyn Fn() -> bool) {
    {
        if !in_front() {
            crate::log!("flash test: the test window lost the front, nothing pasted");
            return;
        }
        let text = "Si j'aurais su, je serais venu plus tôt.";
        crate::log!("flash test: paste {:?}", crate::insert::paste(text, &[]));
        std::thread::sleep(Duration::from_millis(1500));
        if !in_front() {
            crate::log!("flash test: the test window lost the front, no correction");
            return;
        }
        // Corrects "aurais" into "avais", the cursor being at the end of the text.
        let Some((before, _)) = caret::text_around(400, 0) else {
            crate::log!("flash test: field not read");
            return;
        };
        let chars: Vec<char> = before.chars().collect();
        crate::log!("flash test: field before the cursor {before:?}");
        let Some(start) = chars.len().checked_sub(text.chars().count()) else { return };
        let start = start + "Si j'".chars().count();
        let change = voice_core::sentence::Change { start, end: start + 6, old: "aurais".into(), new: "avais".into() };
        crate::log!("flash test: correct {:?}", crate::insert::apply_changes(&before, chars.len(), &[change], &[]));
    }
}

/// How long the old words are shown struck out before the new ones are pasted.
pub const STRIKE: Duration = Duration::from_millis(160);

fn union(a: RECT, b: RECT) -> RECT {
    RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) }
}

fn show(kind: Kind, m: &Marks) {
    let Some(app) = APP.get() else { return };
    let (Some(w), Some(h)) = (app.get_webview_window(LABEL), hwnd(app)) else { return };
    let lines: Vec<RECT> = m.lines.iter().copied().take(MAX_LINES).collect();
    let Some(text_box) = lines.iter().copied().reduce(union) else { return };
    let (cx, cy) = ((text_box.left + text_box.right) / 2, (text_box.top + text_box.bottom) / 2);
    let Some(monitor) = app.monitor_from_point(cx as f64, cy as f64).ok().flatten() else { return };
    let (mp, ms) = (monitor.position(), monitor.size());
    let screen = RECT { left: mp.x, top: mp.y, right: mp.x + ms.width as i32, bottom: mp.y + ms.height as i32 };
    // The whole field, so the effects of a correction in several places share
    // one window; a field bigger than the screen is cut to it.
    let area = m.field.map_or(text_box, |f| union(f, text_box));
    let area = RECT {
        left: (area.left - MARGIN).max(screen.left),
        top: (area.top - MARGIN).max(screen.top),
        right: (area.right + MARGIN).min(screen.right),
        bottom: (area.bottom + MARGIN).min(screen.bottom),
    };
    if area.right <= area.left || area.bottom <= area.top {
        return;
    }
    let _ = w.set_position(PhysicalPosition::new(area.left, area.top));
    let _ = w.set_size(PhysicalSize::new((area.right - area.left) as u32, (area.bottom - area.top) as u32));
    let id = SHOWN.fetch_add(1, Ordering::Relaxed) + 1;
    let flash = Flash {
        id,
        kind,
        origin: [area.left, area.top],
        scale: monitor.scale_factor(),
        lines: lines.iter().map(|r| [r.left, r.top, r.right - r.left, r.bottom - r.top]).collect(),
    };
    crate::log!("flash: {} line(s), window {}x{}", flash.lines.len(), area.right - area.left, area.bottom - area.top);
    let _ = app.emit_to(LABEL, "flash", flash);
    crate::pill::show_on_top(h);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(LINGER);
        if SHOWN.load(Ordering::Relaxed) == id {
            if let Some(h) = hwnd(&app) {
                unsafe {
                    let _ = ShowWindow(h, SW_HIDE);
                }
            }
        }
    });
}

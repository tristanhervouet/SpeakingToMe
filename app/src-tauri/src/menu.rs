//! The microphone menu: a small window that opens when the mouse rests on
//! the pill or on the floating button, to pick another microphone (and the
//! dictation language) without opening the settings.
//!
//! The pill stays click-through, so the mouse is watched from here: a rest
//! on the pill or the button opens the menu, leaving both closes it.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, IsWindowVisible, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow,
};

use crate::{bubble, pill};

const LABEL: &str = "micmenu";
/// How long the mouse must rest before the menu opens.
const REST_ON_PILL: Duration = Duration::from_millis(250);
const REST_ON_BUTTON: Duration = Duration::from_millis(600);
/// How long the mouse may be away before the menu closes.
const GRACE: Duration = Duration::from_millis(350);
/// Gap between the anchor and the menu (logical pixels).
const GAP: f64 = 6.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Anchor {
    Pill = 1,
    Button = 2,
}

/// 0: closed, else the `Anchor` it is open on.
static OPEN: AtomicU8 = AtomicU8::new(0);
/// The anchor's place on the screen when the menu opened.
static ANCHOR_RECT: Mutex<Option<RECT>> = Mutex::new(None);

fn hwnd_of(app: &AppHandle, label: &str) -> Option<HWND> {
    let w = app.get_webview_window(label)?;
    Some(HWND(w.hwnd().ok()?.0 as isize as *mut _))
}

pub fn raw_hwnd(app: &AppHandle) -> Option<isize> {
    hwnd_of(app, LABEL).map(|h| h.0 as isize)
}

pub fn open_on_pill() -> bool {
    OPEN.load(Ordering::Relaxed) == Anchor::Pill as u8
}

fn visible_rect(h: HWND) -> Option<RECT> {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).ok()?;
        Some(r)
    }
}

fn inside(r: &RECT, p: POINT, margin: i32) -> bool {
    p.x >= r.left - margin && p.x < r.right + margin && p.y >= r.top - margin && p.y < r.bottom + margin
}

fn button_down() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 }
}

pub fn setup(app: &AppHandle) {
    if let Some(h) = hwnd_of(app, LABEL) {
        bubble::make_frameless_tool(h);
    }
    let app = app.clone();
    std::thread::spawn(move || watch(app));
}

/// Watches the mouse: opens the menu after a rest, closes it when left.
fn watch(app: AppHandle) {
    let mut resting: Option<(Anchor, Instant)> = None;
    let mut away_since: Option<Instant> = None;
    // After a close, the mouse must leave the anchor before it opens again.
    let mut rearm = false;
    loop {
        std::thread::sleep(Duration::from_millis(40));
        let mut p = POINT::default();
        if unsafe { GetCursorPos(&mut p) }.is_err() {
            continue;
        }
        let on_pill = pill::screen_box(&app).filter(|r| inside(r, p, 0));
        let on_button = hwnd_of(&app, "bubble").and_then(visible_rect).filter(|r| inside(r, p, 0));

        if OPEN.load(Ordering::Relaxed) != 0 {
            let anchor = *ANCHOR_RECT.lock().unwrap();
            let menu = hwnd_of(&app, LABEL).and_then(visible_rect);
            let near = |r: Option<RECT>| r.is_some_and(|r| inside(&r, p, 10));
            if near(anchor) || near(menu) {
                away_since = None;
            } else if away_since.get_or_insert_with(Instant::now).elapsed() > GRACE {
                close(&app);
                away_since = None;
                rearm = true;
            }
            continue;
        }

        let here = match (on_pill, on_button) {
            (Some(r), _) => Some((Anchor::Pill, r)),
            (None, Some(r)) => Some((Anchor::Button, r)),
            _ => None,
        };
        let Some((kind, rect)) = here else {
            resting = None;
            rearm = false;
            continue;
        };
        // A press on the button is a click or a drag, not a rest.
        if rearm || button_down() {
            resting = None;
            continue;
        }
        let since = match resting {
            Some((k, t)) if k == kind => t,
            _ => {
                resting = Some((kind, Instant::now()));
                continue;
            }
        };
        let wait = if kind == Anchor::Pill { REST_ON_PILL } else { REST_ON_BUTTON };
        if since.elapsed() >= wait {
            resting = None;
            open(&app, kind, rect);
        }
    }
}

fn open(app: &AppHandle, kind: Anchor, rect: RECT) {
    *ANCHOR_RECT.lock().unwrap() = Some(rect);
    OPEN.store(kind as u8, Ordering::Relaxed);
    if kind == Anchor::Pill {
        pill::hold(app, true);
    }
    // The page loads the microphones, then gives its size (see `resize`),
    // and only then is the window shown.
    pill::set_webview_visible(app, LABEL, true);
    let _ = app.emit_to(LABEL, "menu-open", ());
}

/// The page's size (logical pixels): place the menu next to its anchor.
pub fn resize(app: &AppHandle, width: f64, height: f64) {
    if OPEN.load(Ordering::Relaxed) == 0 {
        return;
    }
    let (Some(w), Some(h), Some(anchor)) =
        (app.get_webview_window(LABEL), hwnd_of(app, LABEL), *ANCHOR_RECT.lock().unwrap())
    else {
        return;
    };
    let cx = (anchor.left + anchor.right) / 2;
    let Some(m) = app.monitor_from_point(cx as f64, anchor.top as f64).ok().flatten() else { return };
    let s = m.scale_factor();
    let _ = w.set_size(LogicalSize::new(width, height));
    let (mw, mh) = ((width * s) as i32, (height * s) as i32);
    let area = m.work_area();
    let (top, bottom) = (area.position.y, area.position.y + area.size.height as i32);
    let (left, right) = (area.position.x, area.position.x + area.size.width as i32);
    let gap = (GAP * s) as i32;
    // Under the anchor when there is room, else above it.
    let y = if anchor.bottom + gap + mh <= bottom { anchor.bottom + gap } else { (anchor.top - gap - mh).max(top) };
    let x = (cx - mw / 2).clamp(left, (right - mw).max(left));
    let _ = w.set_position(PhysicalPosition::new(x, y));
    unsafe {
        let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
    }
}

fn close(app: &AppHandle) {
    let was = OPEN.swap(0, Ordering::Relaxed);
    if let Some(h) = hwnd_of(app, LABEL) {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
    pill::set_webview_visible(app, LABEL, false);
    if was == Anchor::Pill as u8 {
        pill::hold(app, false);
    }
}

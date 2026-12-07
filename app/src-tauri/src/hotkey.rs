//! The dictation shortcut, with low-level keyboard and mouse hooks on a
//! dedicated thread.
//!
//! Two kinds of shortcut:
//! - a single modifier key (Left Ctrl by default, Right Ctrl, Right Shift...):
//!   it is never swallowed, so Ctrl+C and friends keep working. If any other
//!   key or a mouse button is pressed while it is held, the press is a
//!   shortcut, not a dictation, and the recording is cancelled;
//! - anything else (Ctrl+Space, F8, a mouse side button...): the main key is
//!   swallowed so the app under it does not receive it.
//!
//! Escape is swallowed only while a dictation runs, to cancel it.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyNameTextW, MAPVK_VK_TO_VSC_EX, MapVirtualKeyW};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, SetWindowsHookExW, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
    WM_MOUSEWHEEL, WM_RBUTTONDOWN, WindowFromPoint, GetAncestor, GA_ROOT, GetWindowThreadProcessId, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// Shortcut pressed (auto-repeat is ignored).
    Pressed,
    /// Another key or a mouse button was used while holding the shortcut.
    Cancelled,
    /// Shortcut released. `clean` is false if it was part of another shortcut.
    Released { clean: bool },
    /// Escape pressed while a dictation runs (see [`set_escape_active`]).
    Escape,
    /// Click on the floating button (sent by the interface, not the hook).
    Toggle,
    /// The correction shortcut was pressed.
    Correct,
    /// Apply, or ignore, the correction shown in the bubble (its buttons).
    CorrectApply,
    CorrectDismiss,
}

/// A key (or mouse button) with the modifiers that must be held with it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
#[serde(default)]
pub struct Shortcut {
    /// Windows virtual-key code; 4, 5, 6 = middle, X1, X2 mouse buttons.
    pub vk: u32,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
    /// Name of the key in the keyboard's language, for display.
    pub key_name: String,
}

impl Shortcut {
    pub fn key(vk: u32) -> Self {
        Self { vk, key_name: key_name(vk), ..Default::default() }
    }

    fn mods(&self) -> u32 {
        (self.ctrl as u32) * CTRL | (self.shift as u32) * SHIFT | (self.alt as u32) * ALT | (self.win as u32) * WIN
    }

    /// A modifier on its own: never swallowed (see the module comment).
    fn is_single_modifier(&self) -> bool {
        self.mods() == 0 && modifier_bit(self.vk) != 0
    }
}

/// Put in `dwExtraInfo` of the keys we send ourselves (Ctrl+V), so the hook
/// skips them. Input injected by keyboard software (iCUE, Synapse, Logi
/// Options+) must still count, so the INJECTED flag alone is not used.
pub const OWN_INPUT_MARK: usize = 0x5354_4D45;

pub const VK_LCONTROL: u32 = 0xA2;
pub const VK_RCONTROL: u32 = 0xA3;
pub const VK_RMENU: u32 = 0xA5;
const VK_ESCAPE: u32 = 0x1B;
const VK_MBUTTON: u32 = 0x04;
const VK_XBUTTON1: u32 = 0x05;
const VK_XBUTTON2: u32 = 0x06;
/// AltGr sends a fake Left Ctrl with this scan code before Right Alt.
const ALTGR_FAKE_CTRL_SCAN: u32 = 0x21D;

const CTRL: u32 = 1;
const SHIFT: u32 = 2;
const ALT: u32 = 4;
const WIN: u32 = 8;

fn modifier_bit(vk: u32) -> u32 {
    match vk {
        0x11 | 0xA2 | 0xA3 => CTRL,
        0x10 | 0xA0 | 0xA1 => SHIFT,
        0x12 | 0xA4 | 0xA5 => ALT,
        0x5B | 0x5C => WIN,
        _ => 0,
    }
}

static SENDER: OnceLock<Sender<HotkeyEvent>> = OnceLock::new();
static TRIGGER_VK: AtomicU32 = AtomicU32::new(VK_LCONTROL);
static TRIGGER_MODS: AtomicU32 = AtomicU32::new(0);
/// False for a single modifier key (never swallowed).
static TRIGGER_COMBO: AtomicBool = AtomicBool::new(false);
static HELD: AtomicBool = AtomicBool::new(false);
static OTHER: AtomicBool = AtomicBool::new(false);
/// Modifiers currently down (CTRL | SHIFT | ALT | WIN).
static MODS_DOWN: AtomicU32 = AtomicU32::new(0);
/// True while a dictation runs: Escape then cancels it instead of reaching the app.
static ESCAPE_ACTIVE: AtomicBool = AtomicBool::new(false);
/// Key (or button) whose release must be swallowed because its press was.
static EAT_UP: AtomicU32 = AtomicU32::new(0);
/// The correction shortcut: 0 when there is none.
static CORRECT_VK: AtomicU32 = AtomicU32::new(0);
static CORRECT_MODS: AtomicU32 = AtomicU32::new(0);
static CORRECT_HELD: AtomicBool = AtomicBool::new(false);
/// The correction bubble shows: typing or clicking elsewhere closes it.
static PROPOSAL_OPEN: AtomicBool = AtomicBool::new(false);

pub fn set_proposal_open(open: bool) {
    PROPOSAL_OPEN.store(open, Ordering::Relaxed);
}

/// The user typed or clicked elsewhere: the text may have moved.
fn user_input() {
    crate::insert::note_user_input();
    if PROPOSAL_OPEN.swap(false, Ordering::Relaxed) {
        send(HotkeyEvent::CorrectDismiss);
    }
}

/// Shortcut recording from the settings: the next key combination is
/// returned instead of being handled.
struct Capture {
    tx: Sender<Option<Shortcut>>,
    /// Modifier pressed alone so far (recorded if released without a key).
    lone_modifier: u32,
    other_pressed: bool,
}
static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);

pub fn set_escape_active(on: bool) {
    ESCAPE_ACTIVE.store(on, Ordering::Relaxed);
}

/// Lets the interface feed events (floating button) into the same queue.
pub fn inject(e: HotkeyEvent) {
    send(e);
}

pub fn set_shortcut(s: &Shortcut) {
    TRIGGER_VK.store(s.vk, Ordering::Relaxed);
    TRIGGER_MODS.store(s.mods(), Ordering::Relaxed);
    TRIGGER_COMBO.store(!s.is_single_modifier(), Ordering::Relaxed);
    HELD.store(false, Ordering::Relaxed);
}

/// The correction shortcut. A modifier alone is refused: it would fire
/// with every Ctrl+C.
pub fn set_correct_shortcut(s: Option<&Shortcut>) {
    let s = s.filter(|s| s.vk != 0 && !s.is_single_modifier());
    CORRECT_VK.store(s.map_or(0, |s| s.vk), Ordering::Relaxed);
    CORRECT_MODS.store(s.map_or(0, |s| s.mods()), Ordering::Relaxed);
    CORRECT_HELD.store(false, Ordering::Relaxed);
}

/// True for a shortcut that [`set_correct_shortcut`] accepts.
pub fn valid_correct_shortcut(s: &Shortcut) -> bool {
    s.vk != 0 && !s.is_single_modifier()
}

fn send(e: HotkeyEvent) {
    if let Some(tx) = SENDER.get() {
        let _ = tx.send(e);
    }
}

fn mark_other() {
    if HELD.load(Ordering::Relaxed) && !OTHER.swap(true, Ordering::Relaxed) {
        send(HotkeyEvent::Cancelled);
    }
}

/// Name of a key in the current keyboard layout ("Espace", "F8"...).
pub fn key_name(vk: u32) -> String {
    match vk {
        VK_MBUTTON => return "mouse-middle".into(),
        VK_XBUTTON1 => return "mouse-x1".into(),
        VK_XBUTTON2 => return "mouse-x2".into(),
        _ => {}
    }
    unsafe {
        let sc = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC_EX);
        // Bit 24 of lParam: extended key (right Ctrl, arrows, Insert...).
        let extended = (sc & 0xFF00) == 0xE000
            || matches!(vk, 0x21..=0x2E | 0x5B | 0x5C | 0x6F | 0x90 | 0xA3 | 0xA5);
        let lparam = ((sc & 0xFF) << 16) | if extended { 1 << 24 } else { 0 };
        let mut buf = [0u16; 64];
        let n = GetKeyNameTextW(lparam as i32, &mut buf);
        if n > 0 {
            return String::from_utf16_lossy(&buf[..n as usize]);
        }
    }
    format!("0x{vk:02X}")
}

fn shortcut_from(vk: u32, mods: u32) -> Shortcut {
    Shortcut {
        vk,
        ctrl: mods & CTRL != 0,
        shift: mods & SHIFT != 0,
        alt: mods & ALT != 0,
        win: mods & WIN != 0,
        key_name: key_name(vk),
    }
}

/// Recording a shortcut: returns `Some(swallow)` when the event was used.
fn on_capture(vk: u32, down: bool) -> Option<bool> {
    let mut guard = CAPTURE.lock().unwrap();
    let cap = guard.as_mut()?;
    let bit = modifier_bit(vk);
    if bit != 0 {
        if down {
            if !cap.other_pressed && cap.lone_modifier == 0 {
                cap.lone_modifier = vk;
            } else if cap.lone_modifier != vk {
                cap.other_pressed = true;
            }
        } else if cap.lone_modifier == vk && !cap.other_pressed {
            // A modifier pressed and released alone.
            let _ = cap.tx.send(Some(Shortcut::key(vk)));
            *guard = None;
        }
        return Some(false);
    }
    if !down {
        return Some(EAT_UP.swap(0, Ordering::Relaxed) == vk);
    }
    if vk == VK_ESCAPE {
        let _ = cap.tx.send(None);
    } else {
        let mods = MODS_DOWN.load(Ordering::Relaxed);
        let _ = cap.tx.send(Some(shortcut_from(vk, mods)));
    }
    EAT_UP.store(vk, Ordering::Relaxed);
    *guard = None;
    Some(true)
}

/// Pure decision logic, kept apart from the hook for tests. Returns true
/// when the key (or button) must be swallowed.
fn on_key(vk: u32, scan: u32, down: bool) -> bool {
    if scan == ALTGR_FAKE_CTRL_SCAN {
        return false;
    }
    let bit = modifier_bit(vk);
    if bit != 0 {
        if down {
            MODS_DOWN.fetch_or(bit, Ordering::Relaxed);
        } else {
            MODS_DOWN.fetch_and(!bit, Ordering::Relaxed);
        }
    }
    if let Some(swallow) = on_capture(vk, down) {
        return swallow;
    }
    if !down && EAT_UP.load(Ordering::Relaxed) == vk {
        EAT_UP.store(0, Ordering::Relaxed);
        return true;
    }
    if vk == VK_ESCAPE && down && ESCAPE_ACTIVE.load(Ordering::Relaxed) {
        EAT_UP.store(vk, Ordering::Relaxed);
        send(HotkeyEvent::Escape);
        return true;
    }

    let correct = CORRECT_VK.load(Ordering::Relaxed);
    if correct != 0 && vk == correct {
        if down {
            if CORRECT_HELD.load(Ordering::Relaxed) {
                return true; // auto-repeat
            }
            if MODS_DOWN.load(Ordering::Relaxed) == CORRECT_MODS.load(Ordering::Relaxed) {
                CORRECT_HELD.store(true, Ordering::Relaxed);
                // A dictation shortcut held with it is not a dictation.
                mark_other();
                send(HotkeyEvent::Correct);
                return true;
            }
        } else if CORRECT_HELD.swap(false, Ordering::Relaxed) {
            return true;
        }
    }

    let trigger = TRIGGER_VK.load(Ordering::Relaxed);
    if !TRIGGER_COMBO.load(Ordering::Relaxed) {
        // A modifier on its own: watch it, never swallow it.
        if vk == trigger {
            if down {
                if !HELD.swap(true, Ordering::Relaxed) {
                    OTHER.store(false, Ordering::Relaxed);
                    if matches!(vk, 0x12 | 0xA4 | 0xA5 | 0x5B | 0x5C) {
                        crate::insert::send_mask_key();
                    }
                    send(HotkeyEvent::Pressed);
                }
            } else if HELD.swap(false, Ordering::Relaxed) {
                send(HotkeyEvent::Released { clean: !OTHER.load(Ordering::Relaxed) });
            }
        } else if down {
            mark_other();
        }
        return false;
    }

    // A combination or a plain key: the main key is ours.
    if vk == trigger {
        if down {
            if HELD.load(Ordering::Relaxed) {
                return true; // auto-repeat
            }
            if MODS_DOWN.load(Ordering::Relaxed) == TRIGGER_MODS.load(Ordering::Relaxed) {
                HELD.store(true, Ordering::Relaxed);
                OTHER.store(false, Ordering::Relaxed);
                send(HotkeyEvent::Pressed);
                return true;
            }
            return false;
        }
        if HELD.swap(false, Ordering::Relaxed) {
            send(HotkeyEvent::Released { clean: !OTHER.load(Ordering::Relaxed) });
            return true;
        }
        return false;
    }
    if down && bit == 0 {
        mark_other();
    }
    false
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        // Our own Ctrl+V must not count.
        if k.dwExtraInfo != OWN_INPUT_MARK {
            let swallow = match wparam.0 as u32 {
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    // Typing (other than the shortcuts and Escape) moves the cursor.
                    if modifier_bit(k.vkCode) == 0
                        && k.vkCode != TRIGGER_VK.load(Ordering::Relaxed)
                        && k.vkCode != CORRECT_VK.load(Ordering::Relaxed)
                        && k.vkCode != VK_ESCAPE
                    {
                        user_input();
                    }
                    on_key(k.vkCode, k.scanCode, true)
                }
                WM_KEYUP | WM_SYSKEYUP => on_key(k.vkCode, k.scanCode, false),
                _ => false,
            };
            if swallow {
                return LRESULT(1);
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn over_our_window(pt: windows::Win32::Foundation::POINT) -> bool {
    // The page inside a window is drawn by a WebView2 process of its own:
    // its top-level window is the one that is ours.
    let h = unsafe { GetAncestor(WindowFromPoint(pt), GA_ROOT) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid == std::process::id()
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let m = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        let x_button = if (m.mouseData >> 16) == 1 { VK_XBUTTON1 } else { VK_XBUTTON2 };
        let swallow = match wparam.0 as u32 {
            WM_XBUTTONDOWN => on_key(x_button, 0, true),
            WM_XBUTTONUP => on_key(x_button, 0, false),
            WM_MBUTTONDOWN => on_key(VK_MBUTTON, 0, true),
            WM_MBUTTONUP => on_key(VK_MBUTTON, 0, false),
            WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
                // A click elsewhere than on our windows (floating button,
                // microphone menu) moves the cursor, and cancels a held
                // dictation; a click on them does neither.
                if !over_our_window(m.pt) {
                    user_input();
                    mark_other();
                }
                false
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                if !over_our_window(m.pt) {
                    mark_other();
                }
                false
            }
            _ => false,
        };
        if swallow {
            return LRESULT(1);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Waits for the user to press the new shortcut (Escape or a timeout cancels).
pub fn capture(timeout: Duration) -> Option<Shortcut> {
    let (tx, rx) = channel();
    *CAPTURE.lock().unwrap() = Some(Capture { tx, lone_modifier: 0, other_pressed: false });
    let result = rx.recv_timeout(timeout).ok().flatten();
    *CAPTURE.lock().unwrap() = None;
    result
}

/// Installs the hooks on their own thread. The callbacks must stay fast or
/// Windows silently removes the hook, so they only flip atomics and send.
pub fn start(shortcut: &Shortcut, tx: Sender<HotkeyEvent>) {
    set_shortcut(shortcut);
    let _ = SENDER.set(tx);
    std::thread::Builder::new()
        .name("hotkey".into())
        .spawn(|| unsafe {
            let module = GetModuleHandleW(None).ok().map(|m| m.into());
            let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), module, 0);
            let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), module, 0);
            crate::log!("hooks installed: keyboard {}, mouse {}", kb.is_ok(), mouse.is_ok());
            let mut msg = MSG::default();
            loop {
                let r = GetMessageW(&mut msg, None, 0, 0);
                if r.0 == 0 || r.0 == -1 {
                    crate::log!("hook message loop ended ({})", r.0);
                    break;
                }
            }
        })
        .expect("hotkey thread");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    const VK_SPACE: u32 = 0x20;
    const VK_C: u32 = 0x43;

    // One test drives the shared statics end to end.
    #[test]
    fn shortcut_logic() {
        let (tx, rx) = mpsc::channel();
        SENDER.set(tx).unwrap();
        let drain = || rx.try_iter().collect::<Vec<_>>();

        // Single modifier: hold and release alone is a dictation; repeats ignored.
        set_shortcut(&Shortcut::key(VK_LCONTROL));
        assert!(!on_key(VK_LCONTROL, 0x1D, true));
        assert!(!on_key(VK_LCONTROL, 0x1D, true));
        assert!(!on_key(VK_LCONTROL, 0x1D, false));
        assert_eq!(drain(), [HotkeyEvent::Pressed, HotkeyEvent::Released { clean: true }]);

        // Ctrl+C: cancelled, and C is not swallowed.
        on_key(VK_LCONTROL, 0x1D, true);
        assert!(!on_key(VK_C, 0x2E, true));
        on_key(VK_C, 0x2E, false);
        on_key(VK_LCONTROL, 0x1D, false);
        assert_eq!(drain(), [HotkeyEvent::Pressed, HotkeyEvent::Cancelled, HotkeyEvent::Released { clean: false }]);

        // AltGr's fake Left Ctrl is ignored; Right Ctrl is another key.
        on_key(VK_LCONTROL, ALTGR_FAKE_CTRL_SCAN, true);
        on_key(VK_LCONTROL, ALTGR_FAKE_CTRL_SCAN, false);
        on_key(VK_RCONTROL, 0x1D, true);
        on_key(VK_RCONTROL, 0x1D, false);
        assert!(drain().is_empty());

        // Escape passes through normally, and is swallowed during a dictation.
        assert!(!on_key(VK_ESCAPE, 0x01, true));
        assert!(!on_key(VK_ESCAPE, 0x01, false));
        set_escape_active(true);
        assert!(on_key(VK_ESCAPE, 0x01, true));
        set_escape_active(false);
        assert!(on_key(VK_ESCAPE, 0x01, false));
        assert_eq!(drain(), [HotkeyEvent::Escape]);

        // Ctrl+Space: the space is swallowed, plain Space is not ours.
        set_shortcut(&Shortcut { vk: VK_SPACE, ctrl: true, ..Default::default() });
        assert!(!on_key(VK_SPACE, 0x39, true));
        assert!(!on_key(VK_SPACE, 0x39, false));
        assert!(drain().is_empty());
        on_key(VK_LCONTROL, 0x1D, true);
        assert!(on_key(VK_SPACE, 0x39, true));
        assert!(on_key(VK_SPACE, 0x39, true));
        on_key(VK_LCONTROL, 0x1D, false);
        assert!(on_key(VK_SPACE, 0x39, false));
        assert_eq!(drain(), [HotkeyEvent::Pressed, HotkeyEvent::Released { clean: true }]);
        // Ctrl+Shift+Space does not match Ctrl+Space.
        on_key(VK_LCONTROL, 0x1D, true);
        on_key(0xA0, 0x2A, true);
        assert!(!on_key(VK_SPACE, 0x39, true));
        on_key(VK_SPACE, 0x39, false);
        on_key(0xA0, 0x2A, false);
        on_key(VK_LCONTROL, 0x1D, false);
        assert!(drain().is_empty());

        // Mouse side button.
        set_shortcut(&Shortcut::key(VK_XBUTTON2));
        assert!(on_key(VK_XBUTTON2, 0, true));
        assert!(on_key(VK_XBUTTON2, 0, false));
        assert_eq!(drain(), [HotkeyEvent::Pressed, HotkeyEvent::Released { clean: true }]);

        // Correction shortcut Ctrl+Shift+C, with Left Ctrl as dictation key:
        // swallowed, and the dictation press is cancelled.
        set_shortcut(&Shortcut::key(VK_LCONTROL));
        set_correct_shortcut(Some(&Shortcut { vk: VK_C, ctrl: true, shift: true, ..Default::default() }));
        on_key(VK_LCONTROL, 0x1D, true);
        on_key(0xA0, 0x2A, true);
        assert!(on_key(VK_C, 0x2E, true));
        assert!(on_key(VK_C, 0x2E, true));
        assert!(on_key(VK_C, 0x2E, false));
        on_key(0xA0, 0x2A, false);
        on_key(VK_LCONTROL, 0x1D, false);
        assert_eq!(
            drain(),
            [HotkeyEvent::Pressed, HotkeyEvent::Cancelled, HotkeyEvent::Correct, HotkeyEvent::Released { clean: false }]
        );
        // Ctrl+C alone still copies.
        on_key(VK_LCONTROL, 0x1D, true);
        assert!(!on_key(VK_C, 0x2E, true));
        on_key(VK_C, 0x2E, false);
        on_key(VK_LCONTROL, 0x1D, false);
        assert!(!drain().contains(&HotkeyEvent::Correct));
        // A modifier alone is refused.
        set_correct_shortcut(Some(&Shortcut::key(VK_RCONTROL)));
        on_key(VK_RCONTROL, 0x1D, true);
        on_key(VK_RCONTROL, 0x1D, false);
        assert!(drain().is_empty());
        set_correct_shortcut(None);

        // Recording a shortcut: Ctrl+Shift+D, then Right Shift alone.
        let (ctx, crx) = mpsc::channel();
        *CAPTURE.lock().unwrap() = Some(Capture { tx: ctx, lone_modifier: 0, other_pressed: false });
        on_key(VK_LCONTROL, 0x1D, true);
        on_key(0xA0, 0x2A, true);
        assert!(on_key(0x44, 0x20, true));
        assert!(on_key(0x44, 0x20, false));
        on_key(0xA0, 0x2A, false);
        on_key(VK_LCONTROL, 0x1D, false);
        let got = crx.try_recv().unwrap().unwrap();
        assert_eq!((got.vk, got.ctrl, got.shift, got.alt), (0x44, true, true, false));
        let (ctx, crx) = mpsc::channel();
        *CAPTURE.lock().unwrap() = Some(Capture { tx: ctx, lone_modifier: 0, other_pressed: false });
        on_key(0xA1, 0x36, true);
        on_key(0xA1, 0x36, false);
        assert_eq!(crx.try_recv().unwrap().unwrap().vk, 0xA1);
        assert!(drain().is_empty());
    }
}

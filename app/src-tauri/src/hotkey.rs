//! Push-to-talk on a single key (Left Ctrl by default), with low-level
//! keyboard and mouse hooks on a dedicated thread.
//!
//! The key is never swallowed: Ctrl+C and friends keep working. If any other
//! key or a mouse button is pressed while the trigger is held, the press is a
//! shortcut, not a dictation, and the recording is cancelled.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::Sender;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, KBDLLHOOKSTRUCT, MSG, SetWindowsHookExW, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEWHEEL,
    WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    /// Trigger pressed (auto-repeat is ignored).
    Pressed,
    /// Another key or a mouse button was used while holding the trigger.
    Cancelled,
    /// Trigger released. `clean` is false if it was part of a shortcut.
    Released { clean: bool },
}

/// Put in `dwExtraInfo` of the keys we send ourselves (Ctrl+V), so the hook
/// skips them. Input injected by keyboard software (iCUE, Synapse, Logi
/// Options+) must still count, so the INJECTED flag alone is not used.
pub const OWN_INPUT_MARK: usize = 0x5354_4D45;

const VK_LCONTROL: u32 = 0xA2;
const VK_RCONTROL: u32 = 0xA3;
const VK_RMENU: u32 = 0xA5;
/// AltGr sends a fake Left Ctrl with this scan code before Right Alt.
const ALTGR_FAKE_CTRL_SCAN: u32 = 0x21D;

static SENDER: OnceLock<Sender<HotkeyEvent>> = OnceLock::new();
static TRIGGER: AtomicU32 = AtomicU32::new(VK_LCONTROL);
static HELD: AtomicBool = AtomicBool::new(false);
static OTHER: AtomicBool = AtomicBool::new(false);

pub fn vk_for(trigger: &str) -> u32 {
    match trigger {
        "rctrl" => VK_RCONTROL,
        "ralt" => VK_RMENU,
        _ => VK_LCONTROL,
    }
}

pub fn set_trigger(trigger: &str) {
    TRIGGER.store(vk_for(trigger), Ordering::Relaxed);
    HELD.store(false, Ordering::Relaxed);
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

/// Pure decision logic, kept apart from the hook for tests.
fn on_key(vk: u32, scan: u32, down: bool) {
    if scan == ALTGR_FAKE_CTRL_SCAN {
        return;
    }
    if vk == TRIGGER.load(Ordering::Relaxed) {
        if down {
            if !HELD.swap(true, Ordering::Relaxed) {
                OTHER.store(false, Ordering::Relaxed);
                send(HotkeyEvent::Pressed);
            }
        } else if HELD.swap(false, Ordering::Relaxed) {
            send(HotkeyEvent::Released { clean: !OTHER.load(Ordering::Relaxed) });
        }
    } else if down {
        mark_other();
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let k = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        // Our own Ctrl+V must not count.
        if k.dwExtraInfo != OWN_INPUT_MARK {
            let msg = wparam.0 as u32;
            if k.vkCode == TRIGGER.load(Ordering::Relaxed) && !matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN if HELD.load(Ordering::Relaxed)) {
                crate::log!("trigger key {} (flags {:#x}, scan {:#x})", if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) { "down" } else { "up" }, k.flags.0, k.scanCode);
            }
            match msg {
                WM_KEYDOWN | WM_SYSKEYDOWN => on_key(k.vkCode, k.scanCode, true),
                WM_KEYUP | WM_SYSKEYUP => on_key(k.vkCode, k.scanCode, false),
                _ => {}
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        match wparam.0 as u32 {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN | WM_MOUSEWHEEL
            | WM_MOUSEHWHEEL => mark_other(),
            _ => {}
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// Installs the hooks on their own thread. The callbacks must stay fast or
/// Windows silently removes the hook, so they only flip atomics and send.
pub fn start(trigger: &str, tx: Sender<HotkeyEvent>) {
    set_trigger(trigger);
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

    // One test drives the shared statics end to end.
    #[test]
    fn push_to_talk_logic() {
        let (tx, rx) = mpsc::channel();
        SENDER.set(tx).unwrap();
        set_trigger("lctrl");
        let drain = || rx.try_iter().collect::<Vec<_>>();

        // Hold and release alone: a dictation. Auto-repeat is ignored.
        on_key(VK_LCONTROL, 0x1D, true);
        on_key(VK_LCONTROL, 0x1D, true);
        on_key(VK_LCONTROL, 0x1D, false);
        assert_eq!(drain(), [HotkeyEvent::Pressed, HotkeyEvent::Released { clean: true }]);

        // Ctrl+C: cancelled.
        on_key(VK_LCONTROL, 0x1D, true);
        on_key(0x43, 0x2E, true);
        on_key(0x43, 0x2E, false);
        on_key(VK_LCONTROL, 0x1D, false);
        assert_eq!(
            drain(),
            [HotkeyEvent::Pressed, HotkeyEvent::Cancelled, HotkeyEvent::Released { clean: false }]
        );

        // AltGr's fake Left Ctrl is ignored.
        on_key(VK_LCONTROL, ALTGR_FAKE_CTRL_SCAN, true);
        on_key(VK_LCONTROL, ALTGR_FAKE_CTRL_SCAN, false);
        assert!(drain().is_empty());

        // Right Ctrl does nothing when Left Ctrl is the trigger.
        on_key(VK_RCONTROL, 0x1D, true);
        on_key(VK_RCONTROL, 0x1D, false);
        assert!(drain().is_empty());
    }
}

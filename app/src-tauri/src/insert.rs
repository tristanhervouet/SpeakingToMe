//! Types the final text into the active app: clipboard + Ctrl+V, then the
//! previous clipboard text is put back.

use std::time::Duration;

/// Clipboard managers (WinPaste included) skip content carrying this format.
const EXCLUDE_FORMAT: &str = "ExcludeClipboardContentFromMonitorProcessing";

fn set_clipboard_text(text: &str) -> Result<(), String> {
    let _clip = clipboard_win::Clipboard::new_attempts(10).map_err(|e| format!("E:clipboard:{e}"))?;
    clipboard_win::raw::empty().map_err(|e| format!("E:clipboard:{e}"))?;
    clipboard_win::raw::set_string(text).map_err(|e| format!("E:clipboard:{e}"))?;
    if let Some(id) = clipboard_win::register_format(EXCLUDE_FORMAT) {
        let _ = clipboard_win::raw::set_without_clear(id.get(), &[0u8]);
    }
    Ok(())
}

fn send_ctrl_v() {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                    time: 0,
                    dwExtraInfo: crate::hotkey::OWN_INPUT_MARK,
                },
            },
        }
    }
    let inputs = [key(VK_CONTROL, false), key(VK_V, false), key(VK_V, true), key(VK_CONTROL, true)];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Pastes `text` into the focused window. Blocks for about half a second.
pub fn paste(text: &str) -> Result<(), String> {
    let previous = clipboard_win::get_clipboard_string().ok();
    set_clipboard_text(text)?;
    send_ctrl_v();
    // The target app reads the clipboard asynchronously: wait before restoring.
    std::thread::sleep(Duration::from_millis(450));
    if let Some(prev) = previous {
        let _ = set_clipboard_text(&prev);
    }
    Ok(())
}

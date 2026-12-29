//! Types the final text into the active app: clipboard + Ctrl+V, then the
//! previous clipboard content (text, images, files...) is put back.

use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId, IsWindow, SetForegroundWindow,
};

/// Last active window of another app: where the text must go if one of our
/// windows (the floating button) took the focus.
static TARGET: AtomicIsize = AtomicIsize::new(0);

/// The last text we pasted, while the cursor is presumably still right after
/// it: same window, and the user has neither typed nor clicked since.
struct LastPaste {
    window: isize,
    at: Instant,
    ends_with_space: bool,
    /// The dictation pasted, for "efface ça" (empty after a correction).
    text: String,
}
static LAST: Mutex<Option<LastPaste>> = Mutex::new(None);
/// The last text pasted and its window, kept after a click or a key (unlike
/// [`LAST`]): "plus court" said later checks it is still before the cursor.
static LAST_TEXT: Mutex<Option<(isize, String)>> = Mutex::new(None);

/// How long two dictations in a row count as one text.
const JOIN_WINDOW: Duration = Duration::from_secs(10 * 60);

/// Called by the input hooks: a key or a click may have moved the cursor.
pub fn note_user_input() {
    if let Ok(mut last) = LAST.try_lock() {
        last.take();
    }
}

/// Adds a space when this dictation continues the previous one, so that
/// "First sentence." and "Second one." do not end up glued together.
fn join_with_previous(text: &str, window: isize) -> String {
    let follows = LAST.lock().unwrap().as_ref().is_some_and(|l| {
        l.window == window && l.at.elapsed() < JOIN_WINDOW && !l.ends_with_space
    });
    let first = text.chars().next();
    let glue = first.is_some_and(|c| !c.is_whitespace() && !",.;:!?)]}%…".contains(c));
    if follows && glue { format!(" {text}") } else { text.to_string() }
}

fn window_pid(h: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pid
}

/// Polls the foreground window and remembers the last one of another app.
pub fn start_focus_tracker() {
    let own = std::process::id();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_millis(150));
            let h = unsafe { GetForegroundWindow() };
            if h.is_invalid() || window_pid(h) == own {
                continue;
            }
            let mut buf = [0u16; 64];
            let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
            let class = String::from_utf16_lossy(&buf[..n.min(64)]);
            // Taskbar and desktop: nowhere to type.
            if ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman", "WorkerW"].contains(&class.as_str()) {
                continue;
            }
            TARGET.store(h.0 as isize, Ordering::Relaxed);
        }
    });
}

/// If one of `ours` (floating button) has the focus, gives it back to the app
/// the user was typing in.
pub fn refocus_target(ours: &[isize]) {
    let fg = unsafe { GetForegroundWindow() };
    if !ours.contains(&(fg.0 as isize)) {
        return;
    }
    let target = HWND(TARGET.load(Ordering::Relaxed) as *mut _);
    unsafe {
        if !target.is_invalid() && IsWindow(Some(target)).as_bool() {
            let _ = SetForegroundWindow(target);
            std::thread::sleep(Duration::from_millis(120));
        }
    }
}

/// Clipboard managers (WinPaste included) skip content carrying this format.
const EXCLUDE_FORMAT: &str = "ExcludeClipboardContentFromMonitorProcessing";
/// Larger clipboards are not saved (the text is still pasted).
const MAX_SNAPSHOT: usize = 64 * 1024 * 1024;

/// Formats that hold a GDI handle instead of memory, or that Windows derives
/// from another format by itself: they are not copied.
const SKIPPED_FORMATS: [u32; 11] = [
    1,    // CF_TEXT (derived from CF_UNICODETEXT)
    2,    // CF_BITMAP (derived from CF_DIB)
    3,    // CF_METAFILEPICT
    7,    // CF_OEMTEXT
    9,    // CF_PALETTE
    14,   // CF_ENHMETAFILE
    16,   // CF_LOCALE
    0x80, // CF_OWNERDISPLAY
    0x82, // CF_DSPBITMAP
    0x83, // CF_DSPMETAFILEPICT
    0x8E, // CF_DSPENHMETAFILE
];

/// What the clipboard held before the dictation, format by format.
struct Snapshot(Vec<(u32, Vec<u8>)>);

fn snapshot() -> Option<Snapshot> {
    let _clip = clipboard_win::Clipboard::new_attempts(10).ok()?;
    let mut out = Vec::new();
    let mut total = 0usize;
    for format in clipboard_win::raw::EnumFormats::new() {
        if SKIPPED_FORMATS.contains(&format) {
            continue;
        }
        let mut data = Vec::new();
        if clipboard_win::raw::get_vec(format, &mut data).is_ok() {
            total += data.len();
            if total > MAX_SNAPSHOT {
                crate::log!("clipboard too large to save ({total} bytes)");
                return None;
            }
            out.push((format, data));
        }
    }
    Some(Snapshot(out))
}

fn restore(snap: &Snapshot) {
    let Ok(_clip) = clipboard_win::Clipboard::new_attempts(10) else {
        return;
    };
    let _ = clipboard_win::raw::empty();
    for (format, data) in &snap.0 {
        let _ = clipboard_win::raw::set_without_clear(*format, data);
    }
}

fn set_clipboard_text(text: &str) -> Result<(), String> {
    let _clip = clipboard_win::Clipboard::new_attempts(10).map_err(|e| format!("E:clipboard:{e}"))?;
    clipboard_win::raw::empty().map_err(|e| format!("E:clipboard:{e}"))?;
    // Windows text uses CRLF line breaks: some fields drop a lone LF.
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    clipboard_win::raw::set_string(&text).map_err(|e| format!("E:clipboard:{e}"))?;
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

/// Taps an unassigned key (0xE8) while Alt or Win is held alone as the
/// shortcut: their release then no longer opens the app's menu bar (Alt)
/// or the Start menu (Win), which took the pasted text.
pub fn send_mask_key() {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0xE8),
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: crate::hotkey::OWN_INPUT_MARK,
            },
        },
    };
    unsafe {
        SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
    }
}

/// True if the process runs as administrator.
fn is_elevated(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
    use windows::Win32::System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return false;
        };
        let mut token = HANDLE::default();
        let mut elevated = false;
        if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_ok() {
            let mut info = TOKEN_ELEVATION::default();
            let mut len = 0u32;
            if GetTokenInformation(
                token,
                TokenElevation,
                Some(&mut info as *mut _ as *mut _),
                std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                &mut len,
            )
            .is_ok()
            {
                elevated = info.TokenIsElevated != 0;
            }
            let _ = CloseHandle(token);
        } else {
            // An administrator process whose token we may not read.
            elevated = true;
        }
        let _ = CloseHandle(process);
        elevated
    }
}

/// Windows blocks simulated keys sent to an administrator app from a normal one.
fn target_blocks_input() -> bool {
    let pid = window_pid(unsafe { GetForegroundWindow() });
    pid != 0 && pid != std::process::id() && is_elevated(pid) && !is_elevated(std::process::id())
}

/// Pastes `text` into the focused window. Blocks for about half a second.
/// If the paste cannot happen, the text stays in the clipboard and an error
/// code says so. `ours`: our windows that must not receive the text.
pub fn paste(text: &str, ours: &[isize]) -> Result<(), String> {
    refocus_target(ours);
    if target_blocks_input() {
        set_clipboard_text(text)?;
        return Err("E:elevated".into());
    }
    let window = unsafe { GetForegroundWindow() }.0 as isize;
    paste_now(&join_with_previous(text, window), window, crate::flash::inserted)
}

/// Selects `span` in the focused field and pastes `new` over it (a sentence
/// rewritten as a whole). Returns false, having changed nothing, when that
/// part of the field cannot be selected exactly.
pub fn replace(span: &crate::caret::Span, new: &str, ours: &[isize]) -> Result<bool, String> {
    refocus_target(ours);
    if target_blocks_input() || !crate::caret::select_span(span) {
        return Ok(false);
    }
    let window = unsafe { GetForegroundWindow() }.0 as isize;
    if crate::flash::removing() {
        std::thread::sleep(crate::flash::STRIKE);
    }
    paste_now(new, window, crate::flash::replaced).map(|()| true)
}

/// "Efface ça": removes the last dictation, if it is still just before the
/// cursor of the same window and nothing was typed or clicked since. False
/// (nothing changed) otherwise.
pub fn undo_last(ours: &[isize]) -> Result<bool, String> {
    let Some(last) = LAST.lock().unwrap().take() else {
        return Ok(false);
    };
    LAST_TEXT.lock().unwrap().take();
    refocus_target(ours);
    let window = unsafe { GetForegroundWindow() }.0 as isize;
    if last.text.is_empty() || last.window != window || target_blocks_input() {
        return Ok(false);
    }
    let n = last.text.chars().count() as i32;
    let span = crate::caret::Span { start: -n, end: 0, old: last.text.clone(), left: last.text, right: String::new() };
    if !crate::caret::select_span(&span) {
        return Ok(false);
    }
    send_keys(&[windows::Win32::UI::Input::KeyboardAndMouse::VK_BACK]);
    Ok(true)
}

/// The last dictation, if it went to the window in front (for "plus court",
/// "traduis en anglais" said right after it).
/// The last text pasted in `window`, even after clicks and keys (the user may
/// have fixed it since).
pub fn pasted_in(window: isize) -> Option<String> {
    LAST_TEXT.lock().unwrap().as_ref().filter(|(w, _)| *w == window).map(|(_, t)| t.clone())
}

pub fn last_dictation(ours: &[isize]) -> Option<String> {
    refocus_target(ours);
    let window = unsafe { GetForegroundWindow() }.0 as isize;
    LAST_TEXT.lock().unwrap().as_ref().filter(|(w, t)| *w == window && !t.trim().is_empty()).map(|(_, t)| t.clone())
}

/// Replaces the last dictation with `new`, if it is still just before the
/// cursor. False (nothing changed) when it can no longer be selected exactly.
pub fn replace_last(new: &str, ours: &[isize]) -> Result<bool, String> {
    let Some(old) = last_dictation(ours) else {
        return Ok(false);
    };
    let new = with_spacing_of(&old, new);
    let n = old.chars().count() as i32;
    let span = crate::caret::Span { start: -n, end: 0, old: old.clone(), left: old, right: String::new() };
    replace(&span, &new, ours)
}

/// `new` with the spaces around `old` (those that joined a dictation to the text around it).
fn with_spacing_of(old: &str, new: &str) -> String {
    let lead = &old[..old.len() - old.trim_start().len()];
    let trail = &old[old.trim_end().len()..];
    format!("{lead}{}{trail}", new.trim())
}

#[cfg(test)]
mod spacing_tests {
    #[test]
    fn a_rewritten_dictation_keeps_its_spaces() {
        assert_eq!(super::with_spacing_of(" Plus court ici. ", "Court."), " Court. ");
        assert_eq!(super::with_spacing_of("Bonjour", "  Hello\n"), "Hello");
        // A list keeps its line breaks inside.
        assert_eq!(super::with_spacing_of(" Achète :", "Achète :\n- pain\n- lait"), " Achète :\n- pain\n- lait");
    }
}

/// Pastes `new` over the text selected in the field.
pub fn replace_selection(new: &str, ours: &[isize]) -> Result<(), String> {
    refocus_target(ours);
    if target_blocks_input() {
        set_clipboard_text(new)?;
        return Err("E:elevated".into());
    }
    let window = unsafe { GetForegroundWindow() }.0 as isize;
    paste_now(new, window, crate::flash::replaced)
}

/// "Envoie": the Enter key, which sends in chat apps and mail clients.
pub fn press_enter(ours: &[isize]) -> Result<(), String> {
    refocus_target(ours);
    if target_blocks_input() {
        return Err("E:elevated".into());
    }
    LAST.lock().unwrap().take();
    send_keys(&[windows::Win32::UI::Input::KeyboardAndMouse::VK_RETURN]);
    Ok(())
}

/// Presses and releases each key, marked as ours so the hooks ignore it.
fn send_keys(keys: &[windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY]) {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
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
    };
    let inputs: Vec<INPUT> = keys.iter().flat_map(|&k| [key(k, false), key(k, true)]).collect();
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Applies corrections to the text around the cursor. `old` is the text
/// the changes were computed on, the cursor `caret` characters into it.
/// Each change is selected exactly (see [`crate::caret::select_span`]) and
/// pasted over, from the last to the first so the positions stay right.
/// Stops at the first one that cannot be selected; returns how many were made.
pub fn apply_changes(
    old: &str,
    caret: usize,
    changes: &[voice_core::sentence::Change],
    ours: &[isize],
) -> Result<usize, String> {
    refocus_target(ours);
    if target_blocks_input() {
        return Ok(0);
    }
    let window = unsafe { GetForegroundWindow() }.0 as isize;
    let previous = snapshot();
    let mut text: Vec<char> = old.chars().collect();
    let mut caret = caret;
    let mut done = 0;
    for c in changes.iter().rev() {
        let span = crate::caret::Span {
            start: c.start as i32 - caret as i32,
            end: c.end as i32 - caret as i32,
            old: c.old.clone(),
            left: text[..caret].iter().collect(),
            right: text[caret..].iter().collect(),
        };
        if !crate::caret::select_span(&span) {
            break;
        }
        if crate::flash::removing() {
            std::thread::sleep(crate::flash::STRIKE);
        }
        set_clipboard_text(&c.new)?;
        send_ctrl_v();
        let pasted = Instant::now();
        crate::flash::replaced(&c.new);
        // The app must have pasted before the next change is looked for.
        std::thread::sleep(Duration::from_millis(220).saturating_sub(pasted.elapsed()));
        text.splice(c.start..c.end, c.new.chars());
        caret = c.start + c.new.chars().count();
        done += 1;
    }
    std::thread::sleep(Duration::from_millis(250));
    if let Some(prev) = previous {
        restore(&prev);
    }
    *LAST.lock().unwrap() = Some(LastPaste { window, at: Instant::now(), ends_with_space: false, text: String::new() });
    Ok(done)
}

/// `effect`: shows where the text went, while the clipboard is not restored yet.
fn paste_now(text: &str, window: isize, effect: fn(&str)) -> Result<(), String> {
    let previous = snapshot();
    set_clipboard_text(text)?;
    send_ctrl_v();
    let pasted = Instant::now();
    effect(text);
    // The target app reads the clipboard asynchronously: wait before restoring.
    std::thread::sleep(Duration::from_millis(450).saturating_sub(pasted.elapsed()));
    if let Some(prev) = previous {
        restore(&prev);
    }
    if !text.trim().is_empty() {
        *LAST_TEXT.lock().unwrap() = Some((window, text.to_string()));
    }
    *LAST.lock().unwrap() = Some(LastPaste {
        window,
        at: Instant::now(),
        ends_with_space: text.ends_with(char::is_whitespace),
        text: text.to_string(),
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Manual check of the correction shortcut's reading and selection, on
    /// bench/field-test.html opened with ?f=two&v=...&sel=0-40 (a selection)
    /// or &at=10 (the sentence at the cursor), with a made-up correction:
    /// `STM_PROBE_ID=two STM_PROBE_ANSWER=... cargo test correct_probe -- --ignored --nocapture`.
    /// Selects the words to change, pastes nothing.
    #[test]
    #[ignore]
    fn correct_probe() {
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
        use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_AutomationIdPropertyId};
        let id = std::env::var("STM_PROBE_ID").unwrap_or_else(|_| "two".into());
        let answer = std::env::var("STM_PROBE_ANSWER").expect("STM_PROBE_ANSWER");
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let cond = uia
                .CreatePropertyCondition(UIA_AutomationIdPropertyId, &windows::Win32::System::Variant::VARIANT::from(windows::core::BSTR::from(id.as_str())))
                .unwrap();
            let el = uia.GetRootElement().unwrap().FindFirst(TreeScope_Descendants, &cond).expect("element not found");
            let (sentence, selection) = crate::caret::correction_target_in(&el).expect("nothing to correct");
            println!("selection {selection}: {:?} | {:?}", sentence.left, sentence.right);
            println!("proofread ok: {}", sentence.proofread_ok(&answer));
            let e = sentence.edit(&answer);
            println!("edit: {e:?}");
            if selection {
                println!("collapsed: {}", crate::caret::collapse_selection_in(&el, &sentence.left));
            }
            let span = crate::caret::Span { start: e.start, end: e.end, old: e.old, left: sentence.left, right: sentence.right };
            println!("selected: {}", crate::caret::select_span_in(&el, &span));
        }
    }

    /// Manual check of a sentence rewritten as a whole, on bench/field-test.html
    /// opened with ?f=two&v=Le%20rapport%20est%20pr%C3%AAt.%20Merci.&at=10 :
    /// `STM_PROBE_ID=two cargo test replace_probe -- --ignored --nocapture`.
    /// Pastes nothing unless the foreground window is that test page.
    #[test]
    #[ignore]
    fn replace_probe() {
        use voice_core::prompt::Surrounding;
        use voice_core::sentence::Sentence;
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
        use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_AutomationIdPropertyId};
        use windows::Win32::UI::WindowsAndMessaging::GetWindowTextW;
        let id = std::env::var("STM_PROBE_ID").unwrap_or_else(|_| "two".into());
        let answer = std::env::var("STM_PROBE_ANSWER").unwrap_or_else(|_| "Le rapport et les annexes sont prêts.".into());
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let cond = uia
                .CreatePropertyCondition(UIA_AutomationIdPropertyId, &windows::Win32::System::Variant::VARIANT::from(windows::core::BSTR::from(id.as_str())))
                .unwrap();
            let el = uia.GetRootElement().unwrap().FindFirst(TreeScope_Descendants, &cond).expect("element not found");
            el.SetFocus().unwrap();
            std::thread::sleep(Duration::from_millis(500));
            let (before, after) = crate::caret::read_around(&el, 1500, 300).expect("field not read");
            let sentence = Sentence::find(&Surrounding::new(&before, &after, 1500, 300)).expect("no sentence");
            println!("sentence: {:?} | {:?}", sentence.left, sentence.right);
            let e = sentence.edit(&answer);
            println!("edit: {e:?}");
            let span = crate::caret::Span { start: e.start, end: e.end, old: e.old, left: sentence.left, right: sentence.right };
            println!("expected field: {:?}", format!("{}{}{}", &before[..before.len() - span.left.len()], answer, &after[span.right.len()..]));
            // Only the selection: the paste is a real Ctrl+V, sent to the
            // foreground window, so it is checked by hand.
            println!("selected: {}", crate::caret::select_span_in(&el, &span));
            let mut title = [0u16; 256];
            let n = GetWindowTextW(GetForegroundWindow(), &mut title) as usize;
            if String::from_utf16_lossy(&title[..n]).starts_with("Field test") && std::env::var("STM_PROBE_PASTE").is_ok() {
                println!("replaced: {:?}", replace(&span, &e.new, &[]));
            }
        }
    }

    #[test]
    fn joins_consecutive_dictations() {
        *LAST.lock().unwrap() = Some(LastPaste { window: 7, at: Instant::now(), ends_with_space: false, text: String::new() });
        assert_eq!(join_with_previous("Second.", 7), " Second.");
        assert_eq!(join_with_previous(", and more", 7), ", and more");
        assert_eq!(join_with_previous("Elsewhere.", 8), "Elsewhere.");
        note_user_input();
        assert_eq!(join_with_previous("After a click.", 7), "After a click.");
    }
}

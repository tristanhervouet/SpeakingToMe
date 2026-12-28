//! Where the user is typing: the focused input field and the text cursor,
//! in physical screen pixels. Used to show the pill next to the field.
//!
//! UI Automation covers most apps (browsers, Office, Electron, WinUI); the
//! Win32 caret covers older apps. Nothing found: the pill keeps its usual
//! place at the bottom of the screen.
//!
//! [`text_around`] also reads the text on each side of the cursor, so the
//! dictated text can fit in. That text is never stored or logged.

use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetUBound, SafeArrayUnaccessData};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomation2, IUIAutomationElement, IUIAutomationTextPattern,
    IUIAutomationTextPattern2, IUIAutomationTextRange, IUIAutomationValuePattern, TextPatternRangeEndpoint_End,
    TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_EditControlTypeId, UIA_TextPattern2Id, UIA_TextPatternId,
    UIA_ValuePatternId,
};
use windows::Win32::UI::WindowsAndMessaging::{GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId};
use windows::core::Interface;

/// The focused field and, when known, the line the text cursor is on.
#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub field: Option<RECT>,
    pub caret: Option<RECT>,
}

fn valid(r: &RECT) -> bool {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    w >= 0 && h > 0 && w < 20_000 && h < 20_000
}

/// The box of each line of a text range.
unsafe fn range_rects(range: &IUIAutomationTextRange) -> Vec<RECT> {
    unsafe {
        let mut out = Vec::new();
        let Ok(sa) = range.GetBoundingRectangles() else { return out };
        if sa.is_null() {
            return out;
        }
        let count = SafeArrayGetUBound(sa, 1).map(|u| u + 1).unwrap_or(0) as usize;
        let mut data: *mut std::ffi::c_void = std::ptr::null_mut();
        if count >= 4 && SafeArrayAccessData(sa, &mut data).is_ok() {
            // left, top, width, height for each line.
            let v = std::slice::from_raw_parts(data as *const f64, count);
            for q in v.as_chunks::<4>().0 {
                let r = RECT {
                    left: q[0] as i32,
                    top: q[1] as i32,
                    right: (q[0] + q[2]) as i32,
                    bottom: (q[1] + q[3]) as i32,
                };
                if valid(&r) {
                    out.push(r);
                }
            }
            let _ = SafeArrayUnaccessData(sa);
        }
        let _ = SafeArrayDestroy(sa);
        out
    }
}

/// Bounding box of a text range (several lines: their union).
unsafe fn range_rect(range: &IUIAutomationTextRange) -> Option<RECT> {
    unsafe {
        range_rects(range).into_iter().reduce(|o, r| RECT {
            left: o.left.min(r.left),
            top: o.top.min(r.top),
            right: o.right.max(r.right),
            bottom: o.bottom.max(r.bottom),
        })
    }
}

/// Where a piece of text is on the screen, line by line, and the field it
/// is in (physical pixels).
#[derive(Debug, Clone, Default)]
pub struct Marks {
    pub field: Option<RECT>,
    pub lines: Vec<RECT>,
}

/// Same words, whatever the spaces and line breaks between them.
fn squash(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where `text`, just pasted, is: the characters right before the cursor,
/// if they hold exactly that text. `None` while the app has not pasted it
/// yet, or when the field cannot tell.
pub fn pasted_marks(text: &str) -> Option<Marks> {
    unsafe {
        let el = focused_element()?;
        if el.CurrentIsPassword().ok()?.as_bool() {
            return None;
        }
        let want = squash(&clean_text(text));
        if want.is_empty() {
            return None;
        }
        let caret = caret_range(&el)?;
        let chars = text.chars().filter(|&c| c != '\r').count() as i32;
        let breaks = text.matches('\n').count() as i32;
        // Some apps count a line break as two characters.
        let counts = if breaks > 0 { vec![chars, chars + breaks] } else { vec![chars] };
        for count in counts {
            let range = caret.Clone().ok()?;
            range.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &caret, TextPatternRangeEndpoint_End).ok()?;
            if range.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -count).ok()? != -count {
                continue;
            }
            if squash(&clean_text(&range.GetText(-1).ok()?.to_string())) == want {
                let lines = range_rects(&range);
                if lines.is_empty() {
                    return None;
                }
                let field = el.CurrentBoundingRectangle().ok().filter(valid);
                return Some(Marks { field, lines });
            }
        }
        None
    }
}

/// Where the selected text is (before it is replaced).
pub fn selection_marks() -> Option<Marks> {
    unsafe {
        let el = focused_element()?;
        let range = caret_range(&el)?;
        let lines = range_rects(&range);
        if lines.is_empty() {
            return None;
        }
        let field = el.CurrentBoundingRectangle().ok().filter(valid);
        Some(Marks { field, lines })
    }
}

/// The focused element of another app. A frozen app must not hold us back.
unsafe fn focused_element() -> Option<IUIAutomationElement> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        if let Ok(uia2) = uia.cast::<IUIAutomation2>() {
            let _ = uia2.SetConnectionTimeout(400);
            let _ = uia2.SetTransactionTimeout(400);
        }
        let el = uia.GetFocusedElement().ok()?;
        (el.CurrentProcessId().ok()? as u32 != std::process::id()).then_some(el)
    }
}

/// The caret (TextPattern2), else the selection (TextPattern).
unsafe fn caret_range(el: &IUIAutomationElement) -> Option<IUIAutomationTextRange> {
    unsafe {
        el.GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
            .ok()
            .and_then(|p| {
                let mut active = Default::default();
                p.GetCaretRange(&mut active).ok()
            })
            .or_else(|| {
                let p = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?;
                let ranges = p.GetSelection().ok()?;
                (ranges.Length().ok()? > 0).then(|| ranges.GetElement(0).ok()).flatten()
            })
    }
}

fn uia_target() -> Option<Target> {
    unsafe {
        let el = focused_element()?;
        let field = el.CurrentBoundingRectangle().ok().filter(valid);
        let range = caret_range(&el);
        let caret = range.and_then(|range| {
            // An empty range often has no box: take the next character.
            range_rect(&range).or_else(|| {
                range.ExpandToEnclosingUnit(TextUnit_Character).ok()?;
                range_rect(&range)
            })
        });
        (field.is_some() || caret.is_some()).then_some(Target { field, caret })
    }
}

/// The Win32 caret of the foreground window (older apps).
fn win32_caret() -> Option<RECT> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() {
            return None;
        }
        let thread = GetWindowThreadProcessId(fg, None);
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(thread, &mut info).ok()?;
        if info.hwndCaret.is_invalid() || !valid(&info.rcCaret) {
            return None;
        }
        let mut a = POINT { x: info.rcCaret.left, y: info.rcCaret.top };
        let mut b = POINT { x: info.rcCaret.right, y: info.rcCaret.bottom };
        if !ClientToScreen(info.hwndCaret, &mut a).as_bool() || !ClientToScreen(info.hwndCaret, &mut b).as_bool() {
            return None;
        }
        Some(RECT { left: a.x, top: a.y, right: b.x, bottom: b.y })
    }
}

/// Line breaks as "\n", without the placeholders some apps put for images
/// and other embedded objects.
fn clean_text(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n").replace(voice_core::prompt::is_invisible, "")
}

/// Text of the focused field before and after the cursor (a selection
/// counts as the cursor: the dictation replaces it), at most `max_before`
/// and `max_after` characters. `None` when the field cannot be read, or is a
/// password field. Call it off the UI thread.
pub fn text_around(max_before: i32, max_after: i32) -> Option<(String, String)> {
    unsafe { read_around(&focused_element()?, max_before, max_after) }
}

/// Longest selection the correction shortcut works on.
const MAX_SELECTION: i32 = 4000;

/// What the correction shortcut works on: the selected text (true), or else
/// the sentence at the cursor, or the one that ends just before it (false). `None` when the field cannot be read,
/// is a password field, or the selection is too long.
pub fn correction_target() -> Option<(voice_core::sentence::Sentence, bool)> {
    unsafe { correction_target_in(&focused_element()?) }
}

/// [`correction_target`] in a given field.
pub(crate) unsafe fn correction_target_in(el: &IUIAutomationElement) -> Option<(voice_core::sentence::Sentence, bool)> {
    use voice_core::prompt::Surrounding;
    use voice_core::sentence::Sentence;
    unsafe {
        // Also refuses password fields. A selection counts as the cursor.
        let (before, after) = read_around(el, 1500, 300)?;
        let selected = clean_text(&caret_range(el)?.GetText(MAX_SELECTION + 1).ok()?.to_string());
        if !selected.trim().is_empty() {
            if selected.chars().count() > MAX_SELECTION as usize {
                crate::log!("correct: selection too long");
                return None;
            }
            return Some((Sentence { left: selected, right: String::new(), before, after }, true));
        }
        // At the end of a sentence, the one just written.
        let field = Surrounding::new(&before, &after, 1500, 300);
        Sentence::find(&field).or_else(|| Sentence::previous(&field)).map(|s| (s, false))
    }
}

/// Puts the cursor at the end of the selection, if it still holds `expected`,
/// so that the part to correct can then be selected with [`select_span`].
pub fn collapse_selection(expected: &str) -> bool {
    unsafe { focused_element().is_some_and(|el| collapse_selection_in(&el, expected)) }
}

/// [`collapse_selection`] in a given field.
pub(crate) fn collapse_selection_in(el: &IUIAutomationElement, expected: &str) -> bool {
    unsafe {
        let collapse = || -> Option<()> {
            let caret = caret_range(el)?;
            if clean_text(&caret.GetText(-1).ok()?.to_string()) != expected {
                crate::log!("correct: the selection changed");
                return None;
            }
            caret.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &caret, TextPatternRangeEndpoint_End).ok()?;
            caret.Select().ok()?;
            std::thread::sleep(std::time::Duration::from_millis(40));
            Some(())
        };
        collapse().is_some()
    }
}

/// A part of the field to replace, around the cursor.
#[derive(Debug, Clone)]
pub struct Span {
    /// Characters from the cursor (negative: before it).
    pub start: i32,
    pub end: i32,
    /// What it must hold now.
    pub old: String,
    /// The field's text right before and after the cursor when the dictation
    /// started: if it changed since, nothing is selected.
    pub left: String,
    pub right: String,
}

/// Selects `span` in the focused field, after checking that the field has
/// not changed since the dictation started and that the selection holds
/// exactly the expected text. False (and nothing selected): the caller
/// inserts at the cursor instead. Call it off the UI thread.
pub fn select_span(span: &Span) -> bool {
    unsafe { focused_element().is_some_and(|el| try_select(&el, span).is_some()) }
}

/// [`select_span`] in a given field (tests).
#[cfg(test)]
pub fn select_span_in(el: &IUIAutomationElement, span: &Span) -> bool {
    unsafe { try_select(el, span).is_some() }
}

unsafe fn try_select(el: &IUIAutomationElement, span: &Span) -> Option<()> {
    unsafe {
        let caret = caret_range(el)?;
        // A selection made since: the user wants it replaced, not the sentence.
        if !caret.GetText(-1).ok()?.is_empty() {
            return None;
        }
        let (before, after) = read_around(el, span.left.chars().count() as i32 + 20, span.right.chars().count() as i32 + 20)?;
        if !before.ends_with(&span.left) || !after.starts_with(&span.right) {
            crate::log!("replace: the field changed, inserting instead");
            return None;
        }
        let range = caret.Clone().ok()?;
        // Widen outwards first, so neither end crosses the other.
        let moves = if span.start < 0 {
            [(TextPatternRangeEndpoint_Start, span.start), (TextPatternRangeEndpoint_End, span.end)]
        } else {
            [(TextPatternRangeEndpoint_End, span.end), (TextPatternRangeEndpoint_Start, span.start)]
        };
        for (endpoint, count) in moves {
            if count != 0 && range.MoveEndpointByUnit(endpoint, TextUnit_Character, count).ok()? != count {
                crate::log!("replace: could not reach the sentence");
                return None;
            }
        }
        if clean_text(&range.GetText(-1).ok()?.to_string()) != span.old {
            crate::log!("replace: unexpected text in the range");
            return None;
        }
        range.Select().ok()?;
        std::thread::sleep(std::time::Duration::from_millis(40));
        // Check what the app really selected.
        let selected = caret_range(el).and_then(|r| r.GetText(-1).ok()).map(|t| clean_text(&t.to_string()));
        if selected.as_deref() != Some(span.old.as_str()) {
            crate::log!("replace: the selection did not take");
            // Put the cursor back where it was, for the insertion.
            let _ = caret.Select();
            return None;
        }
        Some(())
    }
}

pub(crate) unsafe fn read_around(el: &IUIAutomationElement, max_before: i32, max_after: i32) -> Option<(String, String)> {
    unsafe {
        if el.CurrentIsPassword().ok()?.as_bool() {
            return None;
        }
        let caret = caret_range(el)?;
        // Browsers and Electron apps let a range run past the field into the
        // rest of the page: keep it inside the field's own text.
        let field = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok().and_then(|p| p.DocumentRange().ok());
        // Collapse a copy of the caret on its start, then stretch it backwards.
        let before = caret.Clone().ok()?;
        before.MoveEndpointByRange(TextPatternRangeEndpoint_End, &caret, TextPatternRangeEndpoint_Start).ok()?;
        before.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -max_before).ok()?;
        let after = caret.Clone().ok()?;
        after.MoveEndpointByRange(TextPatternRangeEndpoint_Start, &caret, TextPatternRangeEndpoint_End).ok()?;
        after.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, max_after).ok()?;
        if let Some(field) = &field {
            let starts_earlier = before
                .CompareEndpoints(TextPatternRangeEndpoint_Start, field, TextPatternRangeEndpoint_Start)
                .is_ok_and(|c| c < 0);
            if starts_earlier {
                let _ = before.MoveEndpointByRange(TextPatternRangeEndpoint_Start, field, TextPatternRangeEndpoint_Start);
            }
            let ends_later = after
                .CompareEndpoints(TextPatternRangeEndpoint_End, field, TextPatternRangeEndpoint_End)
                .is_ok_and(|c| c > 0);
            if ends_later {
                let _ = after.MoveEndpointByRange(TextPatternRangeEndpoint_End, field, TextPatternRangeEndpoint_End);
            }
        }
        let mut before = clean_text(&before.GetText(-1).ok()?.to_string());
        let mut after = clean_text(&after.GetText(-1).ok()?.to_string());
        // Last check against the field's value, when it has one (text boxes):
        // only what is really in the field is kept.
        if let Some(value) = field_value(el) {
            before = keep_end_in(&before, &value).to_string();
            after = keep_start_in(&after, &value).to_string();
        }
        if is_placeholder(&format!("{before}{after}"), &el.CurrentName().map(|n| n.to_string()).unwrap_or_default()) {
            // An empty rich editor (Teams) shows its placeholder as text: the
            // field is empty, and nothing in it must be selected.
            return Some((String::new(), String::new()));
        }
        Some((before, after))
    }
}

/// True when `text` is only the field's placeholder, its accessible name
/// ("Taper un message"), shown while the field is empty.
fn is_placeholder(text: &str, name: &str) -> bool {
    let bare = |t: &str| t.chars().filter(|c| !c.is_whitespace() && !voice_core::prompt::is_invisible(*c)).collect::<String>();
    let name = bare(name);
    !name.is_empty() && bare(text) == name
}

/// The whole text of a text box, through its value. An empty value is only
/// trusted for a plain edit box (some rich editors report an empty value).
unsafe fn field_value(el: &IUIAutomationElement) -> Option<String> {
    unsafe {
        let value = el.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId).ok()?.CurrentValue().ok()?;
        let value = clean_text(&value.to_string());
        let is_edit = el.CurrentControlType().is_ok_and(|t| t == UIA_EditControlTypeId);
        (!value.is_empty() || is_edit).then_some(value)
    }
}

/// The longest end of `text` found in `field`.
fn keep_end_in<'a>(text: &'a str, field: &str) -> &'a str {
    text.char_indices().map(|(i, _)| &text[i..]).find(|t| field.contains(t)).unwrap_or("")
}

/// The longest start of `text` found in `field`.
fn keep_start_in<'a>(text: &'a str, field: &str) -> &'a str {
    if field.contains(text) {
        return text;
    }
    text.char_indices().rev().map(|(i, _)| &text[..i]).find(|t| field.contains(t)).unwrap_or("")
}

/// Finds where the user is typing. Call it off the UI thread.
pub fn find() -> Option<Target> {
    let mut t = uia_target().unwrap_or(Target { field: None, caret: None });
    if t.caret.is_none() {
        t.caret = win32_caret();
    }
    (t.field.is_some() || t.caret.is_some()).then_some(t)
}

#[cfg(test)]
mod placeholder_tests {
    #[test]
    fn a_placeholder_is_not_text() {
        assert!(super::is_placeholder("Taper un message\u{200b}", "Taper un message"));
        assert!(super::is_placeholder("Taper un message\n", "Taper un message"));
        assert!(!super::is_placeholder("Bonjour", "Taper un message"));
        assert!(!super::is_placeholder("", ""));
    }
}

#[cfg(test)]
mod tests {
    use super::{keep_end_in, keep_start_in};

    #[test]
    fn keeps_only_the_text_of_the_field() {
        let field = "Standard delivery to Canada takes ";
        assert_eq!(keep_end_in("Page text.\nStandard delivery to Canada takes ", field), field);
        assert_eq!(keep_end_in("takes ", field), "takes ");
        assert_eq!(keep_end_in("Page text.", ""), "");
        assert_eq!(keep_start_in("\nMore page text after the field.", field), "");
        let field = "More data, smarter assistant";
        assert_eq!(keep_end_in("Page.\nMore data, ", field), "More data, ");
        assert_eq!(keep_start_in("smarter assistant\nPage text after.", field), "smarter assistant");
    }

    /// Manual check in a browser: open `bench/field-test.html?f=one` (one, two or three), then
    /// `STM_PROBE_ID=one cargo test field_probe -- --ignored --nocapture`:
    /// focuses the element with that id and reads around the cursor.
    #[test]
    #[ignore]
    fn field_probe() {
        use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
        use windows::Win32::UI::Accessibility::{CUIAutomation, IUIAutomation, TreeScope_Descendants, UIA_AutomationIdPropertyId};
        let id = std::env::var("STM_PROBE_ID").unwrap_or_else(|_| "one".into());
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
            let cond = uia
                .CreatePropertyCondition(UIA_AutomationIdPropertyId, &windows::Win32::System::Variant::VARIANT::from(windows::core::BSTR::from(id.as_str())))
                .unwrap();
            let el = uia.GetRootElement().unwrap().FindFirst(TreeScope_Descendants, &cond).expect("element not found");
            el.SetFocus().unwrap();
            std::thread::sleep(std::time::Duration::from_millis(500));
            println!("read: {:?}", super::read_around(&el, 1550, 350));
            // The same range without the limits, for comparison.
            use windows::Win32::UI::Accessibility::{TextPatternRangeEndpoint_End, TextPatternRangeEndpoint_Start, TextUnit_Character};
            let caret = super::caret_range(&el).unwrap();
            let r = caret.Clone().unwrap();
            r.MoveEndpointByUnit(TextPatternRangeEndpoint_Start, TextUnit_Character, -1550).unwrap();
            r.MoveEndpointByUnit(TextPatternRangeEndpoint_End, TextUnit_Character, 350).unwrap();
            println!("unbounded: {:?}", r.GetText(-1).unwrap().to_string());
        }
    }

    /// Manual check of where a text already typed is: put the cursor right
    /// after `STM_PROBE_TEXT` in a field, then
    /// `cargo test marks_probe -- --ignored --nocapture` within 3 seconds.
    #[test]
    #[ignore]
    fn marks_probe() {
        let text = std::env::var("STM_PROBE_TEXT").expect("STM_PROBE_TEXT");
        std::thread::sleep(std::time::Duration::from_secs(3));
        let t = std::time::Instant::now();
        println!("marks in {} ms: {:?}", t.elapsed().as_millis(), super::pasted_marks(&text));
    }

    /// Manual check: `cargo test caret_probe -- --ignored --nocapture`,
    /// then put the cursor in a field of another app within 2 seconds.
    #[test]
    #[ignore]
    fn caret_probe() {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let t = std::time::Instant::now();
        let found = super::find();
        println!("app {:?}", crate::context::active_app().map(|a| a.exe));
        println!("found in {} ms: {found:?}", t.elapsed().as_millis());
        let t = std::time::Instant::now();
        let around = super::text_around(1500, 300);
        println!("text around the cursor in {} ms: {around:?}", t.elapsed().as_millis());
    }
}

//! Where the user is typing: the focused input field and the text cursor,
//! in physical screen pixels. Used to show the pill next to the field.
//!
//! UI Automation covers most apps (browsers, Office, Electron, WinUI); the
//! Win32 caret covers older apps. Nothing found: the pill keeps its usual
//! place at the bottom of the screen.

use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayDestroy, SafeArrayGetUBound, SafeArrayUnaccessData};
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomation2, IUIAutomationTextPattern, IUIAutomationTextPattern2,
    IUIAutomationTextRange, TextUnit_Character, UIA_TextPattern2Id, UIA_TextPatternId,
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

/// Bounding box of a text range (several lines: their union).
unsafe fn range_rect(range: &IUIAutomationTextRange) -> Option<RECT> {
    unsafe {
        let sa = range.GetBoundingRectangles().ok()?;
        if sa.is_null() {
            return None;
        }
        let mut out: Option<RECT> = None;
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
                    out = Some(match out {
                        None => r,
                        Some(o) => RECT {
                            left: o.left.min(r.left),
                            top: o.top.min(r.top),
                            right: o.right.max(r.right),
                            bottom: o.bottom.max(r.bottom),
                        },
                    });
                }
            }
            let _ = SafeArrayUnaccessData(sa);
        }
        let _ = SafeArrayDestroy(sa);
        out
    }
}

fn uia_target() -> Option<Target> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        // A frozen app must not hold the pill back.
        if let Ok(uia2) = uia.cast::<IUIAutomation2>() {
            let _ = uia2.SetConnectionTimeout(400);
            let _ = uia2.SetTransactionTimeout(400);
        }
        let el = uia.GetFocusedElement().ok()?;
        if el.CurrentProcessId().ok()? as u32 == std::process::id() {
            return None;
        }
        let field = el.CurrentBoundingRectangle().ok().filter(valid);
        // The caret (TextPattern2), else the selection (TextPattern).
        let range = el
            .GetCurrentPatternAs::<IUIAutomationTextPattern2>(UIA_TextPattern2Id)
            .ok()
            .and_then(|p| {
                let mut active = Default::default();
                p.GetCaretRange(&mut active).ok()
            })
            .or_else(|| {
                let p = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId).ok()?;
                let ranges = p.GetSelection().ok()?;
                (ranges.Length().ok()? > 0).then(|| ranges.GetElement(0).ok()).flatten()
            });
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

/// Finds where the user is typing. Call it off the UI thread.
pub fn find() -> Option<Target> {
    let mut t = uia_target().unwrap_or(Target { field: None, caret: None });
    if t.caret.is_none() {
        t.caret = win32_caret();
    }
    (t.field.is_some() || t.caret.is_some()).then_some(t)
}

#[cfg(test)]
mod tests {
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
    }
}

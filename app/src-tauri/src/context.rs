//! Which app the user is dictating into, and its category (email, chat...).
//! The window title is read only to recognise web apps in a browser; it is
//! never stored or logged.

use serde::Serialize;

pub const CATEGORIES: [&str; 5] = ["email", "messaging", "ai", "document", "other"];

/// Apps whose fields are never read, even when the option is on: password
/// managers (their password fields are skipped anyway, but not the rest).
const NO_FIELD_TEXT: [&str; 11] = [
    "1password", "bitwarden", "keepass", "keepassxc", "dashlane", "lastpass", "enpass", "keeperpasswordmanager",
    "roboform", "nordpass", "proton pass",
];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ActiveApp {
    /// Executable name without extension, lowercase ("outlook", "chrome").
    pub exe: String,
    pub category: &'static str,
    /// True for browsers: the category comes from the site, not the app.
    pub is_browser: bool,
    /// The foreground window, to recognise the next dictation into it.
    #[serde(skip)]
    pub window: isize,
}

impl ActiveApp {
    /// Whether the text of its fields may be read (when the user allows it).
    pub fn field_text_allowed(&self) -> bool {
        !NO_FIELD_TEXT.contains(&self.exe.as_str())
    }
}

const BROWSERS: [&str; 10] =
    ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc", "comet", "iexplore", "zen"];

/// Built-in categories for desktop apps.
fn category_of_exe(exe: &str) -> &'static str {
    match exe {
        "outlook" | "olk" | "thunderbird" | "mailspring" | "hxoutlook" | "em client" | "mailbird" => "email",
        "teams" | "ms-teams" | "slack" | "discord" | "whatsapp" | "telegram" | "signal" | "messenger"
        | "skype" | "zoom" | "element" => "messaging",
        "code" | "cursor" | "windsurf" | "claude" | "chatgpt" | "idea64" | "pycharm64" | "webstorm64"
        | "rider64" | "windowsterminal" | "wezterm-gui" | "alacritty" | "zed" | "antigravity" => "ai",
        "winword" | "soffice" | "swriter" | "notepad" | "notepad++" | "obsidian" | "notion" | "onenote"
        | "wordpad" | "typora" | "evernote" => "document",
        _ => "other",
    }
}

/// For browsers: the site, from the end of the window title.
fn category_of_title(title: &str) -> &'static str {
    let t = title.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if has(&["gmail", "outlook", "proton mail", "yahoo mail", "zimbra", "roundcube", "boîte de réception", "inbox"]) {
        "email"
    } else if has(&["whatsapp", "messenger", "slack", "discord", "microsoft teams", "telegram", "google chat", "linkedin"]) {
        "messaging"
    } else if has(&["chatgpt", "claude", "gemini", "perplexity", "le chat", "copilot", "mistral ai", "ai studio"]) {
        "ai"
    } else if has(&["google docs", "google document", "word", "notion", "confluence", "dropbox paper"]) {
        "document"
    } else {
        "other"
    }
}

pub fn classify(exe: &str, title: &str) -> (&'static str, bool) {
    if BROWSERS.contains(&exe) {
        (category_of_title(title), true)
    } else {
        (category_of_exe(exe), false)
    }
}

/// The foreground window's app, if it is not ours.
pub fn active_app() -> Option<ActiveApp> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId};
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return None;
        }
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len)
            .is_ok();
        let _ = CloseHandle(process);
        if !ok {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let exe = std::path::Path::new(&path).file_stem()?.to_string_lossy().to_lowercase();
        let mut title = [0u16; 512];
        let n = GetWindowTextW(hwnd, &mut title) as usize;
        let title = String::from_utf16_lossy(&title[..n.min(512)]);
        let (category, is_browser) = classify(&exe, &title);
        Some(ActiveApp { exe, category, is_browser, window: hwnd.0 as isize })
    }
}

#[cfg(test)]
mod tests {
    use super::classify;

    #[test]
    fn recognises_apps_and_sites() {
        assert_eq!(classify("outlook", ""), ("email", false));
        assert_eq!(classify("slack", ""), ("messaging", false));
        assert_eq!(classify("chrome", "Boîte de réception (3) - moi@gmail.com - Gmail - Google Chrome"), ("email", true));
        assert_eq!(classify("msedge", "ChatGPT - Microsoft Edge"), ("ai", true));
        assert_eq!(classify("firefox", "Wikipedia — Mozilla Firefox"), ("other", true));
        assert_eq!(classify("unknown", "anything"), ("other", false));
    }
}

# Speaking To Me

Voice dictation for Windows: hold a key, speak, release, and clean text is typed where your cursor is, in any app.

Built with [Tauri 2](https://tauri.app) (Rust + WebView2), React 19 and TypeScript. The interface is available in English and French and follows your Windows language.

<p align="center">
  <a href="https://github.com/tristanhervouet/SpeakingToMe/releases/latest/download/SpeakingToMe-setup.exe"><img src="https://img.shields.io/badge/Download_for_Windows-0f766e?style=for-the-badge&logo=data:image/svg%2bxml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHZpZXdCb3g9IjAgMCAyNCAyNCI+PHBhdGggZmlsbD0id2hpdGUiIGQ9Ik0wIDMuNWw5LjgtMS4zdjkuNEgwem0xMC45LTEuNUwyNCAwdjExLjVIMTAuOXpNMCAxMi42aDkuOHY5LjRMMCAyMC42em0xMC45IDBIMjRWMjRsLTEzLjEtMS44eiIvPjwvc3ZnPg==" alt="Download for Windows" height="44"></a>
  <br>
  <a href="https://github.com/tristanhervouet/SpeakingToMe/releases/latest"><img src="https://img.shields.io/github/v/release/tristanhervouet/SpeakingToMe?label=latest%20version&color=0f766e" alt="Latest version"></a>
  <br>
  <sub>Windows 10/11 · 64-bit installer · no administrator rights needed</sub>
</p>

<p align="center">
  <img src="docs/screenshots/home.png" alt="Home: history of dictations, words this week, words per minute" width="820">
</p>

## Features

- **Dictate anywhere**: hold Left Ctrl (or your own shortcut: a key combination, a single key, a mouse side button), speak, release. The text is pasted into the app you are using.
- **Hands-free**: double-tap the key, speak as long as you like, tap again to finish. Escape cancels.
- **Floating microphone button**: always on top, draggable, three sizes, adjustable transparency, can be hidden from the tray menu. Its language label switches between your favourite languages in one click.
- **Multilingual**: the language is detected automatically, including sentences that mix French and English, or it can be forced.
- **Clean text**: filler words, repetitions and self-corrections ("Tuesday, no, Wednesday") are removed; three styles (formal, casual, very casual) and three correction levels.
- **Adapted to each app**: email, chat, AI prompts and code, documents. The text is laid out differently for each, and you choose the style per kind of app.
- **Dictionary**: names and terms to spell your way, and automatic replacements (`btw → by the way`).
- **History and statistics**: searchable history, paste again, edit; words per minute, time saved, activity calendar.
- **Sync between your PCs** through OneDrive, Google Drive or Dropbox: dictionary, app styles, history, statistics and shared settings, end-to-end encrypted with your passphrase (API keys stay on each PC).
- **Built-in updates** from GitHub Releases.

## Screenshots

| Statistics | Styles by app |
| --- | --- |
| <img src="docs/screenshots/statistics.png" alt="Statistics: words dictated, speed, time saved, activity calendar"> | <img src="docs/screenshots/styles.png" alt="Style and correction level for each kind of app"> |
| **Dictionary** | **Settings (dark theme)** |
| <img src="docs/screenshots/dictionary.png" alt="Dictionary of names, terms and replacements"> | <img src="docs/screenshots/settings-dark.png" alt="Settings: shortcut, floating button, languages"> |

<sub>Screenshots made with demo data: `npm run dev` in `app/`, then open `http://localhost:1430/?demo&page=1` (pages 0 to 4, add `&theme=dark` or `&lang=fr`).</sub>

## Voice services

Speaking To Me uses your own API keys:

- **Mistral** (recommended): Voxtral transcription, then Mistral Medium to clean up the text. Hosted in Europe. Key: [console.mistral.ai](https://console.mistral.ai/api-keys).
- **Google Gemini** (optional backup, used if Mistral does not answer): key from [Google AI Studio](https://aistudio.google.com/app/apikey).

The keys are checked with the service, then stored encrypted with Windows (DPAPI) on your PC.

## Install

1. Download `SpeakingToMe-setup.exe` from the [latest release](../../releases/latest).
2. Run it. Speaking To Me installs for the current user and opens its first-run setup: API key, microphone, a try.
3. Hold Left Ctrl and speak.

Once installed, Speaking To Me checks for new versions on startup and every few hours, and you can update from the home page or **Settings → About**.

## Privacy

- **No audio is stored**: each recording is sent to the voice service, then discarded.
- The text history stays on your PC, for as long as you choose (always, 365, 30 or 7 days, or never). Statistics keep numbers per day, never text.
- The window title of the app you dictate into is read only to recognise the website in a browser (Gmail, ChatGPT…); it is never stored.
- Sync is off by default. When it is on, each PC writes an encrypted file (XChaCha20-Poly1305, key derived from your passphrase with Argon2) in the folder you choose; the cloud service only sees encrypted data.
- Dictated requests ("write an email to…") are typed as text, never carried out by the AI.

## Development

See [HANDOFF.md](HANDOFF.md) for the architecture, the build, the release process and the provider bench.

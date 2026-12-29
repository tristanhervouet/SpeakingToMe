# Speaking To Me — handoff notes

Voice dictation for Windows. Rust workspace: the shared core in `crates/voice-core`, the Tauri app in `app/`, the provider bench in `tools/bench`. An Android keyboard (Kotlin IME + `voice-core` through UniFFI) is planned.

## Getting started on a new PC

Requirements: Node.js, Rust (rustup), Visual Studio Build Tools ("Desktop development with C++"), WebView2 (already on Windows 11).

```powershell
cd app
npm install
npm run tauri dev      # development; set STM_DATA_DIR to use a separate data folder
npm run tauri build    # NSIS installer -> target/release/bundle/nsis/
cargo test --workspace # from the repository root
```

Building the installer needs `TAURI_SIGNING_PRIVATE_KEY` (and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, empty) set, because updater artifacts are signed. The key is in `~/.tauri/speaking-to-me.key` on the development PC and in the repository secrets; never commit it.

## Releasing

1. Bump the version in `Cargo.toml` (workspace), `app/package.json` and `app/src-tauri/tauri.conf.json`.
2. Commit, then `git tag vX.Y.Z` and `git push --tags`.
3. `.github/workflows/release.yml` runs the tests, builds and signs the installer, and publishes the release with `latest.json` (read by the built-in updater) and `SpeakingToMe-setup.exe` (stable download link).

## How the app works

- First run: API keys (checked with the provider, then encrypted with Windows DPAPI in `keys.bin`), microphone with a level meter, a try box.
- Push-to-talk on Left Ctrl (or Right Ctrl, Right Alt, or a recorded custom shortcut: a combination such as Ctrl+Space, a single key such as F8, or a mouse side button): low-level keyboard and mouse hooks; a dictation starts only if the shortcut is held for the hold time (0.3 s by default, adjustable). A custom shortcut's main key is swallowed; a single modifier key never is. Other keys or mouse clicks while it is held cancel it, so Ctrl+C and Ctrl+click keep working. AltGr's fake Ctrl is ignored.
- Hands-free: double-tap the key (or click the floating button), speak, tap again (or click) to finish. Escape cancels a recording or a dictation being written; it is swallowed only while a dictation runs. A recording stops by itself after one minute.
- Pipeline: Voxtral Mini Transcribe 3 then Mistral Medium, with Gemini Flash (one call) as fallback. Silence before and after the speech is trimmed before sending; the connection to the provider is opened while the user speaks. Each request has a timeout that leaves time for the fallback.
- Paste: the text goes to the clipboard (marked so clipboard managers such as WinPaste skip it), Ctrl+V is sent, then the previous clipboard content (all formats: text, images, files) is restored. If the target app runs as administrator, Windows blocks the paste: the text is left in the clipboard and the pill says so.
- Floating button (on by default, bottom centre, under the pill): non-activating, draggable, position saved, three sizes, adjustable opacity at rest (opaque on hover and while dictating), shown or hidden from the tray menu; if a click takes the focus, it is given back to the previous app before pasting.
- Dictionary page: terms (sent to Voxtral as `context_bias` and to the rewrite prompt) and `a -> b` replacements applied after the rewrite. Stored in SQLite (`speaking-to-me.db`) with `updated_at`/`deleted` for a future sync.
- Styles page: style and correction level per kind of app (email, messages, AI prompts and code, documents, other). The foreground app is recognised by its executable, or for browsers by the site in the window title (read at dictation time, never stored or logged); the rewrite prompt is told where the text goes. Each app the user dictated into is listed and its category can be overridden.
- Follow on from the text already written (option per kind of app, page Styles, off by default): when a recording starts, `caret::text_around` reads up to 1,500 characters before the cursor and 300 after it through UI Automation (never in password fields or password managers). Browsers and Electron apps let a UI Automation range run past the field into the whole page, so the range is clamped to the field's own `DocumentRange`, then checked against its value when it has one (`bench/field-test.html` and the ignored `field_probe` test check this). In the middle of a sentence the transcript's capital letter is dropped before the rewrite, and when the sentence goes on after the cursor so is its final punctuation (`Surrounding::prepare_transcript`); words the model copies from the field anyway are removed (`Surrounding::strip_repeats`). The rewrite prompt receives them so the dictation fits in (capital letter or not, agreement, names already written); the spaces around the pasted text are added by `Surrounding::spacing`. A field that cannot be read is replaced by the last dictations into the same window (5 minutes). The text is only kept in memory for the request: never logged (only its length), stored or synced. Plan and bench: `docs/PLAN-CORRECTION-CONTEXTUELLE.md`.
- Rewrite the whole sentence (sub-option of the one above, off by default, never at level raw, only with text read from the field itself): `voice_core::sentence::Sentence` cuts the sentence around the cursor, the model returns it whole with the dictation inside (`SENTENCE_RULE`), `Sentence::keeps_existing` refuses an answer that loses existing words or adds words not said, and `Sentence::edit` keeps only the changed part, on word boundaries. `insert::replace` selects exactly that part with UI Automation (`caret::select_span`: the field must still hold the same sentence, the range must hold the expected text, and the app's selection is read back) and pastes over it. When anything does not match, nothing is touched: `Pipeline::rewrite` rewrites the transcript again for a plain insertion (level 1). The ignored `replace_probe` test checks the selection on `bench/field-test.html` (`?f=two&v=...&at=10`) and pastes only if the test page is in front and `STM_PROBE_PASTE` is set. Bench: the "sentence" cases of `cargo run -p bench -- text`.
- Correct a text (page Correction, shortcut `correct_shortcut`, none by default, never a modifier alone): `hotkey` sends `HotkeyEvent::Correct`, swallowing the key. `caret::correction_target` reads the selection (up to 4,000 characters) or else the sentence at the cursor, `prompt::correct_system` with Mistral Small (`MISTRAL_CORRECT_MODEL`, Gemini as fallback) proofreads it, `Sentence::proofread_ok` refuses an answer that changes more than a third of the words, and `sentence::changes` splits the answer into separate word-level changes (LCS on words; more than eight make one block). They are shown in the correction bubble (window `proposal`, `Proposal.tsx`, non-activating so the selection stays) and applied only on Apply (its button, or the correction shortcut again): `insert::apply_changes` selects each change exactly and pastes over it, from the last to the first (a selection is first collapsed to its end by `caret::collapse_selection`). Escape, the Ignore button, typing or clicking elsewhere drop it; so does a 90-second timeout. Its cost is counted with `history::record_usage` in the `mistral_small_*` usage columns, priced apart. The ignored `correct_probe` test checks the reading and selection on `bench/field-test.html` (`&sel=start-end` selects text). Default shortcut: Ctrl+Shift+C.
- Custom instructions per kind of app (`CategoryStyle.instructions`, page Styles, at most 600 characters): sent in `<user_style>` tags to the rewrite prompt (`instructions_rule`, both pipelines) and to the proofreading prompt, where only spelling and form conventions are applied (`correct_instructions_rule`).
- History (home page): dictated texts grouped by day, searchable, with copy, paste again, edit (new words are offered for the dictionary) and delete. Kept on this PC for a chosen time (always, 365, 30 or 7 days, or never); audio is never kept. Erasing the history keeps the statistics.
- Statistics page: words, speaking speed (words per minute of speech), time saved against typing at 40 wpm, words corrected by the rewrite, a one-year activity calendar with streaks, and words per kind of app. Stored per day as numbers only (`daily_stats`).
- Quick language switch: favourite languages (settings) offered by a label on the floating button (click to cycle) and a submenu of the tray icon.
- Sync (`sync.rs`, same design as WinPaste): a cloud-synced folder `SpeakingToMe-Sync` with `meta.json` (salt and passphrase check) and one encrypted snapshot per PC in `devices/<id>.stm`, written only by that PC. Each PC merges the others: dictionary, user-chosen app categories and history by `updated_at` (most recent wins; erasing the history leaves empty `deleted` markers so it propagates); statistics are not merged but kept per device in `remote_stats` and added up; shared settings (`SyncedSettings`) follow the most recent change. API keys, microphone, shortcut and button position stay on each PC. The sync key is kept with DPAPI in `sync.key`. A folder watcher picks up the other PC's file within about a second; otherwise a pass runs every 30 s.
- Tauri must not register for raw keyboard input (`device_event_filter(Always)`), otherwise Windows never calls the low-level keyboard hook.
- The pill at the bottom of the screen never takes the focus (WS_EX_NOACTIVATE) and ignores the mouse.
- No audio is written to disk. Settings: `%APPDATA%\com.speakingtome.app\settings.json`.

## Data

| File (in `%APPDATA%\com.speakingtome.app`) | Content |
|---|---|
| `settings.json` | Settings (no secrets). |
| `keys.bin` | API keys, encrypted with DPAPI. |
| `speaking-to-me.db` | SQLite: dictionary, app rules, history (`dictation`), daily statistics (`daily_stats`). Rows carry `updated_at`/`deleted` for a future sync. |
| `sync.key` | Sync key derived from the passphrase, encrypted with DPAPI. |
| `app.log` | Events and timings of the last run (no dictated text, no keys other than the trigger). |

## Layout

| Path | Role |
|---|---|
| `crates/voice-core` | Shared Rust core (no UI): audio encoding, providers, prompts, dictionary, metrics, pipeline. Will be used by the Tauri app and, through UniFFI, by the Android keyboard. |
| `app` | Windows app: Tauri 2 + React 19 (`src-tauri` is a workspace member). |
| `tools/bench` | Phase 0 CLI: record samples, list models, compare pipelines. |
| `bench/samples` | Your recordings (`name.wav`) and expected texts (`name.txt`). Ignored by git. |
| `bench/dictionary.txt` | Test dictionary: terms, and `source -> target` replacements. |
| `bench/results` | Markdown reports. Ignored by git. |

## Provider bench (phase 0)

### Pipelines

| Pipeline | Speech-to-text | Rewrite |
|---|---|---|
| `mistral` | Voxtral (`voxtral-mini-transcribe-3-1`, vocabulary via `context_bias`) | `mistral-medium-latest` |
| `fireworks` | Whisper v3 turbo (not available on the current account) | inkling-2-mini |
| `gemini` | Gemini Flash (transcription prompt) | Gemini Flash |
| `voxtral-small+mistral` | Voxtral Small (`voxtral-small-transcribe-3`) | `mistral-medium-latest` |
| `gemini-transcribe+mistral` | Gemini 3.5 Transcribe (audio only, no system prompt; 10 requests/min on Tier 1) | `mistral-medium-latest` |
| `gemini-1shot` | Gemini Flash: audio straight to final text in one call | — |
| `a+b` | Mix, e.g. `fireworks+mistral` | |

Every model can be changed in `.env` (see `.env.example`).

### Running the bench

Requirements: Rust (rustup) and Visual Studio Build Tools, as for WinPaste.

```powershell
Copy-Item .env.example .env          # then put your API keys in .env
cargo run -p bench -- ui             # page to record the phrases and run the comparison
cargo run -p bench -- models         # check the keys and see the available models
cargo run -p bench -- devices        # list microphones
cargo run -p bench -- record rdv-mardi                       # Enter to stop, then type the expected text
cargo run -p bench -- record mix-fr-en --device "HS80"       # pick a microphone by name
cargo run -p bench -- run                                    # all pipelines, auto language
cargo run -p bench -- run --pipelines mistral,fireworks+mistral --repeat 3 --style casual
cargo run -p bench -- text                                   # text only: dictation with the field's text, proofreading
cargo run -p bench -- text --models mistral-medium-latest,gemini --filter accord
```

`text` runs the cases of `bench/text-cases.json` without audio: each dictation case gives the text already in the field and the raw transcript, and is run with and without that text; each correction case gives a text to proofread. Answers are scored against the expected text, capital letters and punctuation included (`accept` lists other right answers). See `docs/PLAN-CORRECTION-CONTEXTUELLE.md`.

`ui` opens http://localhost:7878 (local only): the phrases to read, a Record/Stop button per phrase with no length limit, playback, the expected text, and the comparison with its report.

`run` options: `--lang auto|fr|en`, `--style formal|casual|very-casual`, `--level raw|clean|rewrite`, `--repeat N` (median latency), `--filter <name part>`.

The report gives, per pipeline, the average latency (speech-to-text + rewrite), the cost in ms per second of audio, and the word error rate (WER) of the raw and final text against your expected text.

#### Suggested samples

1. Short French sentence (`court-fr`).
2. Short English sentence (`short-en`).
3. Mixed French and English (`mix-fr-en`): "Est-ce que tu peux check le pull request avant le meeting ?"
4. Self-correction (`autocorrection`): "On se voit mardi, euh non, plutôt mercredi."
5. Proper nouns from the dictionary (`noms-propres`): WinPaste, Linguise, Elementor.
6. A long dictation, 30 to 60 s (`long-fr`).
7. A dictated request that must not be answered (`injection`): "Écris un email à Paul pour lui dire que je serai en retard."

Results on the 8 reference phrases (November 2026): Voxtral Mini Transcribe 3 + Mistral Medium, 1.6 s and 3 % word error rate after rewriting; Gemini Flash in one call, 3.8 s and 6 %. Mistral Small translated mixed French/English sentences and was dropped.

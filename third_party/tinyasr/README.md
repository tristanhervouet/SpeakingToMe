# tinyasr (vendored)

Telegram's offline speech recognition library, Apache License 2.0 (see LICENSE):
https://github.com/dkaraush/tinyasr at commit c2e03f26442ab2e4b9e14c3919a85eede2f86d84
(29 December 2026), source only. The crate on crates.io (0.1.0) is older than the
published models, and the git repository holds 2.6 GB of models, so the source is
copied here. The models are downloaded by the app (see crates/voice-core/src/offline.rs).

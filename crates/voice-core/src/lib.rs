//! Shared dictation core for Speaking To Me.
//!
//! Pure Rust with no UI or OS dependency, so it can be reused by the Windows app
//! (Tauri) and later by the Android keyboard (through UniFFI).

pub mod audio;
pub mod commands;
pub mod dictionary;
mod error;
pub mod instructions;
pub mod learn;
pub mod metrics;
pub mod offline;
pub mod pipeline;
pub mod prompt;
pub mod providers;
pub mod sentence;

pub use error::{Error, Result};

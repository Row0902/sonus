//! Adapters: every module here talks to something outside the process.
//!
//! `platform` is the only place that selects an implementation at compile time; see
//! `CONTRACT.md` §3.

pub mod adapters;
pub mod cpal_mic;
pub mod enigo_clipboard;
pub mod hf_client;
pub mod hud_window;

/// The log-mel frontend an ONNX speech checkpoint expects.
#[cfg(feature = "asr-onnx")]
pub mod mel_frontend;
pub mod platform;

//! Pure domain layer: value types, invariants and port traits.
//!
//! Nothing in this module may name an operating system API, a platform crate or the UI
//! framework. `CONTRACT.md` §3 and `scripts/contract-check.sh` enforce that boundary, which is
//! what keeps `domain` and `application` unchanged when a new platform arrives.

pub mod audio;
pub mod dictation;
pub mod genai_speech;
pub mod hardware;
pub mod listening;
pub mod model;
pub mod ports;

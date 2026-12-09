//! No-op replacement for the `static_vcruntime` crate.
//!
//! The real crate emits `/DEFAULTLIB:libcmt.lib` into every Windows link, forcing the static C
//! runtime. `ort-sys` ships prebuilt objects built against the dynamic runtime, so the two cannot
//! coexist. See `README.md` next to this file and `CONTRACT.md` §2.

/// Does nothing, on purpose: the binary keeps the dynamic C runtime.
pub fn metabuild() {}

//! Build script: generates the Tauri context for the Sonus binary.
//!
//! Kept minimal and deterministic, as the crate-level lint policy requires.
fn main() {
    tauri_build::build();
}

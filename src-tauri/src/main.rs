//! Binary entry point: hands control to the library so the crate stays testable.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    sonus::run();
}

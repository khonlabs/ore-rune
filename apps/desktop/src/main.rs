//! The native binary. Everything lives in the `ore_desktop` library, so other hosts (a web build,
//! a packaged Windows library) can start the same app.

#![forbid(unsafe_code)]
// A release build on Windows opens no console window beside Ore's own.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

fn main() {
    ore_desktop::run();
}

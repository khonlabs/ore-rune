//! Ore's installer for Windows, which carries the release it installs (`pack.rs` puts them together)
//! in the person's own `%LOCALAPPDATA%\Programs\Ore`, without asking for an administrator, and then
//! opens it: Rune's per-user installer, as [`ore_update::setup`] configures it. `--quiet` keeps it
//! from saying what went wrong, `--no-launch` from opening Ore.

#![forbid(unsafe_code)]
// A release build opens no console window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    ore_update::setup::install(env!("CARGO_PKG_VERSION"));
    eprintln!("error: nothing to install: this program carries no Ore, or this isn't Windows");
    ExitCode::FAILURE
}

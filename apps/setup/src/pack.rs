//! Puts Ore's `setup.exe` together for a release (scripts/release/windows.sh): the installer as Cargo
//! built it (`main.rs`), carrying the zip that copies of Ore update from.
//!
//!     ore-setup-pack <ore-setup.exe> <release.zip> <setup.exe to write>

#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [launcher, zip, setup] = paths.as_slice() else {
        eprintln!("usage: ore-setup-pack <ore-setup.exe> <release.zip> <setup.exe to write>");
        return ExitCode::from(2);
    };
    match pack(launcher, zip, setup) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("error: {why}");
            ExitCode::FAILURE
        }
    }
}

/// Writes `setup`: `launcher` carrying `zip`, as this version of Ore.
fn pack(launcher: &PathBuf, zip: &PathBuf, setup: &PathBuf) -> Result<(), String> {
    let read = |path: &PathBuf| fs::read(path).map_err(|e| format!("{}: {e}", path.display()));
    let whole = ore_update::setup::put_together(read(launcher)?, &read(zip)?, env!("CARGO_PKG_VERSION"))?;
    fs::write(setup, whole).map_err(|e| format!("{}: {e}", setup.display()))
}

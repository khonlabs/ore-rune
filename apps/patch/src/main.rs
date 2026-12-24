//! Makes the patch that turns an older release of Ore into a newer one, for Ore's updater to download
//! in place of the whole newer release (scripts/release/patches.sh). It is in Rune's own format
//! (`rnpatch-v1`), and proved before it is kept: applied to the older release as the updater applies
//! it, it gives the newer one, file for file.
//!
//!     ore-patch <older download> <its folder> <newer download> <its folder> <patch to write>
//!
//! A download is what the feed names, a zip, and its folder what the updater keeps of it and patches:
//! Ore.app itself on a Mac, what the zip holds on Windows. A patch not worth downloading in place of
//! the newer release isn't written.

#![forbid(unsafe_code)]

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rune_update::delta::{DiffOptions, apply_patch, create_patch};
use rune_update::packaging::manifest::sha256_reader;

fn main() -> ExitCode {
    let paths: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [older, older_folder, newer, newer_folder, patch] = paths.as_slice() else {
        eprintln!("usage: ore-patch <older download> <its folder> <newer download> <its folder> <patch to write>");
        return ExitCode::from(2);
    };
    let release = |download, folder| Release::read(download, folder);
    let made = release(older, older_folder).and_then(|older| make(&older, &release(newer, newer_folder)?, patch));
    match made {
        Ok(made) => {
            println!("{}: {made}", patch.display());
            ExitCode::SUCCESS
        }
        Err(why) => {
            fs::remove_file(patch).ok();
            eprintln!("error: {why}");
            ExitCode::FAILURE
        }
    }
}

/// One release of Ore, for one kind of computer.
struct Release<'a> {
    /// The download's SHA-256, by which a copy of Ore and the feed know the release.
    sha256: String,
    /// The download's length, in bytes.
    size: u64,
    folder: &'a Path,
}

impl<'a> Release<'a> {
    fn read(download: &Path, folder: &'a Path) -> Result<Self, String> {
        let mut file = File::open(download).map_err(|e| format!("{}: {e}", download.display()))?;
        let (size, sha256) = sha256_reader(&mut file).map_err(|e| e.to_string())?;
        Ok(Self { sha256: sha256.to_hex(), size, folder })
    }
}

/// What became of a patch.
#[derive(Debug, PartialEq, Eq)]
enum Made {
    /// It is written, `size` bytes in place of a download of `whole`.
    Written { size: u64, whole: u64 },
    /// It isn't: at `size` bytes, it saves too little of `whole`.
    NotWorthIt { size: u64, whole: u64 },
}

impl std::fmt::Display for Made {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mib = |bytes: &u64| *bytes as f64 / f64::from(1 << 20);
        match self {
            Self::Written { size, whole } => write!(f, "{:.1} MiB in place of {:.1}", mib(size), mib(whole)),
            Self::NotWorthIt { size, whole } => {
                write!(f, "left out, at {:.1} MiB in place of {:.1}", mib(size), mib(whole))
            }
        }
    }
}

/// Writes `patch`, which turns `older` into `newer`, once it has proved to; none when it isn't worth
/// downloading in place of `newer`.
fn make(older: &Release<'_>, newer: &Release<'_>, patch: &Path) -> Result<Made, String> {
    let options = DiffOptions {
        from_sha256: Some(older.sha256.clone()),
        to_sha256: Some(newer.sha256.clone()),
        ..DiffOptions::default()
    };
    let size = create_patch(older.folder, newer.folder, patch, &options)?.patch_file_bytes;
    prove(older, newer, patch)?;
    if worth_it(size, newer.size) {
        Ok(Made::Written { size, whole: newer.size })
    } else {
        fs::remove_file(patch).map_err(|e| format!("{}: {e}", patch.display()))?;
        Ok(Made::NotWorthIt { size, whole: newer.size })
    }
}

/// Whether a patch of `size` bytes is worth downloading in place of a release of `whole`: it saves at
/// least a fifth, since a copy of Ore that isn't as it was released downloads both.
fn worth_it(size: u64, whole: u64) -> bool {
    size.saturating_mul(5) <= whole.saturating_mul(4)
}

/// Holds `patch` to turning `older` into `newer`: applied as the updater applies it, it gives every file
/// of `newer` and no other, each with the same contents and still a program where it was one.
fn prove(older: &Release<'_>, newer: &Release<'_>, patch: &Path) -> Result<(), String> {
    let made = patch.with_extension("proof");
    let proved = apply_patch(older.folder, patch, &made, Some(&older.sha256), Some(&newer.sha256), None)
        .and_then(|_| Ok(contents(&made)? == contents(newer.folder)?));
    fs::remove_dir_all(&made).ok();
    match proved {
        Ok(true) => Ok(()),
        Ok(false) => Err(format!("{} doesn't give the newer release", patch.display())),
        Err(why) => Err(format!("{} can't be applied: {why}", patch.display())),
    }
}

/// What one file of a release is.
#[derive(PartialEq, Eq)]
enum Content {
    File { bytes: Vec<u8>, program: bool },
    Link(PathBuf),
}

/// Every file under `folder`, by its path there.
fn contents(folder: &Path) -> Result<BTreeMap<PathBuf, Content>, String> {
    fn walk(root: &Path, folder: &Path, found: &mut BTreeMap<PathBuf, Content>) -> std::io::Result<()> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                walk(root, &path, found)?;
                continue;
            }
            let content = if kind.is_symlink() {
                Content::Link(fs::read_link(&path)?)
            } else {
                Content::File { bytes: fs::read(&path)?, program: is_program(&entry.metadata()?) }
            };
            found.insert(path.strip_prefix(root).unwrap_or(&path).to_owned(), content);
        }
        Ok(())
    }
    let mut found = BTreeMap::new();
    walk(folder, folder, &mut found).map_err(|e| format!("{}: {e}", folder.display()))?;
    Ok(found)
}

#[cfg(unix)]
fn is_program(file: &fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    file.permissions().mode() & 0o111 != 0
}

/// Windows doesn't mark programs.
#[cfg(not(unix))]
fn is_program(_: &fs::Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests;

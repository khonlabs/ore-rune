//! Setting a mail database aside: its files moved into a folder of their own under `Backups`,
//! beside it, so Ore can start afresh on a new file while the old one is kept as it was.

use std::ffi::{OsStr, OsString};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::Error;
use crate::holding::{self, Hold};

/// The folder beside the database that backups go in.
const BACKUPS: &str = "Backups";

/// The files SQLite keeps beside a database, named after it, that belong with it: its
/// write-ahead log, that log's index, and the journal of a write cut short.
const COMPANIONS: [&str; 3] = ["-wal", "-shm", "-journal"];

/// The most backups of one name, made within the same second, before giving up on a new one.
const MAX_SAME_NAME: u32 = 99;

/// A file moved into the backup: where it was, and where it is now.
type Moved = (PathBuf, PathBuf);

/// Moves the database at `path`, with its companions, into a new folder
/// `Backups/<name> <stamp>` beside it, and gives that folder; `None` when there was nothing to
/// move. All of it moves, or none: a move that fails puts back what had moved.
pub(crate) fn set_aside(path: &Path, stamp: &str) -> Result<Option<PathBuf>, Error> {
    let (Some(folder), Some(name), Some(stem)) = (path.parent(), path.file_name(), path.file_stem()) else {
        return Err(Error::Move(format!("{} isn’t the path of a file", path.display())));
    };
    let mut present = Vec::new();
    for name in files(name) {
        if is_present(&folder.join(&name))? {
            present.push(name);
        }
    }
    if present.is_empty() {
        return Ok(None);
    }

    let _hold = Hold::take(path, holding::CLOSING)?;
    let backup = new_folder(&folder.join(BACKUPS), &format!("{} {stamp}", stem.to_string_lossy()))?;
    let mut moved: Vec<Moved> = Vec::new();
    for name in present {
        let (from, to) = (folder.join(&name), backup.join(&name));
        if let Err(err) = fs::rename(&from, &to) {
            let why = format!("Moving {} failed: {err}", name.to_string_lossy());
            return Err(put_back(&moved, &backup, why));
        }
        moved.push((from, to));
    }
    Ok(Some(backup))
}

/// The names of the database's file and of its companions.
pub(crate) fn files(name: &OsStr) -> impl Iterator<Item = OsString> + '_ {
    std::iter::once(name.to_owned()).chain(COMPANIONS.iter().map(move |suffix| {
        let mut companion = name.to_owned();
        companion.push(suffix);
        companion
    }))
}

/// Whether there is a file, a folder or a link at `path`: a link is moved as it is.
fn is_present(path: &Path) -> Result<bool, Error> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(Error::Move(format!("Looking for {} failed: {err}. Nothing was moved", path.display()))),
    }
}

/// Makes a folder in `backups` named `name`, or `name 2`, `name 3`… when that is taken.
fn new_folder(backups: &Path, name: &str) -> Result<PathBuf, Error> {
    let failed = |path: &Path, err: std::io::Error| {
        Error::Move(format!("Making the folder {} failed: {err}. Nothing was moved", path.display()))
    };
    fs::create_dir_all(backups).map_err(|err| failed(backups, err))?;
    for n in 1..=MAX_SAME_NAME {
        let folder = if n == 1 { backups.join(name) } else { backups.join(format!("{name} {n}")) };
        match fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {}
            Err(err) => return Err(failed(&folder, err)),
        }
    }
    Err(Error::Move(format!(
        "{} already holds {MAX_SAME_NAME} backups named “{name}”. Nothing was moved",
        backups.display()
    )))
}

/// After `why` stopped the move, puts back what had moved, last first, and says what became of
/// it. The backup folder goes when that leaves it empty.
fn put_back(moved: &[Moved], backup: &Path, why: String) -> Error {
    let stuck: Vec<String> = moved
        .iter()
        .rev()
        .filter_map(|(from, to)| fs::rename(to, from).err().map(|err| format!("{} ({err})", to.display())))
        .collect();
    if !stuck.is_empty() {
        return Error::Move(format!("{why}. Ore couldn’t move back {}", stuck.join(", ")));
    }
    // Only an empty folder is removed; should that fail, an empty folder is all that's left.
    fs::remove_dir(backup).ok();
    Error::Move(format!("{why}. Nothing was moved"))
}

#[cfg(test)]
mod tests;

//! Keeping the mail for the person alone. A home folder is often open to everyone with an account on
//! the computer, and SQLite makes its files as open as the folder is, so Ore says who may read them
//! before SQLite writes there. Windows gives what is in a profile to its person alone already.

use std::io;
use std::path::Path;

/// Makes the folder the database at `path` goes in, if there is none, and sees to it that the person
/// alone reads the database, new or there already, and what SQLite keeps beside it.
pub(crate) fn make_room(path: &Path) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        make_folder(folder)?;
    }
    keep_files(path);
    Ok(())
}

#[cfg(unix)]
fn make_folder(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(folder)
}

#[cfg(not(unix))]
fn make_folder(folder: &Path) -> io::Result<()> {
    std::fs::create_dir_all(folder)
}

/// Makes the database's file, empty, if there is none: SQLite gives what it makes beside it the
/// permissions the file has. Those there already, from an Ore that left them open, are narrowed. A
/// disk that can't do either is no reason to keep the person from their mail, and what else is wrong
/// with the file SQLite says as it opens it.
#[cfg(unix)]
fn keep_files(path: &Path) {
    use std::fs::{OpenOptions, Permissions, set_permissions};
    use std::os::unix::fs::{OpenOptionsExt as _, PermissionsExt as _};
    const OWNER_ALONE: u32 = 0o600;
    // Only ever opened new: closing a file SQLite has open too would let go of its locks.
    let made = OpenOptions::new().write(true).create_new(true).mode(OWNER_ALONE).open(path);
    let (Err(_), Some(name)) = (made, path.file_name()) else { return };
    for file in crate::aside::files(name) {
        set_permissions(path.with_file_name(file), Permissions::from_mode(OWNER_ALONE)).ok();
    }
}

#[cfg(not(unix))]
fn keep_files(_: &Path) {}

#[cfg(test)]
#[cfg(unix)]
mod tests;

//! Writing files out of mail: whole or not at all, and marked as from elsewhere. These block on
//! the disk, and run on the disk thread or a save's own.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

use super::quarantine;

/// Writes the file at `to` through `fill`, whole or not at all: into a new file beside it, put
/// in its place once `fill` is done, and marked as from elsewhere. A file there already is
/// replaced; one open in another app keeps what it opened. Nothing is left behind when `fill`
/// fails, or finds nothing to write (false).
pub(crate) fn write_whole(to: &Path, fill: impl FnOnce(&mut File) -> io::Result<bool>) -> io::Result<bool> {
    let folder = to.parent().ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no folder to write into"))?;
    fs::create_dir_all(folder)?;
    let mut temp = temp_file().tempfile_in(folder)?;
    if !fill(temp.as_file_mut())? {
        return Ok(false);
    }
    temp.as_file().sync_all()?;
    temp.persist(to).map_err(|err| err.error)?;
    quarantine::mark(to);
    Ok(true)
}

/// Moves the file at `from` to `to`, replacing what is there, whole or not at all. Within a disk
/// that is a rename; onto another, a copy, after which `from` goes.
pub(crate) fn move_whole(from: &Path, to: &Path) -> io::Result<()> {
    match fs::rename(from, to) {
        Ok(()) => quarantine::mark(to),
        Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {
            let mut source = File::open(from)?;
            write_whole(to, |out| io::copy(&mut source, out).map(|_| true))?;
            // The file is saved: one left behind goes when Ore next starts.
            fs::remove_file(from).ok();
        }
        Err(err) => return Err(err),
    }
    Ok(())
}

/// Removes `folders` and what they hold: files an earlier run wrote. One the system won't let go
/// of (open in another app, on Windows) stays until a later start.
pub(crate) fn empty(folders: &[PathBuf]) {
    for folder in folders {
        // Nothing the person can do about it: the files are Ore's own, in a cache.
        fs::remove_dir_all(folder).ok();
    }
}

/// A new file beside the one it becomes, hidden while it is written, and with the permissions
/// any new file of the person's gets: the temporary file's own let only its owner read it.
fn temp_file() -> tempfile::Builder<'static, 'static> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".ore-").suffix(".part");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        // Narrowed by the person's umask, as every file they make is.
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    builder
}

//! Writing files out of mail: whole or not at all, and marked as from elsewhere. These block on
//! the disk, and run on the disk thread or a save's own.

use std::fs::{self, File};
use std::io::{self, BufRead as _, BufReader, Seek as _};
use std::path::{Path, PathBuf};

use ore_core::Platform;
use ore_core::filename::{MAX_LEN, numbered};

use super::folders::make_private;
use super::quarantine;

/// Where the disk writes a file out of the mail to, both in Ore's own folders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Out {
    /// A copy to open, named `name` in `folder`.
    Copy { folder: PathBuf, name: String },
    /// A file on its way to where the person saves it, written here first.
    Passing(PathBuf),
}

impl Out {
    /// Writes the file through `fill`, whole or not at all: where it was written, or `None` when
    /// `fill` found nothing to write (false), and nothing is left behind.
    pub(crate) fn write(&self, fill: impl FnOnce(&mut File) -> io::Result<bool>) -> io::Result<Option<PathBuf>> {
        match self {
            Self::Copy { folder, name } => write_copy(folder, name, fill),
            Self::Passing(to) => write_passing(to, fill),
        }
    }
}

/// Where a saved file goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    /// Where the person chose in the Save dialog, which asked about replacing what is there.
    /// `extension` is its kind's, when they left it off the name and the dialog, on Linux, didn't
    /// put it back.
    Chosen { path: PathBuf, extension: Option<String> },
    /// The folder the person chose for several files at once: under `name`, or the first name after
    /// it that is free, from the `nth` ([`numbered`]). Nothing there is replaced.
    Folder { folder: PathBuf, name: String, nth: usize },
}

/// Puts the file written at `from` at `destination`, whole or not at all, and marks it as from
/// elsewhere. `from` is gone after, whatever came of it: no one would find it where it is.
pub(crate) fn place(from: &Path, destination: &Destination) -> io::Result<()> {
    let placed = put_at(from, destination);
    fs::remove_file(from).ok();
    placed
}

/// Why writing a file failed, for the person: in words for what they can do something about, else
/// as the system says it.
pub(crate) fn why(err: &io::Error) -> String {
    let said = match err.kind() {
        io::ErrorKind::NotFound => "its folder isn’t there any more",
        // Windows says so of a file another app has open, too.
        io::ErrorKind::PermissionDenied if cfg!(windows) => {
            "another app has it open, or Ore isn’t allowed to write there"
        }
        io::ErrorKind::PermissionDenied => "Ore isn’t allowed to write there",
        io::ErrorKind::ReadOnlyFilesystem => "nothing can be written to that disk",
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => "there’s no room left on the disk",
        _ => return err.to_string(),
    };
    said.to_owned()
}

/// Writes a copy to open, named `name` in `folder`, through `fill`. A copy there already with the
/// same bytes is the one to open; any other stays as it is, for it is another version, or the
/// person's own by now, and the new one goes beside it. It can't be written to: an app that has it
/// open then asks where to save what the person changes, rather than keep it where Ore clears it
/// away.
fn write_copy(
    folder: &Path,
    name: &str,
    fill: impl FnOnce(&mut File) -> io::Result<bool>,
) -> io::Result<Option<PathBuf>> {
    make_private(folder)?;
    // Not flushed: a copy a power cut damages is written out anew.
    let mut written = hidden().tempfile_in(folder)?;
    if !fill(written.as_file_mut())? {
        return Ok(None);
    }
    let room = room_in(folder);
    let mut nth = 1;
    loop {
        let copy = folder.join(numbered(name, nth, room, Platform::current()));
        match written.persist_noclobber(&copy) {
            Ok(_) => {
                // Marked first: nothing more can be written to it after.
                quarantine::mark(&copy);
                protect(&copy);
                return Ok(Some(copy));
            }
            Err(taken) if taken.error.kind() == io::ErrorKind::AlreadyExists => written = taken.file,
            Err(err) => return Err(err.error),
        }
        // One the system won't let Ore read, as its app holds it, is passed over.
        if is_same(&copy, written.as_file_mut()).unwrap_or(false) {
            protect(&copy);
            return Ok(Some(copy));
        }
        nth += 1;
    }
}

/// How long a name `folder` has room for, for the apps of this system to open the file by its path:
/// Excel takes no more than 218 characters of one on Windows, though the system does up to 259.
#[cfg(windows)]
fn room_in(folder: &Path) -> usize {
    use std::os::windows::ffi::OsStrExt as _;
    const LONGEST_PATH: usize = 218;
    LONGEST_PATH.saturating_sub(folder.as_os_str().encode_wide().count() + 1).min(MAX_LEN)
}

/// How long a name `folder` has room for: any the file system takes.
#[cfg(not(windows))]
fn room_in(_: &Path) -> usize {
    MAX_LEN
}

/// Whether the file at `there` holds what was written to `written`.
fn is_same(there: &Path, written: &mut File) -> io::Result<bool> {
    let there = File::open(there)?;
    if there.metadata()?.len() != written.metadata()?.len() {
        return Ok(false);
    }
    written.rewind()?;
    let (mut there, mut written) = (BufReader::new(there), BufReader::new(written));
    loop {
        let (theirs, ours) = (there.fill_buf()?, written.fill_buf()?);
        let read = theirs.len().min(ours.len());
        if read == 0 {
            return Ok(theirs.len() == ours.len());
        }
        if theirs[..read] != ours[..read] {
            return Ok(false);
        }
        there.consume(read);
        written.consume(read);
    }
}

/// Has the file at `copy` not be written to. Where the disk knows no such thing it can be, and
/// opens as well.
fn protect(copy: &Path) {
    if let Ok(found) = fs::metadata(copy) {
        let mut permissions = found.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(copy, permissions).ok();
    }
}

/// Writes a file on its way elsewhere to `to` through `fill`. Its folder lets no one else in; the
/// file has the permissions of any new file of the person's, which it keeps where it only moves.
fn write_passing(to: &Path, fill: impl FnOnce(&mut File) -> io::Result<bool>) -> io::Result<Option<PathBuf>> {
    make_private(to.parent().unwrap_or(Path::new("")))?;
    let mut file = File::create(to)?;
    let filled = fill(&mut file);
    if !matches!(filled, Ok(true)) {
        drop(file);
        fs::remove_file(to).ok();
    }
    Ok(filled?.then(|| to.to_owned()))
}

fn put_at(from: &Path, destination: &Destination) -> io::Result<()> {
    match destination {
        // What the person typed isn't there, so no one asked about a file of its whole name.
        Destination::Chosen { path, extension: Some(extension) } if !path.try_exists()? => {
            let folder = path.parent().unwrap_or(Path::new(""));
            let typed = path.file_name().unwrap_or_default().to_string_lossy();
            put_free(from, folder, &format!("{typed}.{extension}"), 1)
        }
        Destination::Chosen { path, .. } => put(from, &followed(path)),
        Destination::Folder { folder, name, nth } => put_free(from, folder, name, *nth),
    }
}

/// The file a save to `path` writes: the one it leads to, when it is a link to one. The link stays.
fn followed(path: &Path) -> PathBuf {
    let is_link = fs::symlink_metadata(path).is_ok_and(|found| found.is_symlink());
    let leads = if is_link { fs::canonicalize(path).ok() } else { None };
    leads.unwrap_or_else(|| path.to_owned())
}

/// Puts the file at `from` in `folder` under the first free name from the `nth` of `name`. The name
/// is taken before the file is there, so nothing another program puts there meanwhile is replaced:
/// not every disk can move a file only where none is.
fn put_free(from: &Path, folder: &Path, name: &str, mut nth: usize) -> io::Result<()> {
    let taken = loop {
        let free = folder.join(numbered(name, nth, MAX_LEN, Platform::current()));
        match File::create_new(&free) {
            Ok(_) => break free,
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => nth += 1,
            Err(err) => return Err(err),
        }
    };
    put(from, &taken).inspect_err(|_| {
        fs::remove_file(&taken).ok();
    })
}

/// Puts the file at `from` at `to`, replacing what is there, whole or not at all.
fn put(from: &Path, to: &Path) -> io::Result<()> {
    let mut source = File::open(from)?;
    // macOS lets Ore write the very file the person chose in Documents or on the Desktop, and asks
    // them before anything else is written beside it: within a disk, the file moves into place.
    // Elsewhere it is written there: a file moved keeps the access its old folder gave it, on
    // Windows and where Linux has its folders give their own.
    if cfg!(target_os = "macos") {
        flush(&source)?;
        match fs::rename(from, to) {
            Ok(()) => {
                quarantine::mark(to);
                return Ok(());
            }
            Err(err) if err.kind() == io::ErrorKind::CrossesDevices => {}
            Err(err) => return Err(err),
        }
    }
    let folder = to.parent().unwrap_or(Path::new(""));
    // The system says what is wrong with the folder; the file made in it is none the person knows.
    fs::metadata(folder)?;
    let mut temp = new_file().tempfile_in(folder)?;
    io::copy(&mut source, temp.as_file_mut())?;
    flush(temp.as_file())?;
    temp.persist(to).map_err(|err| err.error)?;
    quarantine::mark(to);
    Ok(())
}

/// A file beside the one it becomes, hidden while it is written, for the person alone.
fn hidden() -> tempfile::Builder<'static, 'static> {
    let mut builder = tempfile::Builder::new();
    builder.prefix(".ore-").suffix(".part");
    builder
}

/// A [`hidden`] file with the permissions any new file of the person's gets.
#[cfg(unix)]
fn new_file() -> tempfile::Builder<'static, 'static> {
    use std::os::unix::fs::PermissionsExt as _;
    let mut builder = hidden();
    // Narrowed by the person's umask, as every file they make is.
    builder.permissions(fs::Permissions::from_mode(0o666));
    builder
}

/// A [`hidden`] file: Windows gives each the permissions its folder hands down.
#[cfg(not(unix))]
fn new_file() -> tempfile::Builder<'static, 'static> {
    hidden()
}

/// Has the disk keep what was written to `file`, a power cut or not. Some disks and network shares
/// keep files and refuse to say when they have: one that can't be asked has the file all the same.
fn flush(file: &File) -> io::Result<()> {
    match sync(file) {
        Err(err) if cannot_be_asked(&err) => Ok(()),
        synced => synced,
    }
}

/// Whether a disk answered `err` for not knowing what it is to be flushed, rather than for failing
/// to.
fn cannot_be_asked(err: &io::Error) -> bool {
    matches!(err.kind(), io::ErrorKind::Unsupported | io::ErrorKind::InvalidInput)
}

#[cfg(not(target_os = "macos"))]
fn sync(file: &File) -> io::Result<()> {
    file.sync_all()
}

/// Asks the drive itself to write its cache out (`F_FULLFSYNC`), which macOS knows for its own
/// disks alone; a share that refuses it is asked as every Unix disk is.
#[cfg(target_os = "macos")]
fn sync(file: &File) -> io::Result<()> {
    file.sync_all().or_else(|_| rustix::fs::fsync(file).map_err(io::Error::from))
}

#[cfg(test)]
mod tests;

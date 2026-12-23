//! Where Ore writes the files it opens and saves: folders of its own in its cache, which no other
//! user of the computer can look into, for they hold the person's mail.

use std::fs;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ore_core::{Platform, filename};
use rune::dirs::AppDirs;

use super::FileRef;
use super::transfers::TransferId;

/// How long the copy of an opened file is kept after it was last opened: far longer than anyone
/// leaves one open in its app, which would lose the file under it.
const KEPT: Duration = Duration::from_hours(7 * 24);

/// Where Ore writes the files it opens and saves, and where a save starts looking.
#[derive(Clone, Debug)]
pub(crate) struct Folders {
    /// Ore's own folder, which holds the two below.
    files: PathBuf,
    /// The copies opened files open from, each in a folder of its own.
    opened: PathBuf,
    /// Files being saved, until they are where the person chose.
    saving: PathBuf,
    /// Where the save dialog opens: the person's downloads, when the system has them.
    downloads: Option<PathBuf>,
}

impl Folders {
    /// The folders in Ore's cache, files the system may delete when it needs the room.
    pub(crate) fn of(dirs: &AppDirs) -> Self {
        let files = dirs.cache().join("Files");
        Self {
            opened: files.join("Opened"),
            saving: files.join("Saving"),
            files,
            downloads: dirs.downloads().map(Path::to_path_buf),
        }
    }

    /// The folder of `file`'s copies: its own, so a file has one however often it is opened.
    pub(super) fn copies_of(&self, file: &FileRef) -> PathBuf {
        // The part is the provider's to name: it is made a name the file system takes.
        let name = filename::on_disk(&format!("{}-{}", file.message.0, file.part), Platform::current());
        self.opened.join(name)
    }

    /// The folder of the copies of what is attached to messages being written as `name`: its own, so
    /// one opened again is the copy there.
    pub(super) fn copies_named(&self, name: &str) -> PathBuf {
        let mut named = DefaultHasher::new();
        name.hash(&mut named);
        // Not the name itself, which would leave a path too long for the file's own.
        self.opened.join(format!("attached-{:016x}", named.finish()))
    }

    /// The folder of the page `id` prints.
    pub(super) fn page_of(&self, id: TransferId) -> PathBuf {
        self.opened.join(format!("print-{id}"))
    }

    /// Where the file `id` saves is written first. Named for the transfer: two saves never write
    /// the same file.
    pub(super) fn on_its_way(&self, id: TransferId) -> PathBuf {
        self.saving.join(id.to_string())
    }

    /// Where the save dialog opens.
    pub(super) fn downloads(&self) -> Option<&Path> {
        self.downloads.as_deref()
    }

    /// Clears out what earlier runs left: the files of saves they were cut off in, and the copies
    /// last opened over [`KEPT`] before `now`. The others stay, for the apps that may still have
    /// them open. One the system won't let go of (open in another app, on Windows) goes at a later
    /// start, and keeps none of the rest.
    pub(crate) fn tidy(&self, now: SystemTime) {
        // Nothing the person can do about any of it: the files are Ore's own, in a cache.
        fs::remove_dir_all(&self.saving).ok();
        let Ok(copies) = fs::read_dir(&self.opened) else { return };
        // Made by an Ore that let everyone look into it.
        keep_private(&self.files).ok();
        for folder in copies.flatten() {
            // A folder changes each time its file is opened, the copy written out anew or not.
            let opened = folder.metadata().and_then(|found| found.modified());
            let is_old = opened.is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEPT));
            if is_old {
                fs::remove_dir_all(folder.path()).ok();
            }
        }
    }

    #[cfg(test)]
    pub(super) fn opened(&self) -> &Path {
        &self.opened
    }

    #[cfg(test)]
    pub(super) fn saving(&self) -> &Path {
        &self.saving
    }
}

/// Makes `folder`, and those it is in, for the person alone to look into. Windows gives them to
/// the person alone already, as it does all in their profile.
pub(super) fn make_private(folder: &Path) -> io::Result<()> {
    let mut made = fs::DirBuilder::new();
    made.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        made.mode(0o700);
    }
    made.create(folder)
}

/// Has `folder`, there already, be for the person alone to look into.
#[cfg(unix)]
fn keep_private(folder: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700))
}

#[cfg(not(unix))]
fn keep_private(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests;

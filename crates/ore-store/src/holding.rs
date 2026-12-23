//! One Ore to a mail file. Two at once would each number new mail from the last id they had read,
//! and write their own over the other's. So whoever opens the database holds a lock on a file
//! beside it for as long as they have it open, which the system lets go of with the process, however
//! it ends. The file itself stays, empty: taken away, two could each hold a lock on one of its name.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::Duration;

use crate::Error;

/// How long an Ore opening the file waits for one that is closing it, and how often it looks.
pub(crate) const CLOSING: Duration = Duration::from_secs(3);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The hold on a database: no other Ore opens it until this is dropped.
#[derive(Debug)]
pub(crate) struct Hold {
    _locked: File,
}

impl Hold {
    /// Holds the database at `path`, waiting up to `patience` for another Ore that has it open to
    /// close it: [`Error::InUse`] when it doesn't.
    pub(crate) fn take(path: &Path, patience: Duration) -> Result<Self, Error> {
        let file = File::options().create(true).truncate(false).write(true).open(beside(path)).map_err(Error::Hold)?;
        let mut left = patience;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { _locked: file }),
                Err(TryLockError::WouldBlock) if left.is_zero() => return Err(Error::InUse),
                Err(TryLockError::WouldBlock) => thread::sleep(LOOK_AGAIN.min(left)),
                Err(TryLockError::Error(err)) => return Err(Error::Hold(err)),
            }
            left = left.saturating_sub(LOOK_AGAIN);
        }
    }
}

/// The file whose lock is the hold on the database at `path`.
fn beside(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests;

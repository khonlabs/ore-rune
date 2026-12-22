//! How far a Gmail account has been read over IMAP: one IMAP cursor for each folder its messages
//! are read from ([`Folder`]), with the folder's name then. Gmail names its own folders in the
//! account's language, so one read under another name since is read anew.

use ore_core::{RemoteMailboxId, SyncCursor};

use super::super::names::Cursor;
use super::places::Folder;

/// What every cursor starts with, so one written by an older session reads as none.
const VERSION: &str = "gmail-imap1";

/// How far one folder has been read, under the name it had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FolderRead {
    pub folder: Folder,
    pub mailbox: RemoteMailboxId,
    pub cursor: Cursor,
}

/// How far each folder read so far has been read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct AccountCursor {
    pub folders: Vec<FolderRead>,
}

impl AccountCursor {
    /// The cursor `cursor` writes, when this session wrote it.
    pub fn of(cursor: &SyncCursor) -> Option<Self> {
        let mut lines = cursor.as_str().split('\n');
        if lines.next()? != VERSION {
            return None;
        }
        let folders = lines.map(FolderRead::of).collect::<Option<Vec<_>>>()?;
        Some(Self { folders })
    }

    /// The version, then each folder a line: `<folder> <cursor> <mailbox>`.
    pub fn write(&self) -> SyncCursor {
        let lines =
            self.folders.iter().map(|read| format!("{} {} {}", read.folder.tag(), read.cursor.fields(), read.mailbox));
        SyncCursor::new(std::iter::once(VERSION.to_owned()).chain(lines).collect::<Vec<_>>().join("\n"))
    }

    /// How far `folder` was read, when it was read as `mailbox`.
    pub fn get(&self, folder: Folder, mailbox: &RemoteMailboxId) -> Option<&Cursor> {
        self.folders.iter().find(|read| read.folder == folder && read.mailbox == *mailbox).map(|read| &read.cursor)
    }

    /// Whether every folder read so far is read back to its oldest message.
    pub fn reached_end(&self) -> bool {
        self.folders.iter().all(|read| read.cursor.reached_end())
    }
}

impl FolderRead {
    fn of(line: &str) -> Option<Self> {
        let mut fields = line.splitn(7, ' ');
        let folder = Folder::tagged(fields.next()?)?;
        let cursor = Cursor::read(&mut fields)?;
        let mailbox = fields.next().filter(|mailbox| !mailbox.is_empty())?;
        Some(Self { folder, mailbox: RemoteMailboxId::new(mailbox), cursor })
    }
}

#[cfg(test)]
mod tests;

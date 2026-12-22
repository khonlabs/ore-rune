//! How far a Gmail account has been read over IMAP: one IMAP cursor for each folder its messages
//! are read from ([`Folder`]), with the folder's name then. Gmail names its own folders in the
//! account's language, so one read under another name since is read anew.
//!
//! Beside them, the labels Gmail showed as the messages were read. A message is filed by its labels'
//! names, and Gmail says of none that it changed when a label is renamed, or shown over IMAP again.
//! One not among them may be on any message read before, so then all the account holds is read
//! again, once ([`AccountCursor::see_labels`]).

use std::collections::BTreeSet;

use ore_core::{RemoteMailboxId, SyncCursor};

use super::super::names::Cursor;
use super::places::Folder;

/// What every cursor starts with, so one written by an older session reads as none.
const VERSION: &str = "gmail-imap2";
/// What one starts with that was written before labels were kept: it reads as having seen none.
const WITHOUT_LABELS: &str = "gmail-imap1";
/// What the line of a label starts with.
const LABEL: &str = "label ";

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
    /// The labels Gmail showed as the folders were read, by the folder each is.
    pub labels: BTreeSet<RemoteMailboxId>,
    pub folders: Vec<FolderRead>,
}

impl AccountCursor {
    /// The cursor `cursor` writes, when this session wrote it.
    pub fn of(cursor: &SyncCursor) -> Option<Self> {
        let mut lines = cursor.as_str().split('\n');
        if ![VERSION, WITHOUT_LABELS].contains(&lines.next()?) {
            return None;
        }
        let mut read = Self::default();
        for line in lines {
            match line.strip_prefix(LABEL) {
                Some(label) => {
                    read.labels.insert(RemoteMailboxId::new(label));
                }
                None => read.folders.push(FolderRead::of(line)?),
            }
        }
        Some(read)
    }

    /// The version, then a line for each label and each folder read: `label <mailbox>`,
    /// `<folder> <cursor> <mailbox>`. A mailbox's name holds no line break as IMAP writes it.
    pub fn write(&self) -> SyncCursor {
        let labels = self.labels.iter().map(|label| format!("{LABEL}{label}"));
        let folders =
            self.folders.iter().map(|read| format!("{} {} {}", read.folder.tag(), read.cursor.fields(), read.mailbox));
        let lines: Vec<String> = std::iter::once(VERSION.to_owned()).chain(labels).chain(folders).collect();
        SyncCursor::new(lines.join("\n"))
    }

    /// Takes `shown`, the labels Gmail shows now, for those the account is read under from here on:
    /// one not seen before has every message held read again once each folder is next read through.
    pub fn see_labels(&mut self, shown: BTreeSet<RemoteMailboxId>) {
        if !shown.is_subset(&self.labels) {
            self.folders.iter_mut().for_each(|read| read.cursor.modseq.forget());
        }
        self.labels = shown;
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

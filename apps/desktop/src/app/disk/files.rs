//! Files written out of the mail, for the person to open, save and print: from a save still to be
//! written, else from the file. What isn't on this computer is answered as such, for the message
//! that holds it to be downloaded.

use std::io::{self, Write as _};
use std::sync::Arc;

use ore_core::{Body, MessageId};
use ore_mime::content_id;
use ore_mime::printout::{self, Printout};

use super::{Disk, Job, Keeper};
use crate::app::files::{FileRef, Folders, Out, TransferId, Written};
use crate::app::random_number;

impl Disk {
    /// Writes `file` out to `out`, from what was saved before it; what came of it is
    /// [`Done::Written`](super::Done::Written) for `id`. `content_id` names it where the message
    /// shows it in its page. False when the disk can't take it: it is closed, or its thread
    /// stopped.
    pub(crate) fn write_file(&mut self, id: TransferId, file: FileRef, content_id: Option<String>, out: Out) -> bool {
        self.send(Job::WriteFile { id, file, content_id, out })
    }

    /// Writes the page that prints `printout`, of `messages`, out to `out`, as [`Disk::write_file`]
    /// does. It waits for the body of each message the printout doesn't say is missing.
    pub(crate) fn print(
        &mut self,
        id: TransferId,
        printout: Box<Printout>,
        messages: Vec<MessageId>,
        out: Out,
    ) -> bool {
        self.send(Job::Print { id, printout, messages, out })
    }

    /// Clears out what earlier runs wrote into `folders`, before the disk writes any more.
    pub(crate) fn tidy(&mut self, folders: Folders) {
        self.send(Job::Tidy(folders));
    }
}

impl Keeper {
    pub(super) fn write_file(&self, file: &FileRef, content_id: Option<&str>, out: &Out) -> io::Result<Written> {
        let FileRef { message, part } = file;
        let mut path = if let Some(data) = self.unsaved.file(*message, part) {
            out.write(|to| to.write_all(data).map(|()| true))?
        } else if let Some(database) = &self.database {
            out.write(|to| database.write_file(*message, part, to).map_err(as_said))?
        } else {
            None
        };
        // A picture the page shows is kept with the page alone.
        if path.is_none()
            && let Some(content_id) = content_id
            && let Some(picture) = self.shown(*message, content_id)?
        {
            path = out.write(|to| to.write_all(&picture).map(|()| true))?;
        }
        Ok(path.map_or_else(|| Written::Without(vec![*message]), Written::At))
    }

    /// The picture `message`'s page shows by `content_id`; `None` when it shows none, or isn't
    /// here.
    fn shown(&self, message: MessageId, content_id: &str) -> io::Result<Option<Arc<[u8]>>> {
        let content_id = content_id::normalized(content_id);
        let images = self.body(message).map_err(io::Error::other)?.map(|body| body.images).unwrap_or_default();
        Ok(images.into_iter().find(|image| image.content_id == content_id).map(|image| image.data))
    }

    pub(super) fn print(&self, printout: &Printout, messages: &[MessageId], out: &Out) -> io::Result<Written> {
        let bodies = messages.iter().map(|&message| self.body(message)).collect::<Result<Vec<Option<Body>>, _>>();
        let bodies = bodies.map_err(io::Error::other)?;
        let printed = messages.iter().zip(&bodies).zip(&printout.messages);
        let without: Vec<MessageId> = printed
            .filter(|((_, body), printed)| body.is_none() && printed.missing.is_none())
            .map(|((&message, _), _)| message)
            .collect();
        if !without.is_empty() {
            return Ok(Written::Without(without));
        }
        let nonce = format!("{:032x}", random_number());
        let page = printout::page(printout, &bodies, &nonce);
        let path = out.write(|to| to.write_all(page.as_bytes()).map(|()| true))?;
        Ok(path.map_or_else(|| Written::Without(messages.to_vec()), Written::At))
    }
}

/// `err` as the system said it, where it is about the file written rather than about the mail: a disk
/// that is full is told of in words for it.
fn as_said(err: ore_store::Error) -> io::Error {
    match err {
        ore_store::Error::Output(err) => err,
        err => io::Error::other(err),
    }
}

#[cfg(test)]
mod tests;

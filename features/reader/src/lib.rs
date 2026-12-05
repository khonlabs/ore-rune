//! The reader: the selected message's conversation, oldest first, and what can be done with the
//! selected message: file it (Archive, Junk, Trash, Move to…, back to the Inbox), mark it, or
//! delete it for good once it is thrown away. Each is a [`MailIntent`] handed to
//! [`ReaderHost::apply`]; the reader never changes mail itself. The toolbar's buttons and the
//! window's single keys run the same [`Command`]s.
//!
//! A body shows as its [`Document`], which the app reads from it off the UI thread. Pictures on
//! the web wait for the person to load them, a message at a time, and a link that could mislead
//! about where it goes is shown to them before it opens.

#![forbid(unsafe_code)]

mod body;
mod card;
mod files;
mod links;
mod triage;

use std::collections::HashSet;

use ore_core::document::{Href, SourceId};
use ore_core::{Document, MailIntent, MailStore, Message, MessageId, Scope};
use ore_ui::{Scheme, space, widgets};
use rune::{El, Image, PointerPress, ScrollSpec, Tx, col, el, text};

use files::{FileCheck, FileMenu};

pub use files::ask_before_opening;
pub use links::LinkCheck;
pub use triage::{Command, ask, command_for, run};

/// What the reader needs from the app that embeds it.
pub trait ReaderHost: 'static {
    fn store(&self) -> &MailStore;
    /// What the list beside the reader shows: a message moved out of the mailbox open there
    /// leaves it, labels and all.
    fn scope(&self) -> Scope;
    fn selected_message(&self) -> Option<MessageId>;
    fn apply(&mut self, intent: MailIntent, tx: &mut Tx);
    fn reader(&self) -> &Reader;
    fn reader_mut(&mut self) -> &mut Reader;
    /// How far `message`'s body has come, for the reader to show.
    fn reading(&self, message: MessageId) -> Reading<'_>;
    /// How far picture `source` of `message`'s document has come.
    fn picture(&self, message: MessageId, source: SourceId) -> Picture<'_>;
    /// Opens `href`, a link the person chose to follow.
    fn open_link(&mut self, href: &Href, tx: &mut Tx);
    /// Opens `message`'s file `part` in the app the system opens its kind with: the person chose
    /// to, and was asked first where it could harm them.
    fn open_file(&mut self, message: MessageId, part: &str, tx: &mut Tx);
    /// Asks the person where to save `message`'s file `part`, and saves it there.
    fn save_file(&mut self, message: MessageId, part: &str, tx: &mut Tx);
    /// Whether `message`'s file `part` is being saved.
    fn is_saving(&self, message: MessageId, part: &str) -> bool;
}

/// How far a message's body has come.
#[derive(Clone, Copy, Debug)]
pub enum Reading<'a> {
    /// On its way from the disk, or being read: nothing shows for the moment that takes, so the
    /// page doesn't jump from the preview to the body.
    Pending,
    /// Read: its page shows.
    Read(&'a Document),
    /// Not to be had (not fetched yet, or not readable): its preview stands in.
    Unavailable,
}

impl<'a> Reading<'a> {
    /// The page, once read.
    pub fn document(self) -> Option<&'a Document> {
        match self {
            Self::Read(document) => Some(document),
            Self::Pending | Self::Unavailable => None,
        }
    }
}

/// How far one of a message's pictures has come.
#[derive(Clone, Copy, Debug)]
pub enum Picture<'a> {
    /// Its bytes are on their way, or wait for the person to load pictures from the web.
    Pending,
    /// Its bytes are here: decoded, or decoding.
    Loaded(&'a Image),
    /// It can't be shown: the message lacks it, or it couldn't be fetched.
    Unavailable,
}

/// The reader's own state.
#[derive(Clone, Debug, Default)]
pub struct Reader {
    /// The messages of a conversation the person opened up or closed.
    toggled: HashSet<MessageId>,
    /// The messages whose pictures on the web the person chose to load.
    remote_images: HashSet<MessageId>,
    /// What the reader is asking of the person, over the window.
    asking: Option<Asking>,
}

/// What the reader asks of the person, one thing at a time.
#[derive(Clone, Debug, PartialEq)]
enum Asking {
    /// Whether to open a link that could mislead them.
    OpenLink(LinkCheck),
    /// Whether to open a file that could harm them.
    OpenFile(FileCheck),
    /// What to do with a file: its context menu is open.
    FileMenu(FileMenu),
    /// Where to move this message: the Move to… menu is open.
    MoveTo(MessageId),
    /// Whether to delete this message for good.
    DeleteForever(MessageId),
}

impl Reader {
    /// Whether `message`'s pictures on the web load: only once the person asks, since loading
    /// them tells the sender when and where the message is read.
    pub fn loads_remote_images(&self, message: MessageId) -> bool {
        self.remote_images.contains(&message)
    }

    /// The link waiting for the person's word, if one is.
    pub fn link_check(&self) -> Option<&LinkCheck> {
        match &self.asking {
            Some(Asking::OpenLink(check)) => Some(check),
            _ => None,
        }
    }

    /// Where `message`'s file `part` has its context menu open, if it has.
    fn file_menu(&self, message: MessageId, part: &str) -> Option<PointerPress> {
        match &self.asking {
            Some(Asking::FileMenu(menu)) => menu.at_if_of(message, part),
            _ => None,
        }
    }

    /// Whether the reader is asking the person something over the window: whether to open a
    /// link or a file, what to do with a file, where to move a message, whether to delete one.
    pub fn is_asking(&self) -> bool {
        self.asking.is_some()
    }

    /// Stops asking whatever it asks: the message it asked about is no longer the one open.
    pub fn stop_asking(&mut self) {
        self.asking = None;
    }

    fn load_remote_images(&mut self, message: MessageId) {
        self.remote_images.insert(message);
    }

    /// Whether `message` shows in full. The selected message always does; others open when unread
    /// and closed when read, until the person turns them the other way.
    fn shows_in_full(&self, message: &Message, selected: MessageId) -> bool {
        message.id == selected || (!message.is_read() != self.toggled.contains(&message.id))
    }

    fn toggle(&mut self, message: MessageId) {
        if !self.toggled.remove(&message) {
            self.toggled.insert(message);
        }
    }
}

/// The messages the reader shows in full, whose bodies the app reads into documents: the open
/// conversation's messages that are opened up, oldest first.
pub fn shown<H: ReaderHost>(host: &H) -> Vec<MessageId> {
    let Some(selected) = host.selected_message() else { return Vec::new() };
    let store = host.store();
    store
        .conversation(selected)
        .iter()
        .filter(|&&id| store.message(id).is_some_and(|message| host.reader().shows_in_full(message, selected)))
        .copied()
        .collect()
}

pub fn view<H: ReaderHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let Some(selected) = selected(host) else {
        return widgets::empty_state(k, "No message selected", "Choose a message from the list to read it here.");
    };
    let store = host.store();
    let conversation = store.conversation(selected.id);
    let c = &k.c;

    let mut header = col().key("reader-header").w_full().gap(space::XS).child(
        text(selected.display_subject().to_owned())
            .key("reader-subject")
            .font(k.ty.body_medium)
            .color(c.text_base)
            .wrap(),
    );
    if conversation.len() > 1 {
        header = header.child(
            text(format!("{} messages", conversation.len())).key("reader-count").font(k.ty.small).color(c.text_muted),
        );
    }

    let mut messages = col().key("reader-conversation").w_full();
    for (i, message) in conversation.iter().filter_map(|id| store.message(*id)).enumerate() {
        if i > 0 {
            messages = messages.child(el().w_full().h(1.0).fill(c.border_muted));
        }
        let card = if host.reader().shows_in_full(message, selected.id) {
            card::full(host, message, message.id != selected.id, scheme)
        } else {
            card::summary::<H>(message, scheme)
        };
        messages = messages.child(card);
    }

    col()
        .key("reader")
        .w_full()
        .h_full()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(col().w_full().padding(space::LG).gap(space::MD).child(header).child(messages))
}

/// What the reader lays over the window: the question whether to open a link or a file that
/// could harm the person, a file's context menu, the Move to… menu, the question whether to
/// delete a message for good. The app mounts them above everything else.
pub fn overlays<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    links::dialog(host, scheme, layer);
    files::overlays(host, scheme, layer);
    triage::overlays(host, scheme, layer);
}

/// The toolbar's buttons for the selected message; nothing when no message is selected.
pub fn actions<H: ReaderHost>(host: &H, scheme: &Scheme) -> El {
    triage::actions(host, scheme)
}

pub(crate) fn selected<H: ReaderHost>(host: &H) -> Option<&Message> {
    host.selected_message().and_then(|id| host.store().message(id))
}

#[cfg(test)]
mod tests;

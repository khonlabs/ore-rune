//! The reader: the selected message's conversation, oldest first, and the actions on the
//! selected message (archive or trash, read state, flag). Actions are [`MailIntent`]s handed to
//! [`ReaderHost::apply`]; the reader never changes mail itself.
//!
//! A body shows as its [`Document`], which the app reads from it off the UI thread. Pictures on
//! the web wait for the person to load them, a message at a time, and a link that could mislead
//! about where it goes is shown to them before it opens.

#![forbid(unsafe_code)]

mod body;
mod card;
mod links;

use std::collections::HashSet;

use ore_core::document::{Href, SourceId};
use ore_core::{Action, Document, MailIntent, MailStore, Message, MessageId};
use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, Icon, Image, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit};

pub use links::LinkCheck;

/// What the reader needs from the app that embeds it.
pub trait ReaderHost: 'static {
    fn store(&self) -> &MailStore;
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
    /// A link held until the person says whether to open it.
    link_check: Option<LinkCheck>,
}

impl Reader {
    /// Whether `message`'s pictures on the web load: only once the person asks, since loading
    /// them tells the sender when and where the message is read.
    pub fn loads_remote_images(&self, message: MessageId) -> bool {
        self.remote_images.contains(&message)
    }

    /// The link waiting for the person's word, if one is.
    pub fn link_check(&self) -> Option<&LinkCheck> {
        self.link_check.as_ref()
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

/// What the reader lays over the window: the question whether to open a link that could mislead.
/// The app mounts them above everything else.
pub fn overlays<H: ReaderHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    links::dialog(host, scheme, layer);
}

/// The toolbar's buttons for the selected message; nothing when no message is selected. Mail
/// thrown away offers to come back instead of being archived or thrown away again.
pub fn actions<H: ReaderHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let Some(m) = selected(host) else { return row() };
    let id = m.id;
    let mut actions = row().key("reader-actions").gap(space::XS).center_y();
    if host.store().is_discarded(m) {
        actions = actions.child(action::<H>(k, "inbox", &icons::INBOX, "Move to Inbox", Action::MoveToInbox, id));
    } else {
        actions = actions
            .child(action::<H>(k, "archive", &icons::ARCHIVE, "Archive", Action::Archive, id))
            .child(action::<H>(k, "trash", &icons::TRASH, "Move to Trash", Action::Trash, id));
    }
    let (read, flagged) = (m.is_read(), m.is_flagged());
    actions
        .child(action::<H>(
            k,
            "read",
            &icons::UNREAD,
            if read { "Mark as unread" } else { "Mark as read" },
            Action::MarkRead(!read),
            id,
        ))
        .child(action::<H>(
            k,
            "flag",
            if flagged { &icons::FLAG_FILLED } else { &icons::FLAG },
            if flagged { "Unflag" } else { "Flag" },
            Action::Flag(!flagged),
            id,
        ))
}

fn action<H: ReaderHost>(k: &Kit, key: &str, glyph: &'static Icon, label: &str, action: Action, id: MessageId) -> El {
    let intent = MailIntent::one(action, id);
    IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .label(label)
        .on_press_tx(move |host: &mut H, tx: &mut Tx| host.apply(intent.clone(), tx))
        .build(k)
        .key(format!("reader-{key}"))
}

fn selected<H: ReaderHost>(host: &H) -> Option<&Message> {
    host.selected_message().and_then(|id| host.store().message(id))
}

#[cfg(test)]
mod tests;

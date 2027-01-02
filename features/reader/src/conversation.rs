//! The open message's conversation, oldest first: its subject, then each message in full or as
//! a line to open it up by. The open message always shows in full, and so do the others that are
//! new to the person: unread as they opened the conversation, or come into it since. Neither
//! reading them, here or on another device, nor marking them unread folds or opens any up under
//! the person ([`OpenConversation`](ore_core::OpenConversation)). They open up or close one by its
//! header, or all of them at once: Expand All and Collapse All, or `;` and `:` (⌥⌘→ and ⌥⌘← on a
//! Mac besides).
//!
//! Each message opens at the top of its conversation, wherever the last one was scrolled to: the
//! page is keyed by the open message, so another is a page of its own.
//!
//! Over either view, the header names the conversation and who it is between, and nothing else:
//! what is done with it is the toolbar's ([`crate::toolbar`]), which switches between the thread
//! and the chat ([`crate::chat`]), copies the conversation as Markdown or prints it all, as
//! Gmail's Print All does ([`crate::transcript`]), and translates what of it isn't in the
//! person's language ([`crate::translation`]).

use ore_core::chat::ConversationView;
use ore_core::{Message, MessageId, same_email};
use ore_ui::keys::{Binding, Keymap, Keys, Reads, Shortcut, on_mac};
use ore_ui::{Scheme, display, face, icons, space, widgets};
use rune::{Chord, ChordKey, ChordMod, El, ScrollSpec, col, el, icon, row, text};

use crate::{Act, Fold, ReaderHost, WrittenIn, card, chat, summary, web_page};

/// The keys that open up every message of the conversation, and close them: Gmail's single keys,
/// and on a Mac Apple Mail's ⌥⌘→ and ⌥⌘← ([`on_mac`]).
pub(crate) const EXPAND_ALL: Binding<Act> = Binding::new(
    "conversation.expand-all",
    Act::ExpandAll,
    Keys::single(';').or(on_mac(&[command_option(ChordKey::Right)])),
);
pub(crate) const COLLAPSE_ALL: Binding<Act> = Binding::new(
    "conversation.collapse-all",
    Act::CollapseAll,
    Keys::single(':').or(on_mac(&[command_option(ChordKey::Left)])),
);

/// Summing the conversation up and translating it: no keys until the person gives them some.
pub(crate) const SUMMARIZE: Binding<Act> = Binding::new("conversation.summarize", Act::Summarize, Keys::NONE);
pub(crate) const TRANSLATE: Binding<Act> = Binding::new("conversation.translate", Act::Translate, Keys::NONE);

/// The keys that print the whole conversation: ⌘P, as every app's Print.
pub(crate) const PRINT: Binding<Act> = Binding::new(
    "conversation.print",
    Act::Print,
    Keys::chords(&[Chord::new(ChordKey::Char('p')).with(ChordMod::Primary)]),
);

/// What the keys do with the conversation whole, in the order Settings lists them.
pub(crate) const KEYS: [Binding<Act>; 5] = [EXPAND_ALL, COLLAPSE_ALL, SUMMARIZE, TRANSLATE, PRINT];

/// ⌥⌘ and `key` on a Mac, Ctrl+Alt and `key` elsewhere.
const fn command_option(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Primary).with(ChordMod::Alt)
}

/// Opening up every message of the conversation (`opened`), or closing them, as a button, a menu
/// and a list of shortcuts name it, and its keys.
pub(crate) const fn fold_all(opened: bool) -> (&'static str, Binding<Act>) {
    if opened { ("Expand All", EXPAND_ALL) } else { ("Collapse All", COLLAPSE_ALL) }
}

/// What the keys do with the conversation whole, and the keys, as Settings lists them.
pub(crate) fn shortcuts(keymap: &Keymap) -> Vec<Shortcut> {
    let does = ["Expand All", "Collapse All", "Summarize Conversation", "Translate Conversation", "Print All"];
    KEYS.iter().zip(does).map(|(binding, does)| keymap.shortcut(binding, does, Reads::Mail)).collect()
}

/// The messages the reader shows of the conversation of `open`, oldest first
/// ([`MailStore::conversation`]): a draft being written shows where it is written, not here
/// besides. One open in the reader itself shows here all the same, unless it is written under
/// this very conversation.
///
/// [`MailStore::conversation`]: ore_core::MailStore::conversation
pub(crate) fn messages<H: ReaderHost>(host: &H, open: MessageId) -> Vec<MessageId> {
    let mut messages = host.store().conversation(open);
    messages.retain(|&message| match host.written_in(message) {
        None => true,
        Some(WrittenIn::Reader) => false,
        Some(WrittenIn::Elsewhere) => message == open,
    });
    messages
}

/// The conversation of `open`, the message open in the reader, as a thread or as a chat, the
/// answer being written to it under the last of its messages ([`ReaderHost::answer_here`]).
pub(crate) fn view<H: ReaderHost>(host: &H, open: &Message, answering: Option<El>, scheme: &Scheme) -> El {
    if host.conversation_view() == ConversationView::Chat {
        return chat::view(host, open, answering, scheme);
    }
    let store = host.store();
    let messages: Vec<(&Message, Fold)> = messages(host, open.id)
        .into_iter()
        .filter_map(|id| store.message(id))
        .map(|message| (message, host.reader().fold(message.id, open.id)))
        .collect();

    let mut list = col().key("reader-conversation").w_full().gap(space::SM);
    for &(message, fold) in &messages {
        list = list.child(card::view(host, message, fold, scheme));
    }
    let header = header(host, open, messages.len(), scheme);
    let cards = col()
        .w_full()
        .px(space::SM)
        .gap(space::SM)
        .children(summary::card(host, scheme))
        .child(list)
        .children(answering);
    let page = page(page_key(open.id), header, cards);
    if web_page::shown(host).is_empty() { page } else { web_page::follow_scroll::<H>(page) }
}

/// A conversation's page, keyed `key` and scrolling as one: its `header`, then `said`, what its
/// messages say and the answer being written under them, which keeps its own distance from the
/// pane's sides.
///
/// The page ends a bar's height past the last of it, and what it brings into view stops that far
/// from its foot: what floats over the foot (the bar that answers the conversation, notices, the
/// composers in the window's corner) never covers the end of it, nor the answer being written.
pub(crate) fn page(key: String, header: El, said: El) -> El {
    let room = crate::answer::BAR_ROOM;
    let page = col().w_full().pt(space::LG).pb(room).gap(space::MD).child(header).child(said);
    col().key(key).w_full().h_full().min_h(0.0).scroll(ScrollSpec::default()).scroll_margin(room).child(page)
}

/// How far the header stands in from the pane's sides: as far as what a message's card holds,
/// so the subject starts above the faces of those who wrote under it. A chat's bubbles keep the
/// same distance.
pub(crate) const HEADER_INSET: f32 = space::LG;

/// What scrolls the conversation the reader shows, a thread's page or a chat's. None while it shows
/// none, or how many messages are chosen.
pub(crate) fn scroll_key<H: ReaderHost>(host: &H) -> Option<String> {
    let open = host.selection().open().filter(|&open| host.store().message(open).is_some())?;
    Some(match host.conversation_view() {
        ConversationView::Chat => chat::page_key(open),
        ConversationView::Thread => page_key(open),
    })
}

/// The key of the page showing the conversation of `open` as a thread.
fn page_key(open: MessageId) -> String {
    format!("reader-{}", open.0)
}

/// The conversation's subject, flagged and marked important while any of it is, as its row in the
/// list shows it, and marked when it is muted; under it, while it holds more than one message, the
/// faces of who wrote and how many messages there are, `count`.
pub(crate) fn header<H: ReaderHost>(host: &H, open: &Message, count: usize, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let subject = text(open.display_subject().to_owned())
        .key("reader-subject")
        .font(display::title(k))
        .color(k.c.text_base)
        .wrap()
        .grow(1.0)
        .min_w(0.0)
        .role("heading");
    let mut subject = row().w_full().gap(space::SM).child(widgets::selectable(k, subject));
    let store = host.store();
    let whole = host.rows().marked_together(store, [open.id]);
    let any = |is: &dyn Fn(&Message) -> bool| whole.iter().any(|id| store.message(*id).is_some_and(is));
    if any(&Message::is_flagged) {
        // Level with the subject's first line.
        let flag = icon(&icons::FLAG_FILLED, 16.0).key("reader-flagged").color(scheme.signal).label("Flagged");
        subject = subject.child(el().h(display::title(k).line_height).center().child(flag));
    }
    if any(&|message| store.importance(message) == Some(true)) {
        let important =
            icon(&icons::IMPORTANT_FILLED, 16.0).key("reader-important").color(k.c.icon_muted).label("Important");
        subject = subject.child(el().h(display::title(k).line_height).center().child(important));
    }
    if store.is_muted(open.id) {
        let muted = icon(&icons::MUTE, 16.0).key("reader-muted").color(k.c.icon_muted).label("Muted");
        subject = subject.child(el().h(display::title(k).line_height).center().child(muted));
    }
    let people = (count > 1).then(|| {
        let count = text(format!("{count} messages")).key("reader-count").font(k.ty.small).color(k.c.text_muted);
        row().w_full().gap(space::SM).center_y().child(people(host, open, scheme)).child(count.truncate().min_w(0.0))
    });
    col().key("reader-header").w_full().px(HEADER_INSET).gap(space::SM).child(subject).children(people)
}

/// How many of a conversation's people its header shows the faces of.
const PEOPLE: usize = 4;

/// The faces of the people who wrote in the conversation of `open`, each once, in the order they
/// first wrote, as one group: who the conversation is between, before any of it is read. Their
/// names are on their messages below.
fn people<H: ReaderHost>(host: &H, open: &Message, scheme: &Scheme) -> El {
    let store = host.store();
    let mut wrote: Vec<&Message> = Vec::new();
    for message in messages(host, open.id).into_iter().filter_map(|id| store.message(id)) {
        if !wrote.iter().any(|other| same_email(&other.from.email, &message.from.email)) {
            wrote.push(message);
        }
    }
    let faces = wrote.into_iter().take(PEOPLE).map(|message| crate::face(host, message, face::SMALL, scheme));
    // Set apart in the colour of the pane the reader stands in.
    face::stack(faces, face::SMALL, scheme.kit.c.bg_base).key("reader-people")
}

/// Opens up every message of the open conversation (`opened`), or closes every one but the
/// open message, which always shows in full. False when that changes nothing.
pub fn expand_all<H: ReaderHost>(host: &mut H, opened: bool) -> bool {
    let turning = turning(host, opened);
    for &message in &turning {
        host.reader_mut().set_opened(message, opened);
    }
    !turning.is_empty()
}

/// The messages of the open conversation that opening up every one (`opened`), or closing them,
/// would turn: none while no message is open, or while it reads as a chat.
pub(crate) fn turning<H: ReaderHost>(host: &H, opened: bool) -> Vec<MessageId> {
    let Some(open) = host.selection().open() else { return Vec::new() };
    if host.conversation_view() == ConversationView::Chat {
        return Vec::new();
    }
    let turns = |&message: &MessageId| match host.reader().fold(message, open) {
        Fold::Open => false,
        Fold::OpenedUp => !opened,
        Fold::Closed => opened,
    };
    messages(host, open).into_iter().filter(turns).collect()
}

/// Opens up `message` when it is closed, and closes it when it is opened up: its header.
pub(crate) fn turn<H: ReaderHost>(host: &mut H, message: MessageId) {
    let Some(open) = host.selection().open() else { return };
    match host.reader().fold(message, open) {
        Fold::Open => {}
        Fold::OpenedUp => host.reader_mut().set_opened(message, false),
        Fold::Closed => host.reader_mut().set_opened(message, true),
    }
}

#[cfg(test)]
mod tests;

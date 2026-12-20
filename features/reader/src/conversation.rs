//! The open message's conversation, oldest first: its subject, then each message in full or as
//! a line to open it up by. The open message always shows in full, the others while unread; the
//! person opens up or closes one by its header, or all of them at once: Expand All and Collapse
//! All, or `;` and `:` (⌥⌘→ and ⌥⌘← on a Mac besides).
//!
//! Each message opens at the top of its conversation, wherever the last one was scrolled to: the
//! page is keyed by the open message, so another is a page of its own.
//!
//! Over either view, the header switches between the thread and the chat ([`crate::chat`]),
//! copies the conversation as Markdown or prints it all, as Gmail's Print All does
//! ([`crate::transcript`]), and translates what of it isn't
//! in the person's language ([`crate::translation`]).

use ore_core::chat::ConversationView;
use ore_core::{Message, MessageId, same_email};
use ore_ui::keys::{Keys, Shortcut, on_mac};
use ore_ui::{Scheme, display, face, icons, space, widgets};
use rune::{Chord, ChordKey, ChordMod, El, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Loader, SegmentedControl};

use crate::transcript::Wanted;
use crate::{Fold, ReaderHost, card, chat, summary, transcript, translation};

/// The keys that open up every message of the conversation, and close them: Gmail's single keys,
/// and on a Mac Apple Mail's ⌥⌘→ and ⌥⌘← ([`on_mac`]).
pub(crate) const EXPAND_ALL: Keys = Keys::single(';').or(on_mac(&[command_option(ChordKey::Right)]));
pub(crate) const COLLAPSE_ALL: Keys = Keys::single(':').or(on_mac(&[command_option(ChordKey::Left)]));

/// The keys that print the whole conversation: ⌘P, as every app's Print.
pub(crate) const PRINT: Keys = Keys::chords(&[Chord::new(ChordKey::Char('p')).with(ChordMod::Primary)]);

/// ⌥⌘ and `key` on a Mac, Ctrl+Alt and `key` elsewhere.
const fn command_option(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Primary).with(ChordMod::Alt)
}

/// Opening up every message of the conversation (`opened`), or closing them, as a button, a menu
/// and a list of shortcuts name it, and its keys.
pub(crate) const fn fold_all(opened: bool) -> (&'static str, Keys) {
    if opened { ("Expand All", EXPAND_ALL) } else { ("Collapse All", COLLAPSE_ALL) }
}

/// Opening up and closing the conversation, and printing it, and their keys, as Settings lists
/// them.
pub(crate) fn shortcuts() -> Vec<Shortcut> {
    let mut shortcuts: Vec<Shortcut> = [true, false]
        .map(|opened| {
            let (does, keys) = fold_all(opened);
            Shortcut { does, keys }
        })
        .to_vec();
    shortcuts.push(Shortcut { does: "Print All", keys: PRINT });
    shortcuts
}

/// The conversation of `open`, the message open in the reader, as a thread or as a chat, the
/// answer being written to it under the last of its messages ([`ReaderHost::answer_here`]).
pub(crate) fn view<H: ReaderHost>(host: &H, open: &Message, answering: Option<El>, scheme: &Scheme) -> El {
    if host.conversation_view() == ConversationView::Chat {
        return chat::view(host, open, answering, scheme);
    }
    let store = host.store();
    let messages: Vec<(&Message, Fold)> = store
        .conversation(open.id)
        .iter()
        .filter_map(|&id| store.message(id))
        .map(|message| (message, host.reader().fold(message, open.id)))
        .collect();

    let mut list = col().key("reader-conversation").w_full().gap(space::SM);
    for &(message, fold) in &messages {
        list = list.child(card::view(host, message, fold, scheme));
    }
    let header =
        header(host, open, messages.len(), Some(messages.iter().any(|&(_, fold)| fold == Fold::Closed)), scheme);
    let cards = col()
        .w_full()
        .px(space::SM)
        .gap(space::SM)
        .children(summary::card(host, scheme))
        .child(list)
        .children(answering);
    page(page_key(open.id), header, cards)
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

/// The key of the page showing the conversation of `open`.
fn page_key(open: MessageId) -> String {
    format!("reader-{}", open.0)
}

/// The conversation's subject, flagged and marked important when the open message is, and marked
/// when it is muted; then how many messages it has when more than one, the button that opens up or
/// closes them all in a thread (`any_closed` says whether one is closed, none in a chat), Translate
/// where some of it isn't in the person's language, Summarize, Copy as Markdown, Print All, and the
/// switch between the thread and the chat. Where the reader is too narrow for all of it the count
/// gives way first, then the switch goes under the rest.
pub(crate) fn header<H: ReaderHost>(
    host: &H,
    open: &Message,
    count: usize,
    any_closed: Option<bool>,
    scheme: &Scheme,
) -> El {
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
    if open.is_flagged() {
        // Level with the subject's first line.
        let flag = icon(&icons::FLAG_FILLED, 16.0).key("reader-flagged").color(scheme.signal).label("Flagged");
        subject = subject.child(el().h(display::title(k).line_height).center().child(flag));
    }
    // Important while any of the conversation is, as its row in the list shows it.
    let store = host.store();
    if host
        .marked_together(&[open.id])
        .iter()
        .any(|id| store.message(*id).and_then(|m| store.importance(m)) == Some(true))
    {
        let important =
            icon(&icons::IMPORTANT_FILLED, 16.0).key("reader-important").color(k.c.icon_muted).label("Important");
        subject = subject.child(el().h(display::title(k).line_height).center().child(important));
    }
    if host.store().is_muted(open.id) {
        let muted = icon(&icons::MUTE, 16.0).key("reader-muted").color(k.c.icon_muted).label("Muted");
        subject = subject.child(el().h(display::title(k).line_height).center().child(muted));
    }
    let mut line = row().w_full().flex_wrap().justify_end().gap(space::SM).center_y();
    if count > 1 {
        // Its width comes from what the tools leave of the line, from none on.
        let count = text(format!("{count} messages")).key("reader-count").font(k.ty.small).color(k.c.text_muted);
        line = line.child(people(host, open, scheme)).child(count.truncate().grow(1.0).min_w(0.0));
    }
    let mut tools = row().gap(space::SM).center_y();
    if count > 1
        && let Some(any_closed) = any_closed
    {
        tools = tools.child(fold_all_button::<H>(any_closed, host.single_keys(), k));
    }
    tools = tools
        .children(translation::conversation_button(host, open.id, k))
        .children(summary::button(host, k))
        .child(copy_button::<H>(transcript::gathering_for(host, open.id, Wanted::Copy), k))
        .child(print_button::<H>(transcript::gathering_for(host, open.id, Wanted::Print), k));
    line = line.child(tools).child(view_switch::<H>(host, k));
    col().key("reader-header").w_full().px(HEADER_INSET).gap(space::SM).child(subject).child(line)
}

/// How many of a conversation's people its header shows the faces of.
const PEOPLE: usize = 4;

/// The faces of the people who wrote in the conversation of `open`, each once, in the order they
/// first wrote, as one group: who the conversation is between, before any of it is read. Their
/// names are on their messages below.
fn people<H: ReaderHost>(host: &H, open: &Message, scheme: &Scheme) -> El {
    let store = host.store();
    let mut wrote: Vec<&Message> = Vec::new();
    for message in store.conversation(open.id).iter().filter_map(|&id| store.message(id)) {
        if !wrote.iter().any(|other| same_email(&other.from.email, &message.from.email)) {
            wrote.push(message);
        }
    }
    let faces = wrote.into_iter().take(PEOPLE).map(|message| crate::face(host, message, face::SMALL, scheme));
    // Set apart in the colour of the pane the reader stands in.
    face::stack(faces, face::SMALL, scheme.kit.c.bg_base).key("reader-people")
}

/// The button that copies the conversation as Markdown; a loader in its place while the bodies it
/// needs are on their way.
fn copy_button<H: ReaderHost>(gathering: bool, k: &Kit) -> El {
    let button = if gathering {
        IconButton::from_el(Loader::new().size(space::MD).color(k.c.icon_muted).build(k))
    } else {
        IconButton::new(&icons::DUPLICATE)
    };
    button
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Copy as Markdown")
        .help("Copy the conversation as Markdown")
        .on_press(|host: &mut H, tx: &mut Tx| {
            transcript::copy_as_markdown(host, tx);
        })
        .build(k)
        .key("reader-copy-markdown")
}

/// The button that prints the whole conversation; a loader in its place while the bodies it
/// needs are on their way.
fn print_button<H: ReaderHost>(gathering: bool, k: &Kit) -> El {
    let button = if gathering {
        IconButton::from_el(Loader::new().size(space::MD).color(k.c.icon_muted).build(k))
    } else {
        IconButton::new(&icons::PRINT)
    };
    button
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Print All")
        .help("Print the whole conversation")
        .on_press(|host: &mut H, tx: &mut Tx| {
            transcript::print_all(host, tx);
        })
        .build(k)
        .key("reader-print")
}

/// The switch between reading the conversation as a thread and as a chat.
fn view_switch<H: ReaderHost>(host: &H, k: &Kit) -> El {
    let titles = ConversationView::ALL.map(ConversationView::title);
    let picked = ConversationView::ALL.iter().position(|&view| view == host.conversation_view());
    SegmentedControl::new(&titles, picked)
        .label("Conversation view")
        .fit()
        .help(0, "Each message in full, one after another")
        .help(1, "What each message says, as a chat")
        .on_pick(|host: &mut H, picked: usize, _: &mut Tx| {
            if let Some(&view) = ConversationView::ALL.get(picked) {
                host.choose_conversation_view(view);
            }
        })
        .build(k)
        .key("reader-view")
}

/// Expand All while a message is closed, Collapse All once none is.
fn fold_all_button<H: ReaderHost>(any_closed: bool, single_keys: bool, k: &Kit) -> El {
    let opened = any_closed;
    let (label, keys) = fold_all(opened);
    let help = if opened { "Show every message in full" } else { "Show every message but this one as a line" };
    let mut button =
        Button::new(label).variant(ButtonVariant::GhostMuted).control_size(ControlSize::Small).help(help).on_press(
            move |host: &mut H| {
                expand_all(host, opened);
            },
        );
    if let Some(hint) = keys.hint(single_keys) {
        button = button.shortcut(hint);
    }
    button.build(k).key(if opened { "reader-expand-all" } else { "reader-collapse-all" })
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
    let store = host.store();
    store
        .conversation(open)
        .into_iter()
        .filter(|&id| {
            store.message(id).is_some_and(|message| match host.reader().fold(message, open) {
                Fold::Open => false,
                Fold::OpenedUp => !opened,
                Fold::Closed => opened,
            })
        })
        .collect()
}

/// Opens up `message` when it is closed, and closes it when it is opened up: its header.
pub(crate) fn turn<H: ReaderHost>(host: &mut H, message: MessageId) {
    let Some(open) = host.selection().open() else { return };
    let Some(fold) = host.store().message(message).map(|m| host.reader().fold(m, open)) else { return };
    match fold {
        Fold::Open => {}
        Fold::OpenedUp => host.reader_mut().set_opened(message, false),
        Fold::Closed => host.reader_mut().set_opened(message, true),
    }
}

#[cfg(test)]
mod tests;

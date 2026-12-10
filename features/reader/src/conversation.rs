//! The open message's conversation, oldest first: its subject, then each message in full or as
//! a line to open it up by. The open message always shows in full, the others while unread; the
//! person opens up or closes one by its header, or all of them at once: Expand All and Collapse
//! All, or `;` and `:` (⌥⌘→ and ⌥⌘← on a Mac besides).
//!
//! Each message opens at the top of its conversation, wherever the last one was scrolled to: the
//! page is keyed by the open message, so another is a page of its own.
//!
//! Over either view, the header switches between the thread and the chat ([`crate::chat`]),
//! copies the conversation as Markdown ([`crate::transcript`]), and translates what of it isn't
//! in the person's language ([`crate::translation`]).

use ore_core::chat::ConversationView;
use ore_core::{Message, MessageId};
use ore_ui::keys::{Keys, Shortcut, on_mac};
use ore_ui::{Scheme, icons, space, widgets};
use rune::{Chord, ChordKey, ChordMod, El, ScrollSpec, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Loader, SegmentedControl};

use crate::{Fold, ReaderHost, card, chat, summary, transcript, translation};

/// The keys that open up every message of the conversation, and close them: Gmail's single keys,
/// and on a Mac Apple Mail's ⌥⌘→ and ⌥⌘← ([`on_mac`]).
pub(crate) const EXPAND_ALL: Keys = Keys::single(';').or(on_mac(&[command_option(ChordKey::Right)]));
pub(crate) const COLLAPSE_ALL: Keys = Keys::single(':').or(on_mac(&[command_option(ChordKey::Left)]));

/// ⌥⌘ and `key` on a Mac, Ctrl+Alt and `key` elsewhere.
const fn command_option(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Primary).with(ChordMod::Alt)
}

/// Opening up every message of the conversation (`opened`), or closing them, as a button, a menu
/// and a list of shortcuts name it, and its keys.
pub(crate) const fn fold_all(opened: bool) -> (&'static str, Keys) {
    if opened { ("Expand All", EXPAND_ALL) } else { ("Collapse All", COLLAPSE_ALL) }
}

/// Opening up and closing the conversation, and their keys, as Settings lists them.
pub(crate) fn shortcuts() -> Vec<Shortcut> {
    [true, false]
        .map(|opened| {
            let (does, keys) = fold_all(opened);
            Shortcut { does, keys }
        })
        .to_vec()
}

/// The conversation of `open`, the message open in the reader, as a thread or as a chat.
pub(crate) fn view<H: ReaderHost>(host: &H, open: &Message, scheme: &Scheme) -> El {
    if host.conversation_view() == ConversationView::Chat {
        return chat::view(host, open, scheme);
    }
    let store = host.store();
    let messages: Vec<(&Message, Fold)> = store
        .conversation(open.id)
        .iter()
        .filter_map(|&id| store.message(id))
        .map(|message| (message, host.reader().fold(message, open.id)))
        .collect();

    let mut list = col().key("reader-conversation").w_full();
    for (i, &(message, fold)) in messages.iter().enumerate() {
        if i > 0 {
            list = list.child(el().h(1.0).mx(space::SM).fill(scheme.kit.c.border_muted));
        }
        list = list.child(card::view(host, message, fold, scheme));
    }
    // The page's edge is the list's (`space::SM`) and what is on it is set in as far again, so
    // the fill of a header the pointer is over reaches past its words, as a list row's does.
    col().key(page_key(open.id)).w_full().h_full().min_h(0.0).scroll(ScrollSpec::default()).child(
        col()
            .w_full()
            .px(space::MD)
            .py(space::LG)
            .gap(space::SM)
            .child(header(
                host,
                open,
                messages.len(),
                Some(messages.iter().any(|&(_, fold)| fold == Fold::Closed)),
                scheme,
            ))
            .children(summary::card(host, scheme))
            .child(list),
    )
}

/// The key of the page showing the conversation of `open`.
fn page_key(open: MessageId) -> String {
    format!("reader-{}", open.0)
}

/// The conversation's subject, flagged when the open message is; then how many messages it has
/// when more than one, the button that opens up or closes them all in a thread (`any_closed`
/// says whether one is closed, none in a chat), Translate where some of it isn't in the person's
/// language, Summarize, Copy as Markdown, and the switch between the thread and the chat.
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
        .font(k.ty.body_medium)
        .color(k.c.text_base)
        .wrap()
        .grow(1.0)
        .min_w(0.0);
    let mut subject = row().w_full().gap(space::SM).child(widgets::selectable(k, subject));
    if open.is_flagged() {
        subject =
            subject.child(icon(&icons::FLAG_FILLED, 16.0).key("reader-flagged").color(scheme.signal).label("Flagged"));
    }
    let mut tools = row().w_full().gap(space::SM).center_y();
    if count > 1 {
        // The count gives way first where the reader is too narrow for all of its tools.
        let count = text(format!("{count} messages")).key("reader-count").font(k.ty.small).color(k.c.text_muted);
        tools = tools.child(count.truncate().shrink());
    }
    tools = tools.child(el().grow(1.0));
    if count > 1
        && let Some(any_closed) = any_closed
    {
        tools = tools.child(fold_all_button::<H>(any_closed, host.single_keys(), k));
    }
    tools = tools
        .children(translation::conversation_button(host, open.id, k))
        .children(summary::button(host, k))
        .child(copy_button::<H>(transcript::gathering(host, open.id), k))
        .child(view_switch::<H>(host, k));
    col().key("reader-header").w_full().px(space::SM).gap(space::XS).child(subject).child(tools)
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

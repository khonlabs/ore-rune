//! Writing from a message: answering it (to its sender, to everyone it went to, or on to someone
//! else) or, when it is a draft, going on with it. The toolbar offers it for the open message,
//! each message of the conversation shown in full offers it for itself, the row menu for the one
//! message it is opened on, and r, a and f answer the open message ([`answer`]). The reader writes
//! nothing itself: it asks the app to open a composer ([`ReaderHost::compose_answer`],
//! [`ReaderHost::edit_draft`]).

use ore_core::{Answer, MailStore, MessageId};
use ore_ui::{icons, space};
use rune::{El, Icon, row};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, MenuItem};

use crate::ReaderHost;

/// What the person can write from a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Write {
    Answer(Answer),
    /// Go on with it: it is a draft.
    EditDraft,
}

/// A button for writing from a message: its key, icon, label and what it writes.
pub(crate) type Writing = (&'static str, &'static Icon, &'static str, Write);

static ANSWERS: [Writing; 3] = [
    ("reply", &icons::REPLY, "Reply", Write::Answer(Answer::Reply)),
    ("reply-all", &icons::REPLY_ALL, "Reply All", Write::Answer(Answer::ReplyAll)),
    ("forward", &icons::FORWARD, "Forward", Write::Answer(Answer::Forward)),
];

static DRAFT: [Writing; 1] = [("edit-draft", &icons::COMPOSE, "Edit Draft", Write::EditDraft)];

/// The single keys that answer the open message while nothing takes typing: Gmail's, as the
/// reader's other single keys are.
const KEYS: [(char, Answer); 3] = [('r', Answer::Reply), ('a', Answer::ReplyAll), ('f', Answer::Forward)];

/// How the person can write from `message`: a draft is gone on with, anything else answered.
pub(crate) fn writing(store: &MailStore, message: MessageId) -> &'static [Writing] {
    if store.is_draft(message) { &DRAFT } else { &ANSWERS }
}

/// The answer `key`, typed on its own, writes.
pub(crate) fn answer_for(key: char) -> Option<Answer> {
    KEYS.iter().find(|(k, _)| *k == key).map(|&(_, answer)| answer)
}

/// How a button's tooltip names the key that does what it does: "R". None for Edit Draft, which
/// has no key.
fn key_hint(write: Write) -> Option<String> {
    let Write::Answer(answer) = write else { return None };
    let (key, _) = KEYS.iter().find(|(_, a)| *a == answer)?;
    Some(key.to_uppercase().collect())
}

/// Answers the message open in the reader. False when none is open, or the open one is a draft,
/// which is gone on with rather than answered.
pub fn answer<H: ReaderHost>(host: &mut H, answer: Answer) -> bool {
    let Some(open) = host.selection().open() else { return false };
    if host.store().message(open).is_none() || host.store().is_draft(open) {
        return false;
    }
    host.compose_answer(open, answer);
    true
}

fn write<H: ReaderHost>(host: &mut H, message: MessageId, write: Write) {
    match write {
        Write::Answer(answer) => host.compose_answer(message, answer),
        Write::EditDraft => host.edit_draft(message),
    }
}

/// The toolbar's buttons for writing from `message`, the open one, with the keys that do the same.
pub(crate) fn toolbar<H: ReaderHost>(store: &MailStore, message: MessageId, k: &Kit) -> El {
    let mut buttons = row().gap(space::XS).center_y();
    for &(key, glyph, label, writes) in writing(store, message) {
        let mut button = IconButton::new(glyph)
            .variant(IconButtonVariant::GhostMuted)
            .label(label)
            .help(label)
            .on_press(move |host: &mut H| write(host, message, writes));
        if let Some(hint) = key_hint(writes) {
            button = button.shortcut(hint);
        }
        buttons = buttons.child(button.build(k).key(format!("reader-{key}")));
    }
    buttons
}

/// The smaller buttons a message of the conversation shown in full carries for writing from it,
/// keyed `reader-message-{id}-{key}`. `from` names its sender, so each button names the message
/// it writes from to assistive technology.
pub(crate) fn card<H: ReaderHost>(store: &MailStore, message: MessageId, from: &str, k: &Kit) -> El {
    let mut buttons = row().gap(space::XS).center_y();
    for &(key, glyph, label, writes) in writing(store, message) {
        let button = IconButton::new(glyph)
            .variant(IconButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .label(format!("{label}, message from {from}"))
            .help(label)
            .on_press(move |host: &mut H| write(host, message, writes))
            .build(k)
            .key(format!("reader-message-{}-{key}", message.0));
        buttons = buttons.child(button);
    }
    buttons
}

/// The row menu's items for writing from `message`, the one message it is opened on, keyed
/// `reader-menu-{key}`; `dismiss` closes the menu first.
pub(crate) fn menu_items<H: ReaderHost>(
    store: &MailStore,
    message: MessageId,
    dismiss: fn(&mut H),
) -> impl Iterator<Item = MenuItem> {
    writing(store, message).iter().map(move |&(key, glyph, label, writes)| {
        let item = MenuItem::new(label).key(format!("reader-menu-{key}")).icon(glyph).on_select(move |host: &mut H| {
            dismiss(host);
            write(host, message, writes);
        });
        match key_hint(writes) {
            Some(hint) => item.shortcut(hint),
            None => item,
        }
    })
}

#[cfg(test)]
mod tests;

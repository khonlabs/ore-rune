//! Writing from a message: answering it (to its sender, to everyone it went to, or on to someone
//! else) or, when it is a draft, going on with it. The bar over the foot of the open message's
//! conversation offers it ([`foot`]); each message of a thread shown in full offers its first way
//! for itself, Reply or Edit Draft, as Gmail's do, and the rest under its More button ([`first`]);
//! a chat's bubble shown whole offers every way, having no More button ([`buttons`]); the row menu
//! offers it for the one message it is opened on; and r, a and f, or ⌥⌘R, ⇧⌘R and ⇧⌘F, answer the
//! open message ([`answer`]). The reader writes nothing itself: it asks the app to open a composer
//! ([`ReaderHost::compose_answer`], [`ReaderHost::edit_draft`]).

use ore_core::{Address, Answer, Message, MessageId, replies_to};
use ore_ui::keys::{Keys, Press, Shortcut};
use ore_ui::{Scheme, face, icons, space, surface};
use rune::{Chord, ChordKey, ChordMod, El, Icon, Transition, Tx, el, row, text};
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
    ("reply", &icons::REPLY, title(Answer::Reply), Write::Answer(Answer::Reply)),
    ("reply-all", &icons::REPLY_ALL, title(Answer::ReplyAll), Write::Answer(Answer::ReplyAll)),
    ("forward", &icons::FORWARD, title(Answer::Forward), Write::Answer(Answer::Forward)),
];

static DRAFT: [Writing; 1] = [("edit-draft", &icons::COMPOSE, "Edit Draft", Write::EditDraft)];

/// The keys that answer the open message: Gmail's single keys, as the reader's others are, and
/// Apple Mail's chords, but for Reply's: ⌘R gets new mail, so Reply has ⌥⌘R beside Reply All's ⇧⌘R.
pub(crate) const KEYS: [(Answer, Keys); 3] = [
    (Answer::Reply, Keys::single('r').or(&[command(ChordKey::Char('r')).with(ChordMod::Alt)])),
    (Answer::ReplyAll, Keys::single('a').or(&[command(ChordKey::Char('r')).with(ChordMod::Shift)])),
    (Answer::Forward, Keys::single('f').or(&[command(ChordKey::Char('f')).with(ChordMod::Shift)])),
];

/// `key` with ⌘ on a Mac, Ctrl elsewhere.
const fn command(key: ChordKey) -> Chord {
    Chord::new(key).with(ChordMod::Primary)
}

/// How the person can write from `message`: a draft is gone on with, anything else answered.
pub(crate) fn writing<H: ReaderHost>(host: &H, message: MessageId) -> &'static [Writing] {
    if host.store().is_draft(message) { &DRAFT } else { &ANSWERS }
}

/// The answer `press` writes.
pub(crate) fn answer_for(press: Press<'_>, tx: &Tx) -> Option<Answer> {
    KEYS.iter().find(|(_, keys)| keys.matches(press, tx)).map(|&(answer, _)| answer)
}

/// The answers and their keys, as Settings lists them.
pub(crate) fn shortcuts() -> Vec<Shortcut> {
    KEYS.iter().map(|&(answer, keys)| Shortcut { does: title(answer), keys }).collect()
}

/// What answering does, as a button and a list of shortcuts name it.
pub(crate) const fn title(answer: Answer) -> &'static str {
    match answer {
        Answer::Reply => "Reply",
        Answer::ReplyAll => "Reply All",
        Answer::Forward => "Forward",
    }
}

/// The key a button's tooltip names for `write`: none for Edit Draft, which has no key.
fn key_hint(write: Write, single_keys: bool) -> Option<String> {
    let Write::Answer(answer) = write else { return None };
    let (_, keys) = KEYS.iter().find(|(a, _)| *a == answer)?;
    keys.hint(single_keys)
}

/// Answers the message open in the reader. False when none is open, or the open one is a draft,
/// which is gone on with rather than answered.
pub fn answer<H: ReaderHost>(host: &mut H, answer: Answer) -> bool {
    let Some(open) = answerable(host) else { return false };
    host.compose_answer(open, answer);
    true
}

/// The message open in the reader, when it can be answered: it is in the store, and no draft.
pub(crate) fn answerable<H: ReaderHost>(host: &H) -> Option<MessageId> {
    let open = host.selection().open()?;
    (host.store().message(open).is_some() && !host.store().is_draft(open)).then_some(open)
}

fn write<H: ReaderHost>(host: &mut H, message: MessageId, write: Write) {
    match write {
        Write::Answer(answer) => host.compose_answer(message, answer),
        Write::EditDraft => host.edit_draft(message),
    }
}

/// How tall the bar that answers the open message is: a finger's width and the glass round it.
const BAR: f32 = 6.0 * space::GRID;
/// How far the bar floats off the foot and the sides of the page.
const BAR_INSET: f32 = space::MD;
/// The widest the bar gets: a line to press, not a field to fill.
const BAR_WIDEST: f32 = 60.0 * space::GRID;
/// The face on the bar, and how far its last button stands off the bar's end: as far as off its
/// top and foot, so the bar's corner is the button's, that far out, and the two round off as one.
const BAR_FACE: f32 = face::SMALL + space::SM;
const BAR_EDGE: f32 = space::XS + space::XS / 2.0;
/// What a page leaves under its last card for the bar that floats over its foot.
pub(crate) const BAR_ROOM: f32 = BAR + 2.0 * BAR_INSET;

/// The bar that answers `message`, the open one, floating over the foot of its conversation: the
/// face of who a reply goes to and "Reply to …", the whole of it one press that opens a reply where a message
/// is written, then the other ways to answer with the keys that do the same, the last of them
/// the one in ink. A draft's goes on with it. None for mail that can't be written from: Ore has
/// the message no more. None while the conversation is `answered` either, an answer being written
/// under it, nor while a message is being written over the same foot
/// ([`ReaderHost::covers_foot`]); each message still carries its own buttons ([`card`]).
///
/// Its buttons are keyed `reader-{key}`, the line `reader-reply-to`.
fn bar<H: ReaderHost>(host: &H, message: &Message, answered: bool, scheme: &Scheme) -> Option<El> {
    if answered || host.covers_foot() {
        return None;
    }
    let k = &scheme.kit;
    let id = message.id;
    let ways = writing(host, id);
    let &(_, _, _, first) = ways.first()?;
    // Who the reply goes to, who needn't be who wrote the message: mail the person sent goes on to
    // whom it went, and a list may ask for replies elsewhere.
    let answered = replies_to(host.store(), message);
    let says = match first {
        Write::Answer(_) if answered.is_empty() => "Reply…".to_owned(),
        Write::Answer(_) => {
            let names: Vec<&str> = answered.iter().map(Address::display_name).collect();
            format!("Reply to {}…", names.join(", "))
        }
        Write::EditDraft => "Go on with this draft…".to_owned(),
    };
    let to = answered.first().filter(|_| matches!(first, Write::Answer(_))).unwrap_or(&message.from);
    let line = row()
        .key("reader-reply-to")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(space::SM)
        .center_y()
        .role("button")
        .label(says.clone())
        .child(crate::face_of(host, to, BAR_FACE, scheme))
        .child(text(says).font(k.ty.ui).color(k.c.text_muted).truncate().grow(1.0).min_w(0.0))
        .on_press(move |host: &mut H| write(host, id, first));

    let mut buttons = row().gap(space::XS).center_y();
    // The first way is the bar's own: its button stands last, in ink, where a hand ends up.
    for (at, &(key, glyph, label, writes)) in ways.iter().enumerate().rev() {
        let variant = if at == 0 { IconButtonVariant::Contrast } else { IconButtonVariant::GhostMuted };
        let mut button = IconButton::new(glyph)
            .variant(variant)
            .control_size(ControlSize::ExtraLarge)
            .label(label)
            .help(label)
            .on_press(move |host: &mut H| write(host, id, writes));
        if let Some(hint) = key_hint(writes, host.single_keys()) {
            button = button.shortcut(hint);
        }
        buttons = buttons.child(button.build(k).key(format!("reader-{key}")));
    }
    let inside = row().w_full().max_w(BAR_WIDEST).pl(space::SM).pr(BAR_EDGE).gap(space::SM).center_y();
    Some(surface::glass(k, inside, BAR, k.radius.xs + BAR_EDGE).key("reader-bar").child(line).child(buttons))
}

/// The foot of the open message's conversation, which holds its [`bar`] while it offers one,
/// centred; what the bar doesn't cover still scrolls and takes presses. The bar fades as it goes
/// for an answer and as it comes back, the foot staying where it is.
pub(crate) fn foot<H: ReaderHost>(host: &H, message: &Message, answered: bool, scheme: &Scheme) -> El {
    let beside = || el().grow(1.0).a11y_hidden();
    let bar = bar(host, message, answered, scheme).map(|bar| bar.transition(Transition::opacity()));
    row()
        .key("reader-bar-row")
        .pin(Some(BAR_INSET), None, Some(BAR_INSET), Some(BAR_INSET))
        .child(beside())
        .children(bar)
        .child(beside())
}

/// The smaller button a message of a thread shown in full carries for writing from it: its first
/// way, Reply or Edit Draft, keyed `reader-message-{id}-{key}`; the others are under its More
/// button. `from` names its sender, so the button names the message it writes from to assistive
/// technology.
pub(crate) fn first<H: ReaderHost>(host: &H, message: MessageId, from: &str, k: &Kit) -> Option<El> {
    writing(host, message).first().map(|&writing| small::<H>(message, writing, from, k))
}

/// The smaller buttons a chat's bubble shown whole carries for writing from its message, every
/// way, keyed `reader-message-{id}-{key}`. `from` names its sender, as [`first`]'s does.
pub(crate) fn buttons<H: ReaderHost>(host: &H, message: MessageId, from: &str, k: &Kit) -> El {
    let buttons = writing(host, message).iter().map(|&writing| small::<H>(message, writing, from, k));
    row().gap(space::XS).center_y().children(buttons)
}

/// The smaller button that writes from `message` as `writing` says.
fn small<H: ReaderHost>(message: MessageId, (key, glyph, label, writes): Writing, from: &str, k: &Kit) -> El {
    IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(format!("{label}, message from {from}"))
        .help(label)
        .on_press(move |host: &mut H| write(host, message, writes))
        .build(k)
        .key(format!("reader-message-{}-{key}", message.0))
}

/// The row menu's items for writing from `message`, the one message it is opened on, keyed
/// `reader-menu-{key}`; `dismiss` closes the menu first.
pub(crate) fn menu_items<H: ReaderHost>(
    host: &H,
    message: MessageId,
    dismiss: fn(&mut H),
) -> impl Iterator<Item = MenuItem> {
    let single_keys = host.single_keys();
    writing(host, message).iter().map(move |&(key, glyph, label, writes)| {
        let item = MenuItem::new(label).key(format!("reader-menu-{key}")).icon(glyph).on_select(move |host: &mut H| {
            dismiss(host);
            write(host, message, writes);
        });
        match key_hint(writes, single_keys) {
            Some(hint) => item.shortcut(hint),
            None => item,
        }
    })
}

#[cfg(test)]
mod tests;

//! Answers written under the conversation they answer, as Gmail writes them: each a card under the
//! last message, headed by the face of who it goes from, how it answers and the names of who it
//! goes to, rather than by fields; the message under that, a few lines to start with and growing
//! as it is written, and the composer's foot ([`sheet`]). Pressing the names shows To, Cc and Bcc
//! in their place. Pop Out moves the answer to the corner, where it has every field; so does
//! going to its subject, which only the corner shows.
//!
//! An answer stays with its conversation, showing whenever the reader shows that: one the person
//! leaves without writing in goes ([`follow_reader`]).

use ore_core::{Answer, Draft, MessageId};
use ore_ui::{Scheme, face, icons, motion, space, surface};
use rune::{Edge, El, Icon, KeyEvent, Tx, col, el, icon, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Loader};

use crate::dock::{Composer, ComposerId, Opened, Seat};
use crate::leaving::discard;
use crate::writing::{Field, Writing};
use crate::{ComposerHost, fields, keys, sheet};

/// The message's least height in lines: room to start an answer, not a page to fill.
const BODY_ROWS: usize = 4;
/// How tall a card is while what its answer starts from is read: about as tall as it will be.
const PREPARING_HEIGHT: f32 = 16.0 * space::GRID;

/// The answers written under `conversation`, the one the reader shows, oldest first: none while
/// none is.
pub(crate) fn view<H: ComposerHost>(
    host: &H,
    conversation: &[MessageId],
    scheme: &Scheme,
    layer: &mut Vec<El>,
) -> Option<El> {
    let answers: Vec<&Composer> = host.dock().answering_in(conversation).collect();
    if answers.is_empty() {
        return None;
    }
    let cards: Vec<El> = answers.into_iter().map(|composer| card(host, composer, scheme, layer)).collect();
    Some(col().key("composer-answers").w_full().gap(space::SM).children(cards))
}

/// Whether composer `id` is written under a conversation the reader doesn't show: what it answers
/// is open no more, or gone.
pub(crate) fn out_of_sight<H: ComposerHost>(host: &H, id: ComposerId) -> bool {
    host.dock()
        .composer(id)
        .filter(|composer| composer.seat == Seat::Inline)
        .and_then(Composer::answers)
        .is_some_and(|message| !host.answers_here(message))
}

/// Moves each answer written under a conversation the reader no longer shows on: one whose message
/// is gone goes to the corner, so what it holds stays at hand; one the person wrote nothing in
/// goes, as nothing of theirs is lost; the rest wait with their conversation, out of
/// the front. True when one moved.
pub(crate) fn follow_reader<H: ComposerHost>(host: &mut H) -> bool {
    let moving: Vec<(ComposerId, Move)> =
        host.dock().composers().iter().filter_map(|composer| Some((composer.id, moving_on(host, composer)?))).collect();
    for &(id, step) in &moving {
        match step {
            Move::ToCorner => host.dock_mut().pop_out(id),
            Move::Away => discard(host, id),
            Move::Aside => host.dock_mut().minimize(id),
        }
    }
    !moving.is_empty()
}

/// Where an answer goes once the reader no longer shows its conversation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    /// To the corner: its message is gone, and its conversation with it, so it can't show where it
    /// was again. What it holds, and what it has to tell, stays at hand there.
    ToCorner,
    /// Away: the person wrote nothing in it, and can answer the message again.
    Away,
    /// Out of the front, to wait for its conversation.
    Aside,
}

/// How `composer` moves on from what the reader shows now: nothing while it shows, or waits aside
/// already.
fn moving_on<H: ComposerHost>(host: &H, composer: &Composer) -> Option<Move> {
    if !out_of_sight(host, composer.id) {
        return None;
    }
    let gone = composer.answers().is_none_or(|message| host.store().message(message).is_none());
    let says_nothing = composer.writing().is_none_or(|writing| !writing.draft.says_anything());
    match (gone, says_nothing) {
        (true, _) => Some(Move::ToCorner),
        (false, true) => Some(Move::Away),
        (false, false) => (host.dock().front() == Some(composer.id)).then_some(Move::Aside),
    }
}

/// One answer's card: it takes the keyboard back where it was when pressed on its margins, takes
/// the composer's keys first, and attaches files dropped on it. It comes up a step as it opens.
fn card<H: ComposerHost>(host: &H, composer: &Composer, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let id = composer.id;
    let mut frame = col()
        .key(id.key("inline"))
        .w_full()
        .padding(space::SM)
        .role("group")
        .label(composer.title().to_owned())
        .preserve_focus_on_press(true)
        .on_press(move |host: &mut H| host.dock_mut().bring_forward(id));
    frame = match composer.writing() {
        Some(writing) => {
            let head = head::<H>(host, composer, writing, scheme, layer);
            let written = col()
                .key(id.key("written"))
                .w_full()
                .child(sheet::message(host, id, writing, head, BODY_ROWS, scheme))
                .children(sheet::foot(host, id, writing, scheme, layer));
            frame
                .on_key_preview(move |host: &mut H, ev: &KeyEvent, tx: &mut Tx| keys::on_key(host, id, ev, tx))
                .child(revealed::<H>(id, written))
        }
        // Until what it starts from is read, it takes no typing, which that would write over.
        None => frame.child(revealed::<H>(
            id,
            col()
                .key(id.key("preparing"))
                .w_full()
                .h(PREPARING_HEIGHT)
                .center()
                .child(Loader::new().size(20.0).build(k)),
        )),
    };
    if composer.writing().is_some() {
        frame = sheet::takes_files::<H>(frame, id, composer.dropping, k);
    }
    surface::card(k, frame).transition(motion::step_in(Some(Edge::Bottom)))
}

/// `content` of composer `id`'s card, which scrolls the card into view as it comes: as the answer
/// opens, once it starts, and as its conversation shows again.
fn revealed<H: ComposerHost>(id: ComposerId, content: El) -> El {
    content.on_mount(move |_: &mut H, tx: &mut Tx| {
        tx.live_only();
        tx.scroll_into_view(id.key("inline"));
    })
}

/// The face of who it goes from, how it answers, then who it goes to: their names on one line,
/// a press that shows To, Cc and Bcc instead; then Pop Out.
fn head<H: ComposerHost>(host: &H, composer: &Composer, writing: &Writing, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let id = composer.id;
    let top = row()
        .key(id.key("head"))
        .w_full()
        .padding(space::SM)
        .gap(space::MD)
        .center_y()
        .children(sender_face(&writing.draft, scheme))
        .child(kind(composer, k))
        .child(if writing.shows_recipients { el().grow(1.0) } else { names::<H>(id, writing, k) })
        .child(
            IconButton::new(&icons::OPEN_OUTSIDE)
                .variant(IconButtonVariant::GhostMuted)
                .control_size(ControlSize::Small)
                .label("Pop Out")
                .help("Pop Out to Write in the Corner")
                .on_press(move |host: &mut H| pop_out(host, id))
                .build(k)
                .key(id.key("pop-out")),
        );
    let head = col().w_full().child(top);
    if writing.shows_recipients { head.child(fields::recipients(host, id, writing, scheme, layer)) } else { head }
}

/// The face of who the answer goes from, in their own colour.
fn sender_face(draft: &Draft, scheme: &Scheme) -> Option<El> {
    let from = Draft::addresses(&draft.from).into_iter().next()?;
    let initials = from.initials();
    Some(face::Face::new(&initials).tint(scheme.tint_of(&from.email)).size(face::SIZE).build(scheme))
}

/// How the composer answers, as the reader's buttons show it.
fn kind(composer: &Composer, k: &Kit) -> El {
    let (glyph, label): (&'static Icon, &str) = match composer.opened_for {
        Opened::Answer(_, Answer::Reply) => (&icons::REPLY, "Reply"),
        Opened::Answer(_, Answer::ReplyAll) => (&icons::REPLY_ALL, "Reply All"),
        Opened::Answer(_, Answer::Forward) => (&icons::FORWARD, "Forward"),
        Opened::New | Opened::Edit(_) => (&icons::COMPOSE, "Message"),
    };
    icon(glyph, 16.0).color(k.c.icon_muted).label(label).key(composer.id.key("kind"))
}

/// Who the answer goes to, by name, on one line: a press shows To, Cc and Bcc in its place, the
/// keyboard in To.
fn names<H: ComposerHost>(id: ComposerId, writing: &Writing, k: &Kit) -> El {
    let (said, ink) = match fields::names(writing) {
        Some(names) => (names, k.c.text_base),
        None => ("Recipients".to_owned(), k.c.text_muted),
    };
    let line = row()
        .key(id.key("names"))
        .grow(1.0)
        .min_w(0.0)
        .px(space::XS)
        .py(space::XS)
        .radius(k.radius.sm)
        .role("button")
        .label(format!("Recipients: {said}"))
        .child(text(said).font(k.ty.ui).color(ink).truncate())
        .on_press(move |host: &mut H| {
            if let Some(writing) = host.dock_mut().writing_mut(id) {
                writing.focus(Field::To);
            }
        });
    k.interactive(line)
}

/// Moves composer `id` to the corner, as Gmail's Pop Out does, with the keyboard where it was.
pub(crate) fn pop_out<H: ComposerHost>(host: &mut H, id: ComposerId) {
    let dock = host.dock_mut();
    dock.pop_out(id);
    dock.bring_forward(id);
}

#[cfg(test)]
mod tests;

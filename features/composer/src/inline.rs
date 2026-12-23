//! Answers written under the conversation they answer, as Gmail writes them: each a card under the
//! last message, headed by the face of who it goes from, how it answers and the names of who it
//! goes to, rather than by fields; the message under that, a few lines to start with and growing
//! as it is written, and the composer's foot ([`sheet`]). Pressing the names shows To, Cc and Bcc
//! in their place. Pop Out moves the answer to the corner, where it has every field; so does
//! going to its subject, which only the corner shows.
//!
//! An answer stays with its conversation, showing whenever the reader shows that: one the person
//! leaves without writing in goes ([`follow_reader`]).

use ore_core::{Answer, Draft};
use ore_ui::{Scheme, face, icons, motion, space, surface};
use rune::{Edge, El, Icon, KeyEvent, Transition, Tx, col, el, icon, row, text};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem};

use crate::answering;
use crate::asking::{Asking, ask, stop_asking};
use crate::dock::{Composer, ComposerId, Opened, Seat, Stage};
use crate::leaving::discard;
use crate::writing::{Field, Writing};
use crate::{ComposerHost, dropping, fields, files, keys, preparing, sheet};

/// The message's least height in lines: room to start an answer, not a page to fill.
const BODY_ROWS: usize = 4;
/// How tall a card is while what its answer starts from is read: about as tall as it will be.
const PREPARING_HEIGHT: f32 = 16.0 * space::GRID;

/// The answers written under the conversation the reader shows, oldest first: none while none is.
pub(crate) fn view<H: ComposerHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El> {
    let answers = host.dock().composers().iter().filter(|composer| shown_at(host, composer) == Some(Seat::Inline));
    let cards: Vec<El> = answers.map(|composer| card(host, composer, scheme, layer)).collect();
    (!cards.is_empty()).then(|| col().key("composer-answers").w_full().gap(space::SM).children(cards))
}

/// Where `composer` shows: nowhere while it is written under a conversation the reader doesn't
/// show, what it answers being open no more, or gone. The one answer to that, for what is drawn
/// under the conversation, what the reader leaves to it, and what comes to the corner.
pub(crate) fn shown_at<H: ComposerHost>(host: &H, composer: &Composer) -> Option<Seat> {
    match composer.seat {
        Seat::Corner => Some(Seat::Corner),
        Seat::Inline => composer.answers().is_none_or(|message| host.answers_here(message)).then_some(Seat::Inline),
    }
}

/// Brings composer `id` in front where the person sees it: one written under a conversation the
/// reader doesn't show comes to the corner.
pub(crate) fn bring_in_sight<H: ComposerHost>(host: &mut H, id: ComposerId) {
    if host.dock().composer(id).is_some_and(|composer| shown_at(host, composer).is_none()) {
        host.dock_mut().pop_out(id);
    }
    host.dock_mut().bring_forward(id);
}

/// Moves each answer written under a conversation the reader no longer shows on: one whose message
/// is gone goes to the corner, so what it holds stays at hand; one that holds nothing of the
/// person's own goes, as nothing of theirs is lost ([`Composer::holds_theirs`]); the rest wait with
/// their conversation, out of the front. True when one moved.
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
    /// Away: it holds nothing of the person's own, and they can answer the message again.
    Away,
    /// Out of the front, to wait for its conversation.
    Aside,
}

/// How `composer` moves on from what the reader shows now: nothing while it shows, or waits aside
/// already.
fn moving_on<H: ComposerHost>(host: &H, composer: &Composer) -> Option<Move> {
    if shown_at(host, composer).is_some() {
        return None;
    }
    let gone = composer.answers().is_none_or(|message| host.store().message(message).is_none());
    match (gone, composer.holds_theirs()) {
        (true, _) => Some(Move::ToCorner),
        (false, false) => Some(Move::Away),
        (false, true) => (host.dock().front() == Some(composer.id)).then_some(Move::Aside),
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
    frame = match &composer.stage {
        Stage::Writing(writing) => {
            let head = head::<H>(host, composer, writing, scheme, layer);
            // Keyed by how it answers: switched to another way, it is written anew, fading in
            // where the last stood rather than reflowing through it.
            let written = col()
                .key(id.key(&format!("written-{}", way_key(composer))))
                .w_full()
                .child(sheet::message(host, id, writing, head, BODY_ROWS, scheme))
                .children(sheet::foot(host, id, writing, scheme, layer))
                .transition(Transition::opacity());
            frame
                .on_key_preview(move |host: &mut H, ev: &KeyEvent, tx: &mut Tx| keys::on_key(host, id, ev, tx))
                .child(written)
        }
        Stage::Preparing(preparing) => {
            let waits = preparing::view::<H>(id, composer.opened_for, preparing, BODY_ROWS, k).min_h(PREPARING_HEIGHT);
            frame.child(waits).children(files::shelf::view(host, id, scheme))
        }
    };
    frame = frame.child(reveal(host, composer));
    frame = dropping::frame::<H>(frame, id, composer.held, k);
    surface::card(k, motion::stepping(frame)).transition(motion::step_in(Some(Edge::Bottom)))
}

/// The key of how `composer` answers, as its menu items name it.
fn way_key(composer: &Composer) -> &'static str {
    match composer.opened_for {
        Opened::Answer(_, answer) => WAYS.iter().find(|way| way.0 == answer).map_or("message", |way| way.3),
        Opened::New | Opened::Edit(_) => "message",
    }
}

/// What scrolls the card of `composer` into view, drawing nothing: as the answer opens, once it
/// starts, as it is switched to another way, as its conversation shows again, and once what it
/// answers has come above it, which moves it down. A card that shows what it encloses may be
/// longer than the page is tall: the message, under its fields, comes into view then, not the end
/// of what is under it.
///
/// The page glides there, and on as the answer starts, so the answer comes up from under what it
/// answers rather than being there all at once in place of it.
fn reveal<H: ComposerHost>(host: &H, composer: &Composer) -> El {
    let id = composer.id;
    let encloses = composer.writing().is_some_and(|writing| writing.shows_enclosure);
    let shown = id.key(if encloses { "body" } else { "inline" });
    let stage = composer.writing().map_or("preparing", |_| way_key(composer));
    let under = if composer.answers().is_some_and(|message| host.awaits_text_of(message)) { "awaited" } else { "read" };
    el().key(id.key(&format!("reveal-{stage}-{under}"))).on_mount(move |host: &mut H, tx: &mut Tx| {
        if let Some(writing) = host.dock_mut().writing_mut(id) {
            writing.comes_up = false;
        }
        tx.animated();
        tx.scroll_center(shown.as_str());
    })
}

/// Whether an answer starts, or is switched to another way, where the reader shows it, in this
/// change: what the person asked for goes on coming up, however long what it starts from took to
/// read.
pub(crate) fn comes_up<H: ComposerHost>(host: &H) -> bool {
    host.dock().composers().iter().any(|composer| {
        composer.writing().is_some_and(|writing| writing.comes_up) && shown_at(host, composer) == Some(Seat::Inline)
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
        .child(ways::<H>(host, composer, k, layer))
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

/// The ways to answer, each with its glyph as the reader's buttons show it and its menu item's key.
const WAYS: [(Answer, &Icon, &str, &str); 3] = [
    (Answer::Reply, &icons::REPLY, "Reply", "answer-reply"),
    (Answer::ReplyAll, &icons::REPLY_ALL, "Reply All", "answer-reply-all"),
    (Answer::Forward, &icons::FORWARD, "Forward", "answer-forward"),
];

/// How the composer answers, its glyph a press away from the menu that switches it, as Gmail's
/// beside who an answer goes to: Reply, Reply All and Forward ([`answering::switch`]), a way
/// another composer answers the message already offered but not taken; then Edit Subject and Pop
/// Out, which move it to the corner, where its subject shows.
fn ways<H: ComposerHost>(host: &H, composer: &Composer, k: &Kit, layer: &mut Vec<El>) -> El {
    let id = composer.id;
    let answering = match composer.opened_for {
        Opened::Answer(_, answer) => Some(answer),
        Opened::New | Opened::Edit(_) => None,
    };
    let (glyph, label) = WAYS
        .iter()
        .find(|way| Some(way.0) == answering)
        .map_or((&icons::COMPOSE, "Message"), |&(_, glyph, label, _)| (glyph, label));
    let trigger = row()
        .key(id.key("kind"))
        .padding(space::XS)
        .center_y()
        .radius(k.radius.sm)
        .role("button")
        .label(format!("Type of Response: {label}"))
        .child(icon(glyph, 16.0).color(k.c.icon_muted))
        .child(icon(k.glyph.chevron_down, 12.0).color(k.c.icon_muted))
        .on_press(move |host: &mut H| {
            let open = matches!(host.dock().composer(id).and_then(|c| c.questions.asked()), Some(Asking::Answering));
            if open { stop_asking(host, id) } else { ask(host, id, Asking::Answering) }
        });
    let menu = Menu::new(id.key("ways"))
        .label("Type of Response")
        .trigger(k.interactive(trigger))
        .open(matches!(composer.questions.asked(), Some(Asking::Answering)))
        .on_close(move |host: &mut H| stop_asking(host, id));
    let items = WAYS.iter().map(|&(answer, glyph, label, key)| {
        let item = MenuItem::new(label).key(id.key(key)).icon(glyph).radio(answering == Some(answer));
        if answering == Some(answer) || answering::can_switch(host, id, answer) {
            item.on_select_tx(move |host: &mut H, tx: &mut Tx| answering::switch(host, id, answer, tx.clock()))
        } else {
            item.aria_disabled(true).help("Another message answers this way already")
        }
    });
    let edit_subject = MenuItem::new("Edit Subject").key(id.key("edit-subject")).on_select(move |host: &mut H| {
        pop_out(host, id);
        if let Some(writing) = host.dock_mut().writing_mut(id) {
            writing.focus(Field::Subject);
        }
    });
    let pop_out_item = MenuItem::new("Pop Out").key(id.key("pop-out-item")).icon(&icons::OPEN_OUTSIDE).on_select(
        move |host: &mut H| {
            pop_out(host, id);
        },
    );
    items.fold(menu, Menu::item).separator().item(edit_subject).item(pop_out_item).build(k, layer)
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
    stop_asking(host, id);
    let dock = host.dock_mut();
    dock.pop_out(id);
    dock.bring_forward(id);
}

#[cfg(test)]
mod tests;

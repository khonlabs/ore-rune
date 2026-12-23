//! One message of a chat: a bubble of what it says itself, the person's own on the right and
//! everyone else's on the left beside their sender's face. The first of a run of one sender's
//! carries their name; each carries when it was sent, or goes while it is scheduled, and marks one
//! new to the person, unread or flagged.
//!
//! Brief, it shows what its sender wrote ([`ore_core::document::fresh`]), its first blocks only
//! when long, under Show More. Once all of that shows, three dots stand where it trims the history
//! it quotes and its signature, and show them there, as a thread's messages have ([`body`]).
//! Whole, it shows who it went to and the buttons that answer it besides. Its sender's name, its
//! chevron and Return open it whole and brief again; a secondary press opens its menu: answer it,
//! file it, mark it, translate it, copy it. Translated, it says all it says in the person's
//! language, under the line that gives its own words back ([`translation`]).

use std::f32::consts::PI;

use ore_core::chat::{Bubble, Side};
use ore_core::document::fresh;
use ore_core::{Message, MessageId};
use ore_page::{Amount, Room};
use ore_ui::{Scheme, format, icons, space, widgets};
use rune::{El, Key, KeyEvent, Tx, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

use crate::chat::{self, Unfold};
use crate::{ReaderHost, Reading, answer, body, card, files, invitation, menu, scheduled, summary, translation};

/// How many characters a brief bubble shows before Show More, in whole blocks.
const BRIEF: usize = 1_200;

/// How much room is kept beside a bubble, on the side away from its sender: it never spans the
/// reader.
const GUTTER: f32 = 12.0 * space::GRID;

/// The room between a bubble's sides and what is in it.
const INSET: f32 = space::MD;

/// How wide what a bubble says may be in a row `width` wide: the person's `own` has no face beside it.
fn room(width: f32, own: bool) -> f32 {
    let face = if own { 0.0 } else { widgets::AVATAR + space::SM };
    (width - face - space::SM - GUTTER - 2.0 * INSET).max(0.0)
}

/// The key of `message`'s bubble, as the chat's rows know it.
pub(crate) fn key(message: MessageId) -> String {
    format!("reader-bubble-{}", message.0)
}

/// `bubble`'s row in the chat of `open`, `width` points wide, or not laid out yet.
pub(crate) fn view<H: ReaderHost>(
    host: &H,
    bubble: Bubble,
    open: MessageId,
    width: Option<f32>,
    scheme: &Scheme,
) -> El {
    let Some(message) = host.store().message(bubble.message) else { return el().key(key(bubble.message)) };
    let k = &scheme.kit;
    let id = message.id;
    let unfold = host.reader().chat.unfold(id);
    let outgoing = bubble.side == Side::Outgoing;

    let mut inside = col().w_full().gap(space::SM);
    if bubble.leads || unfold == Some(Unfold::Whole) {
        inside = inside.child(sender::<H>(host, message, outgoing, unfold, k));
    }
    if unfold == Some(Unfold::Whole) {
        inside = inside.children(card::addresses(message, k)).children(scheduled::banner(host, message, scheme));
    }
    let room = width.map(|width| room(width, outgoing));
    inside = inside
        .child(content(host, message, unfold, room, scheme))
        .child(footer(host, message, outgoing, unfold, scheme));

    let balloon = col()
        .key(format!("reader-bubble-{}-balloon", id.0))
        .shrink()
        .min_w(0.0)
        .px(INSET)
        .py(space::SM)
        .radius(k.radius.lg)
        .child(inside);
    let balloon = if outgoing { balloon.fill(k.c.layer_01) } else { balloon.border(1.0, k.c.border_muted) };
    let gutter = el().grow(1.0).min_w(GUTTER);
    let mut line =
        row().key(key(id)).w_full().items_start().gap(space::SM).pt(if bubble.leads { space::SM } else { 0.0 });
    line = if outgoing {
        line.child(gutter).child(balloon)
    } else {
        let face = if bubble.leads {
            crate::face(host, message, widgets::AVATAR, scheme)
        } else {
            el().size(widgets::AVATAR, widgets::AVATAR)
        };
        line.child(face).child(balloon).child(gutter)
    };
    let name = if outgoing { "you" } else { message.from.display_name() };
    let when = match scheduled::time(host, message) {
        Some(at) => format!("scheduled for {}", format::coming(at, format::now())),
        None => format::long_date(message.received),
    };
    line.role("article")
        .label(format!("Message from {name}, {when}"))
        .focusable(true)
        .keyboard_focus_only()
        .on_key(move |host: &mut H, key: &KeyEvent, tx: &mut Tx| on_key(host, open, id, key, tx))
        .on_secondary_press(move |host: &mut H, at, _: &mut Tx| menu::open_on_message(host, id, None, at))
}

/// Who sent `message`: "You", or their name and, whole, their address; pressing it opens the
/// bubble whole or brief again. Whole, the buttons that answer it follow.
fn sender<H: ReaderHost>(host: &H, message: &Message, outgoing: bool, unfold: Option<Unfold>, k: &Kit) -> El {
    let id = message.id;
    let whole = unfold == Some(Unfold::Whole);
    let mut line = row().w_full().gap(space::SM).center_y();
    let name = if outgoing { "You" } else { message.from.display_name() };
    let mut who = row()
        .key(format!("reader-bubble-{}-sender", id.0))
        .grow(1.0)
        .min_w(0.0)
        .gap(space::SM)
        .center_y()
        .child(text(name.to_owned()).font(k.ty.ui_medium).color(k.c.text_base).truncate().shrink());
    if whole && let Some(email) = card::shown_email(&message.from) {
        let email = text(email).font(k.ty.small).color(k.c.text_muted).truncate().shrink();
        who = who.child(widgets::selectable(k, email));
    }
    line = line.child(k.interactive(who.on_press(move |host: &mut H| turn(host, id))));
    if whole {
        line = line
            .children(summary::message_button::<H>(host, id, message.from.display_name(), k))
            .children(translation::button::<H>(host, id, message.from.display_name(), k))
            .child(answer::buttons::<H>(host, id, message.from.display_name(), k));
    }
    line
}

/// What `message` says, as far as `unfold` goes and in the `room` its bubble has once that is known,
/// and the files it came with.
fn content<H: ReaderHost>(
    host: &H,
    message: &Message,
    unfold: Option<Unfold>,
    room: Option<f32>,
    scheme: &Scheme,
) -> El {
    let k = &scheme.kit;
    let id = message.id;
    let mut content = col().w_full().gap(space::SM).children(crate::blocking::banner(host, message, scheme));
    if let Some(invited) = host.invitation(id) {
        content = content.child(invitation::card::<H>(id, invited, scheme));
    }
    content = content.children(summary::of_message(host, id, k)).children(translation::line(host, id, k));
    match (translation::shown(host, id), host.reading(id)) {
        // In the person's language, once they asked: all of it, in place of its own words.
        (Some(said), Reading::Read(_) | Reading::Unavailable | Reading::Failed(_)) => {
            content = content.child(translation::view(id, said, host.text_scale(), k));
        }
        (_, Reading::Read(document)) => {
            if document.has_remote_images() && !crate::loads_remote_images(host, id) {
                content = content.child(card::remote_images_withheld::<H>(id, scheme));
            }
            let Some(room) = room else { return content };
            let page = body::shown(host, document, room, k);
            let said = fresh(page);
            if said.is_empty() && !message.has_files() {
                content = content.child(
                    text("No text").key(format!("reader-bubble-{}-empty", id.0)).font(k.ty.small).color(k.c.text_faint),
                );
            } else if !said.is_empty() {
                // Unfolded either way, all it says shows.
                let brief = if unfold.is_none() { said.brief(BRIEF) } else { None };
                let amount = brief.map_or(Amount::Fresh, Amount::Brief);
                content = content.child(body::view(host, id, document, amount, Room::Within(room), scheme));
                if brief.is_some() {
                    content = content.child(show_more::<H>(id, k));
                }
            }
        }
        (_, Reading::Pending) => content = content.child(card::loading(id, scheme)),
        (_, Reading::Unavailable) => content = content.child(card::preview(message, host.text_scale(), scheme)),
        (_, Reading::Failed(why)) => {
            content = content.child(card::download_failed(host, message, why, scheme));
            content = content.child(card::preview(message, host.text_scale(), scheme));
        }
    }
    content.children(files::view(host, message, files::Room::BUBBLE, scheme))
}

/// The button under a long message's first blocks that shows the rest.
fn show_more<H: ReaderHost>(message: MessageId, k: &Kit) -> El {
    Button::new("Show More")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .on_press(move |host: &mut H| host.reader_mut().chat.set_unfold(message, Some(Unfold::More)))
        .build(k)
        .key(format!("reader-bubble-{}-more", message.0))
}

/// When `message` was sent, or goes while it is scheduled, a dot where it is unread or new to the
/// person, whether it is flagged (its files show above), and the chevron that opens it whole or brief again.
fn footer<H: ReaderHost>(host: &H, message: &Message, outgoing: bool, unfold: Option<Unfold>, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let id = message.id;
    let mut line = row().w_full().gap(space::SM).center_y();
    if outgoing {
        line = line.child(el().grow(1.0));
    }
    // Opening the conversation reads it, so the dot says which of it was new as they did.
    let dot = match (message.is_read(), host.reader().is_new(id)) {
        (false, _) => Some("Unread"),
        (true, true) => Some("New"),
        (true, false) => None,
    };
    if let Some(says) = dot {
        line = line.child(widgets::unread_dot(scheme.signal).key(format!("reader-bubble-{}-unread", id.0)).label(says));
    }
    if message.is_flagged() {
        line = line.child(icon(&icons::FLAG_FILLED, 12.0).color(scheme.signal).label("Flagged"));
    }
    // The day it goes heads it, as any bubble's day does.
    let when = match scheduled::time(host, message) {
        Some(at) => scheduled::mark(format!("Scheduled for {}", format::time_of_day(at)), k),
        None => text(format::time_of_day(message.received)).font(k.ty.small).color(k.c.text_muted),
    };
    let when = when.key(format!("reader-bubble-{}-time", id.0));
    line = line.child(when).child(chevron::<H>(id, unfold == Some(Unfold::Whole), k));
    if !outgoing {
        line = line.child(el().grow(1.0));
    }
    line
}

/// The button that opens message `id` whole, or brief again: a chevron turning over between the
/// two, as a message of a thread has.
fn chevron<H: ReaderHost>(id: MessageId, whole: bool, k: &Kit) -> El {
    let glyph = k.glyph.chevron_down;
    let turned = if whole { PI } else { 0.0 };
    IconButton::from_el_with(move |ink| icon(glyph, 14.0).color(ink).rotate(turned))
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label(if whole { "Hide Details" } else { "Show Details" })
        .help(if whole { "Show what it says alone" } else { "Show who it went to, and the buttons that answer it" })
        .on_press(move |host: &mut H| turn(host, id))
        .build(k)
        .key(format!("reader-bubble-{}-turn", id.0))
        .expanded(whole)
}

/// Opens `message`'s bubble whole, or brief again.
pub(crate) fn turn<H: ReaderHost>(host: &mut H, message: MessageId) {
    let chat = &mut host.reader_mut().chat;
    let next = if chat.unfold(message) == Some(Unfold::Whole) { None } else { Some(Unfold::Whole) };
    chat.set_unfold(message, next);
}

/// Return opens the focused bubble whole or brief again, but on a link or a file within it does
/// what that does; ↑ and ↓ go to the bubble above and below.
fn on_key<H: ReaderHost>(host: &mut H, open: MessageId, message: MessageId, key: &KeyEvent, tx: &mut Tx) -> bool {
    let by: isize = match key.key {
        Key::Enter => {
            let own = tx.focused() == Some(self::key(message).as_str());
            if own {
                turn(host, message);
            }
            return own;
        }
        Key::Up => -1,
        Key::Down => 1,
        _ => return false,
    };
    let messages: Vec<MessageId> = chat::rows(host, open).iter().filter_map(|row| row.message()).collect();
    let Some(at) = messages.iter().position(|&m| m == message) else { return false };
    let Some(&next) = at.checked_add_signed(by).and_then(|n| messages.get(n)) else { return true };
    tx.scroll_into_view(self::key(next));
    tx.focus(self::key(next), true);
    true
}

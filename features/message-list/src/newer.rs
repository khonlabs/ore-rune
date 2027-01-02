//! Mail newer than the top of the list, come in on its own from the servers or the disk
//! ([`came`]). Rune holds still the rows the person reads, so such mail lands above them, out of
//! view. At the top of the list, the list stays at its top and the mail shows there. Further down,
//! the mail reaches the person as they chose ([`Reveal`]): a button floats at the foot of the list
//! saying how many messages came and glides up to them ([`button`]), or the list glides up on its
//! own. Neither opens nor chooses anything. Their own mail, such as a reply they sent, moves the
//! list to stay at its top but brings no button and no glide.

use ore_core::newer::Reveal;
use ore_core::{MailStore, MessageId, Timestamp};
use ore_ui::{Scheme, icons, space, surface};
use rune::{El, Haptic, ImpactStrength, Transition, Tx, el, icon, row};
use rune_kit::{Button, ButtonVariant, ControlSize};

use crate::{List, MessageListHost, Shown, list, rows, scroll_key};

/// The button's key.
pub(crate) const BUTTON: &str = "message-newer";

/// How large the button's arrow is.
const GLYPH: f32 = 16.0;

/// Where the person is in the list, as far as mail newer than its top goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Place {
    /// At its top, its first row wholly in view: newer mail shows there as it comes.
    #[default]
    Top,
    /// Further down, with no newer mail come since they left the top or last went up to it.
    Down,
    /// Further down while newer mail came into `list`: the messages dated after `since`, what its
    /// top showed then, are new to the person.
    Behind { list: List, since: Timestamp },
}

/// How far down the list is at its top still, as where it is scrolled rounds, in points.
const ROUNDS: f32 = 1.0;

/// What moves the [`Place`] on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// The list's first row is wholly in view, or isn't.
    AtTop(bool),
    /// Rows dated after `since`, what the top of `list` showed, came on their own. `mail` says
    /// whether any of them is from someone other than the person, and `reveal` how it reaches them.
    Came { list: List, since: Timestamp, mail: bool, reveal: Reveal },
    /// The person pressed the button.
    Pressed,
}

/// What the list does for an [`Event`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// Stays at its top at once, for what came to show there.
    StayAtTop,
    /// Glides up to its top.
    GoUp,
}

/// Moves `place` on by `event`, and says what the list does for it.
pub(crate) fn step(place: &mut Place, event: Event) -> Effect {
    match (*place, event) {
        (_, Event::AtTop(true)) => {
            *place = Place::Top;
            Effect::None
        }
        (Place::Top, Event::AtTop(false)) => {
            *place = Place::Down;
            Effect::None
        }
        (Place::Down | Place::Behind { .. }, Event::AtTop(false)) => Effect::None,
        (Place::Top, Event::Came { .. }) => Effect::StayAtTop,
        (_, Event::Came { mail: false, .. }) => Effect::None,
        (_, Event::Came { reveal: Reveal::Scroll, .. }) => {
            *place = Place::Down;
            Effect::GoUp
        }
        (Place::Behind { list: behind, .. }, Event::Came { list, .. }) if behind == list => Effect::None,
        (_, Event::Came { list, since, reveal: Reveal::Button, .. }) => {
            *place = Place::Behind { list, since };
            Effect::None
        }
        (Place::Behind { .. }, Event::Pressed) => {
            *place = Place::Down;
            Effect::GoUp
        }
        (Place::Top | Place::Down, Event::Pressed) => Effect::None,
    }
}

/// Takes in rows newer than its top that came on their own as the list went from showing `before`
/// to `after`, within one pass of the window that no input caused. Nothing came when another list
/// shows, or a search's results.
pub fn came<H: MessageListHost>(host: &mut H, before: &Shown, after: &Shown, tx: &mut Tx) {
    if before.list != after.list || !matches!(after.list, List::Scope(..)) {
        return;
    }
    let Some(since) = before.top else { return };
    let store = host.store();
    let newer = newer_rows(store, &after.rows, since);
    if newer.is_empty() {
        return;
    }
    let mail = new_messages(store, &after.rows, newer, since) > 0;
    let event = Event::Came { list: after.list, since, mail, reveal: host.newer_mail() };
    let effect = step(&mut host.message_list_mut().place, event);
    follow(host, effect, tx);
}

/// The list is scrolled `down` from its top: at it while its first row is wholly in view. True when
/// the [`button`] goes for it.
pub(crate) fn scrolled<H: MessageListHost>(host: &mut H, down: f32) -> bool {
    let place = &mut host.message_list_mut().place;
    let behind = matches!(place, Place::Behind { .. });
    let _none = step(place, Event::AtTop(down <= ROUNDS));
    behind && !matches!(place, Place::Behind { .. })
}

/// The button floating at the foot of the list while mail newer than its top waits above the rows
/// the person reads, saying how many of its messages are from others: it glides up to them.
/// None otherwise.
pub(crate) fn button<H: MessageListHost>(host: &H, scheme: &Scheme) -> Option<El> {
    let Place::Behind { list: behind, since } = host.message_list().place else { return None };
    if behind != list(host) {
        return None;
    }
    let rows = rows(host);
    let store = host.store();
    let count = new_messages(store, &rows, newer_rows(store, &rows, since), since);
    if count == 0 {
        return None;
    }
    let k = &scheme.kit;
    let says = if count == 1 { "1 New Message".to_owned() } else { format!("{count} New Messages") };
    let pressable = Button::new(says)
        .variant(ButtonVariant::Ghost)
        .control_size(ControlSize::Regular)
        .leading(icon(&icons::NEWER, GLYPH).color(k.c.icon_base))
        .help("Go up to the newest mail")
        .on_press(|host: &mut H, tx: &mut Tx| {
            let effect = step(&mut host.message_list_mut().place, Event::Pressed);
            follow(host, effect, tx);
            tx.haptic(Haptic::Impact(ImpactStrength::Light));
        })
        .build(k)
        .key(BUTTON)
        .radius(surface::cluster_radius(k) - space::XS);
    // On glass, as the reader's floating bar is: lifted off the rows that pass under it.
    let glass = row().px(space::XS).center_y().child(pressable);
    let bar = surface::glass(k, glass, surface::CLUSTER, surface::cluster_radius(k));
    // Centred over the foot of the list; what it doesn't cover still scrolls and takes presses.
    let beside = || el().grow(1.0).a11y_hidden();
    let foot = row()
        .key("message-newer-foot")
        .pin(Some(space::MD), None, Some(space::MD), Some(space::MD))
        .transition(Transition::offset(0.0, space::MD).combined(Transition::opacity()));
    Some(foot.child(beside()).child(bar).child(beside()))
}

/// Has the list do `effect`.
fn follow<H: MessageListHost>(host: &H, effect: Effect, tx: &mut Tx) {
    match effect {
        Effect::None => {}
        Effect::StayAtTop => tx.scroll_to_y(scroll_key(host), 0.0),
        Effect::GoUp => tx.scroll_to(scroll_key(host), 0.0, 0.0),
    }
}

/// When the row `row` stands for was last added to, by its newest message.
pub(crate) fn dated(store: &MailStore, row: MessageId) -> Option<Timestamp> {
    store.message(row).map(|message| message.received)
}

/// The rows at the head of `rows`, newest first, dated after `since`.
fn newer_rows(store: &MailStore, rows: &[MessageId], since: Timestamp) -> Vec<MessageId> {
    rows.iter().copied().take_while(|row| dated(store, *row).is_some_and(|at| at > since)).collect()
}

/// How many of the messages `newer` stand for in `rows` came after `since` from someone other than
/// the person.
fn new_messages(store: &MailStore, rows: &ore_core::Gathering, newer: Vec<MessageId>, since: Timestamp) -> usize {
    rows.stood_for(store, newer)
        .into_iter()
        .filter_map(|id| store.message(id))
        .filter(|message| message.received > since)
        .filter(|message| store.account(message.account).is_none_or(|account| !account.owns(&message.from.email)))
        .count()
}

#[cfg(test)]
mod tests;

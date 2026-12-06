//! The Outbox: the messages sent whose tries failed. While any waits, a button at the sidebar's
//! foot says how many: warning when one waits for the person ("1 Unsent Message"), quiet when they
//! only wait for their next try ("1 Message Waiting to Send"). It opens their list, each saying
//! why it hasn't gone and offering what can be done with it: send it again or try now, change it,
//! throw it away, or look in Sent for one that may have arrived after all.
//!
//! What the Outbox shows is one state machine, [`Outbox`]; what its buttons do goes through
//! [`OutboxHost`]. The app tells it when the outbox changed with [`refresh`].

#![forbid(unsafe_code)]

mod list;
mod question;
mod state;

use ore_core::{AccountId, MailStore, OutboxId, Phase, Queued};
use ore_ui::{Scheme, icons};
use rune::{El, icon, text};
use rune_kit::{Button, ButtonVariant, Placement, Popover};

pub use state::{Effect, Event, Outbox, Question, step};

/// The list's width, in points: room for a row's four buttons in one line.
const LIST_WIDTH: f32 = 380.0;

/// What the Outbox needs from the app that embeds it.
pub trait OutboxHost: 'static {
    fn store(&self) -> &MailStore;
    fn outbox(&self) -> &Outbox;
    fn outbox_mut(&mut self) -> &mut Outbox;
    /// Sends message `id` again now: Send Again, Try Now.
    fn send_now(&mut self, id: OutboxId);
    /// Takes message `id` out of the outbox, back to Drafts, and opens it to be changed.
    fn edit_unsent(&mut self, id: OutboxId);
    /// Throws message `id` away.
    fn discard_unsent(&mut self, id: OutboxId);
    /// Shows `account`'s Sent, where a message that may have arrived would be.
    fn show_sent(&mut self, account: AccountId);
}

/// The messages the Outbox lists, those a try failed for: first those that wait for the person,
/// then those still being tried, each in the order they were sent.
pub fn waiting(store: &MailStore) -> Vec<&Queued> {
    let (unsent, trying): (Vec<&Queued>, Vec<&Queued>) =
        store.outbox().filter(|queued| queued.phase.has_failed()).partition(|queued| is_unsent(queued));
    unsent.into_iter().chain(trying).collect()
}

/// What waits, as the button's name: "2 Unsent Messages", "1 Message Waiting to Send", or both.
pub fn title(waiting: &[&Queued]) -> String {
    counts(waiting).join(", ")
}

/// What waits, most pressing first: the messages waiting for the person, then those still tried.
fn counts(waiting: &[&Queued]) -> Vec<String> {
    let unsent = waiting.iter().filter(|queued| is_unsent(queued)).count();
    let trying = waiting.len() - unsent;
    let kinds = [
        (unsent, "1 Unsent Message", "Unsent Messages"),
        (trying, "1 Message Waiting to Send", "Messages Waiting to Send"),
    ];
    kinds
        .into_iter()
        .filter(|&(count, ..)| count > 0)
        .map(|(count, one, many)| if count == 1 { one.to_owned() } else { format!("{count} {many}") })
        .collect()
}

/// The button at the sidebar's foot while any message waits, and the list it opens laid in
/// `layer`. None while nothing waits.
pub fn view<H: OutboxHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El> {
    let k = &scheme.kit;
    let waiting = waiting(host.store());
    if waiting.is_empty() {
        return None;
    }
    let open = host.outbox().is_open();
    let needs_person = waiting.iter().any(|queued| is_unsent(queued));
    let (glyph, tint, help) = if needs_person {
        (&icons::WARNING, k.c.warning.icon, "Messages that couldn’t be sent")
    } else {
        (&icons::CLOCK, k.c.icon_muted, "Messages waiting to be sent")
    };
    // The sidebar has room for the most pressing count; the button's name, and the list, say all.
    let shown = counts(&waiting).swap_remove(0);
    let button = Button::new(title(&waiting))
        .variant(ButtonVariant::GhostMuted)
        .leading(icon(glyph, 16.0).color(tint))
        // The label takes the room left, so the button reads from its start as a sidebar row does.
        .label_with(move |font, ink| text(shown).font(font).color(ink).truncate().grow(1.0).min_w(0.0))
        .help(help)
        .expanded(open)
        .on_press(|host: &mut H| act(host, Event::Toggle))
        .build(k)
        .key("outbox-button")
        .grow(1.0)
        .min_w(0.0);
    let popover = Popover::new("outbox")
        .trigger(button)
        .title("Outbox")
        .open(open)
        .placement(Placement::RightEnd)
        .width(LIST_WIDTH)
        .padding(0.0)
        .child(list::view(host, &waiting, k))
        .on_close(|host: &mut H| act(host, Event::Dismiss));
    Some(popover.build(k, layer).w_full())
}

/// The question over the list, while one is asked.
pub fn overlays<H: OutboxHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    if let Outbox::Asking(asked) = *host.outbox() {
        question::view::<H>(host.store(), asked, &scheme.kit, layer);
    }
}

/// Tells the Outbox the outbox changed: its list closes once nothing waits, and a question about
/// a message gone meanwhile closes.
pub fn refresh<H: OutboxHost>(host: &mut H) {
    let waiting: Vec<OutboxId> = waiting(host.store()).iter().map(|queued| queued.id).collect();
    step(host.outbox_mut(), Event::Waiting(&waiting));
}

/// Moves the Outbox on by `event`, does what that asks, and catches up with what it changed.
pub(crate) fn act<H: OutboxHost>(host: &mut H, event: Event<'_>) {
    match step(host.outbox_mut(), event) {
        Effect::None => {}
        Effect::SendAgain(id) => host.send_now(id),
        Effect::Discard(id) => host.discard_unsent(id),
    }
    refresh(host);
}

/// Whether `queued` waits for the person, nothing trying it again on its own.
fn is_unsent(queued: &Queued) -> bool {
    matches!(queued.phase, Phase::Unsent { .. })
}

#[cfg(test)]
mod tests;

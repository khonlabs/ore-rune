//! The Outbox: the messages sent whose tries failed, the drafts their servers refused to keep, and
//! the messages scheduled to be sent later. While any waits, a button at the sidebar's foot says
//! how many: warning when one waits for the person ("1 Unsent Message", "1 Draft Not Saved"), quiet
//! when they only wait for their next try or their time ("1 Message Waiting to Send", "1 Scheduled
//! Message"). It opens their list, each saying why it hasn't gone, or when it goes, and offering
//! what can be done with it: send it again, try now or send it now, change or open it, throw it
//! away, or, for one that may have arrived after all, look in Sent, or say that it did where its
//! server keeps no copy to look for.
//!
//! What the Outbox shows is one state machine, [`Outbox`]; what its buttons do goes through
//! [`OutboxHost`]. The app tells it when the outbox or the drafts changed with [`refresh`].

#![forbid(unsafe_code)]

mod list;
mod question;
mod state;

use ore_core::{AccountId, Earlier, MailStore, MessageId, OutboxId, Phase, Queued, RefusedDraft};
use ore_ui::{Scheme, icons};
use rune::{Color, El, Icon, icon, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Placement, Popover};

pub use state::{Effect, Event, Listed, Outbox, Question, step};

/// The list's width, in points: room for a row's four buttons in one line.
const LIST_WIDTH: f32 = 380.0;

/// What the Outbox needs from the app that embeds it.
pub trait OutboxHost: 'static {
    fn store(&self) -> &MailStore;
    fn outbox(&self) -> &Outbox;
    fn outbox_mut(&mut self) -> &mut Outbox;
    /// Sends message `id` now: Send Again, Try Now, or Send Now for one scheduled.
    fn send_now(&mut self, id: OutboxId);
    /// Takes message `id`, unsent or scheduled, out of the outbox, back to Drafts, and opens it to
    /// be changed.
    fn edit_unsent(&mut self, id: OutboxId);
    /// Throws message `id`, unsent or scheduled, away.
    fn discard_unsent(&mut self, id: OutboxId);
    /// Files message `id`, which its server never said it took, in Sent: the person says it arrived.
    fn mark_sent(&mut self, id: OutboxId);
    /// Shows `account`'s Sent, where a message that may have arrived would be.
    fn show_sent(&mut self, account: AccountId);
    /// Opens the draft filed as `message`, which its server refused to keep, to be changed.
    fn open_unsaved(&mut self, message: MessageId);
    /// Throws away the draft filed as `message`, which its server refused to keep.
    fn discard_unsaved(&mut self, message: MessageId);
}

/// One thing the Outbox lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entry<'a> {
    /// A message whose tries failed.
    Message(&'a Queued),
    /// A draft its server refused to keep.
    Draft(RefusedDraft<'a>),
}

impl Entry<'_> {
    /// What it is known by.
    pub fn listed(&self) -> Listed {
        match self {
            Self::Message(queued) => Listed::Message(queued.id),
            Self::Draft(refused) => Listed::Draft(refused.message),
        }
    }

    /// Whether the person can act on it now: a message isn't on its way as they do.
    fn is_open_to_change(&self) -> bool {
        match self {
            Self::Message(queued) => queued.phase.takes_requests(),
            Self::Draft(_) => true,
        }
    }

    fn kind(&self) -> Kind {
        match self {
            Self::Message(queued) => match queued.phase {
                Phase::Unsent { maybe_sent: false, .. } => Kind::Unsent,
                Phase::Unsent { maybe_sent: true, .. } => Kind::Doubtful,
                Phase::Scheduled { .. } => Kind::Scheduled,
                Phase::Settling { .. }
                | Phase::Preparing { earlier: Earlier::Untold(_), .. }
                | Phase::Retrying { earlier: Earlier::Untold(_), .. } => Kind::Checking,
                Phase::Held { .. } | Phase::Preparing { .. } | Phase::Sending { .. } | Phase::Retrying { .. } => {
                    Kind::Trying
                }
            },
            Self::Draft(_) => Kind::Unsaved,
        }
    }
}

/// The kinds of what the Outbox lists, most pressing first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    /// A message not sent, nothing trying it again until the person asks.
    Unsent,
    /// A message that may have gone, which Ore can't find out: the person says what becomes of it.
    Doubtful,
    /// A draft its server refused, kept here until the person opens or discards it.
    Unsaved,
    /// A message that may have gone, as Ore finds out.
    Checking,
    /// A message Ore tries again on its own.
    Trying,
    /// A message waiting for the time the person chose for it.
    Scheduled,
}

impl Kind {
    /// How the button shows it, as the most pressing there is.
    fn look(self, k: &Kit) -> Look {
        let (glyph, tint, help) = match self {
            Self::Unsent => (&icons::WARNING, k.c.warning.icon, "Messages that couldn’t be sent"),
            Self::Doubtful => (&icons::WARNING, k.c.warning.icon, "Messages that may not have been sent"),
            Self::Unsaved => (&icons::WARNING, k.c.warning.icon, "Drafts that couldn’t be saved on the server"),
            Self::Checking => (&icons::CLOCK, k.c.icon_muted, "Messages that may have been sent, being checked"),
            Self::Trying => (&icons::CLOCK, k.c.icon_muted, "Messages waiting to be sent"),
            Self::Scheduled => (&icons::CLOCK, k.c.icon_muted, "Messages scheduled to be sent later"),
        };
        Look { glyph, tint, help }
    }

    /// One of it, and the name of more than one, as the button counts them.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Self::Unsent => ("1 Unsent Message", "Unsent Messages"),
            Self::Doubtful => ("1 Message to Check", "Messages to Check"),
            Self::Unsaved => ("1 Draft Not Saved", "Drafts Not Saved"),
            Self::Checking => ("1 Message Being Checked", "Messages Being Checked"),
            Self::Trying => ("1 Message Waiting to Send", "Messages Waiting to Send"),
            Self::Scheduled => ("1 Scheduled Message", "Scheduled Messages"),
        }
    }
}

/// The button's glyph, in `tint`, and what it says it leads to.
struct Look {
    glyph: &'static Icon,
    tint: Color,
    help: &'static str,
}

/// What the Outbox lists, most pressing first: the messages waiting for the person, those not sent
/// before those that may have been, the drafts their servers refused (newest first), the messages
/// Ore checks, those still being tried, then those scheduled, the soonest first; the rest of the
/// messages in the order they were sent.
pub fn waiting(store: &MailStore) -> Vec<Entry<'_>> {
    let mut entries: Vec<Entry<'_>> = store
        .outbox()
        .filter(|queued| queued.phase.has_failed() || matches!(queued.phase, Phase::Scheduled { .. }))
        .map(Entry::Message)
        .chain(store.refused_drafts().into_iter().map(Entry::Draft))
        .collect();
    // Stable: what shares a kind keeps the order it came in, a scheduled message by its time.
    entries.sort_by_key(|entry| match entry {
        Entry::Message(Queued { phase: Phase::Scheduled { at }, .. }) => (entry.kind(), Some(*at)),
        _ => (entry.kind(), None),
    });
    entries
}

/// What waits, as the button's name: "2 Unsent Messages", "1 Message to Check", "1 Draft Not Saved",
/// "1 Message Being Checked", "1 Message Waiting to Send", "1 Scheduled Message", or those there are,
/// together.
pub fn title(waiting: &[Entry<'_>]) -> String {
    counts(waiting).join(", ")
}

/// What waits, most pressing first.
fn counts(waiting: &[Entry<'_>]) -> Vec<String> {
    [Kind::Unsent, Kind::Doubtful, Kind::Unsaved, Kind::Checking, Kind::Trying, Kind::Scheduled]
        .into_iter()
        .map(|kind| (kind, waiting.iter().filter(|entry| entry.kind() == kind).count()))
        .filter(|&(_, count)| count > 0)
        .map(|(kind, count)| match kind.names() {
            (one, _) if count == 1 => one.to_owned(),
            (_, many) => format!("{count} {many}"),
        })
        .collect()
}

/// The button at the sidebar's foot while anything waits, and the list it opens laid in
/// `layer`. None while nothing waits.
pub fn view<H: OutboxHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El> {
    let k = &scheme.kit;
    let waiting = waiting(host.store());
    if waiting.is_empty() {
        return None;
    }
    let open = host.outbox().is_open();
    // The list goes most pressing first.
    let Look { glyph, tint, help } = waiting.first().map_or(Kind::Scheduled, Entry::kind).look(k);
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

/// What stands in for the button where the sidebar isn't there to have it, while a message is late or a
/// message or a draft waits for the person: what is scheduled can wait to be looked up. `on_press` brings
/// them to the list.
pub fn stand_in<H: OutboxHost>(host: &H, k: &Kit, on_press: impl Fn(&mut H) + 'static) -> Option<El> {
    let waiting = waiting(host.store());
    let kind = waiting.first().map(Entry::kind).filter(|kind| *kind != Kind::Scheduled)?;
    let Look { glyph, tint, .. } = kind.look(k);
    let button = IconButton::from_el(icon(glyph, 16.0).color(tint))
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Regular)
        .label(title(&waiting))
        .help(title(&waiting))
        .on_press(on_press);
    Some(button.build(k).key("outbox-stand-in"))
}

/// Opens the list, where anything waits: the person is brought to it from elsewhere.
pub fn open<H: OutboxHost>(host: &mut H) {
    act(host, Event::Show);
}

/// The question over the list, while one is asked.
pub fn overlays<H: OutboxHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    if let Outbox::Asking(asked) = *host.outbox() {
        question::view::<H>(host.store(), asked, &scheme.kit, layer);
    }
}

/// Catches the Outbox up with what waits now, as the outbox or the drafts may have changed: its
/// list closes once nothing waits, and a question about something gone meanwhile, or on its way
/// again, closes. Whether that changed what it shows.
pub fn refresh<H: OutboxHost>(host: &mut H) -> bool {
    let entries = waiting(host.store());
    let any = !entries.is_empty();
    let open_to_change: Vec<Listed> =
        entries.iter().filter(|entry| entry.is_open_to_change()).map(Entry::listed).collect();
    let before = *host.outbox();
    step(host.outbox_mut(), Event::Waiting { any, open_to_change: &open_to_change });
    *host.outbox() != before
}

/// Moves the Outbox on by `event`, does what that asks, and catches up with what it changed.
pub(crate) fn act<H: OutboxHost>(host: &mut H, event: Event<'_>) {
    match step(host.outbox_mut(), event) {
        Effect::None => {}
        Effect::SendAgain(id) => host.send_now(id),
        Effect::Discard(Listed::Message(id)) => host.discard_unsent(id),
        Effect::Discard(Listed::Draft(message)) => host.discard_unsaved(message),
    }
    refresh(host);
}

#[cfg(test)]
mod tests;

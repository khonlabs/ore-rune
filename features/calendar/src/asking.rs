//! What the calendar asks before it changes an event, one question at a time: which of a repeating
//! event's events a change reaches, then whether to email the guests about it. An event of one
//! that no guest would hear of changes at once, asking nothing. Edits saved from the editor, a
//! deletion and an answer to an invitation all go this way.
//!
//! The questions are a state machine ([`Asking`], [`step`]): each answer either asks the next one
//! or settles the change, which [`step`] gives back for the host to make.

use ore_calendar::draft::{Draft, Save};
use ore_calendar::event::{Event as CalendarEvent, EventId, Response, Series};
use ore_calendar::intent::{CalendarIntent, Scope};
use ore_calendar::layout::days_of;
use ore_calendar::time::{EventTime, Window};
use ore_ui::{Scheme, space};
use rune::{El, row};
use rune_kit::{Button, ButtonVariant, Dialog};

use crate::CalendarHost;

/// The questions' key; each dialog and its buttons are keyed under it (`calendar-asking-scope`,
/// `calendar-asking-all`).
pub(crate) const KEY: &str = "calendar-asking";

/// A change to an event the person asked for, waiting for what it reaches and who hears of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Pending {
    Delete(EventId),
    /// Answers the invitation to the event.
    Respond(EventId, Response),
    /// Saves an event edited in the editor: adds it, changes it, or moves it to another calendar.
    Save(Save),
}

impl Pending {
    /// The scopes the person chooses from, in the order the question offers them: an answer goes
    /// to one event or to the whole series, as Google Calendar answers; a change to how a series
    /// repeats reaches this event and those after it, or all of them; a series moves whole, which
    /// is asked all the same, as the person opened one event of it; and a new event is one of its
    /// own.
    fn scopes(&self) -> &'static [Scope] {
        const EVERY: &[Scope] = &[Scope::ThisEvent, Scope::ThisAndFollowing, Scope::AllEvents];
        match self {
            Self::Delete(_) => EVERY,
            Self::Respond(..) => &[Scope::ThisEvent, Scope::AllEvents],
            Self::Save(Save::Update { changes, .. }) if changes.recurrence.is_some() => {
                &[Scope::ThisAndFollowing, Scope::AllEvents]
            }
            Self::Save(Save::Update { .. }) => EVERY,
            Self::Save(Save::Create(_) | Save::Move { .. }) => &[Scope::AllEvents],
        }
    }

    /// What the person is asked about the series.
    fn scope_question(&self) -> &'static str {
        match self {
            Self::Delete(_) => "Delete this event only, or every event in the series?",
            Self::Respond(..) => "Answer for this event only, or for every event in the series?",
            Self::Save(Save::Move { .. }) => "Move every event in the series to the other calendar?",
            Self::Save(_) => "Change this event only, or every event in the series?",
        }
    }

    /// What the person is asked about emailing the guests: nothing about an answer, which goes to
    /// the organizer whatever is said.
    fn notify_question(&self) -> Option<&'static str> {
        match self {
            Self::Delete(_) => Some("Email the guests that the event is cancelled?"),
            Self::Respond(..) => None,
            Self::Save(Save::Create(_)) => Some("Send invitations to the guests?"),
            Self::Save(Save::Update { .. } | Save::Move { .. }) => Some("Email the guests about this change?"),
        }
    }

    /// The change, reaching `scope` and emailing the guests when `notify`.
    fn intent(self, scope: Scope, notify: bool) -> CalendarIntent {
        match self {
            Self::Delete(occurrence) => CalendarIntent::Delete { occurrence, scope, notify },
            Self::Respond(occurrence, response) => {
                let target = match scope {
                    Scope::AllEvents => occurrence.whole(),
                    Scope::ThisEvent | Scope::ThisAndFollowing => occurrence,
                };
                CalendarIntent::Respond { target, response, comment: None }
            }
            Self::Save(Save::Create(event)) => CalendarIntent::Create { event, notify },
            Self::Save(Save::Update { occurrence, changes }) => {
                CalendarIntent::Update { occurrence, scope, changes: *changes, notify }
            }
            Self::Save(Save::Move { occurrence, to, changes }) => {
                CalendarIntent::Move { occurrence, to, changes: *changes, notify }
            }
        }
    }
}

/// What the calendar is asking about a change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Asking {
    /// Nothing waits.
    #[default]
    Nothing,
    /// Which of the series' events `pending` reaches; whether to email the guests after, when
    /// `then_notify`.
    Scope { pending: Pending, then_notify: bool },
    /// Whether to email the guests about `pending`, reaching `scope`.
    Notify { pending: Pending, scope: Scope },
}

/// What the person did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// Asked for `pending` to an event that `repeats`, one of a series, and has `guests` they
    /// organize it for, who could be emailed about it.
    Start { pending: Pending, repeats: bool, guests: bool },
    /// Chose which of the series' events it reaches.
    Scope(Scope),
    /// Chose whether to email the guests.
    Notify(bool),
    /// Let the change go.
    Cancel,
}

impl Event {
    /// Asked to save `draft`: an occurrence of a series asks which of its events the edit reaches,
    /// and guests who would hear of it whether to email them.
    pub(crate) fn saving(draft: Draft) -> Self {
        let (repeats, guests) = (draft.changes_a_series(), draft.concerns_guests());
        Self::Start { pending: Pending::Save(draft.save()), repeats, guests }
    }
}

/// Moves `asking` on by `event`. Gives the change once nothing is left to ask: none while
/// something is, or when the person let it go. A new change asked for replaces one waiting.
pub(crate) fn step(asking: &mut Asking, event: Event) -> Option<CalendarIntent> {
    match (std::mem::take(asking), event) {
        (_, Event::Start { pending, repeats, guests }) => {
            let then_notify = guests && pending.notify_question().is_some();
            if repeats {
                *asking = Asking::Scope { pending, then_notify };
                None
            } else if then_notify {
                // A single event is changed whole, whatever the scope.
                *asking = Asking::Notify { pending, scope: Scope::AllEvents };
                None
            } else {
                Some(pending.intent(Scope::AllEvents, false))
            }
        }
        (Asking::Scope { pending, then_notify }, Event::Scope(scope)) if pending.scopes().contains(&scope) => {
            if then_notify {
                *asking = Asking::Notify { pending, scope };
                None
            } else {
                Some(pending.intent(scope, false))
            }
        }
        (Asking::Notify { pending, scope }, Event::Notify(notify)) => Some(pending.intent(scope, notify)),
        (_, Event::Cancel) => None,
        // An answer to a question not asked, as a press that came late: what waits stays.
        (waiting, Event::Scope(_) | Event::Notify(_)) => {
            *asking = waiting;
            None
        }
    }
}

/// Moves the calendar's questions on by `event`, and makes the change once it is settled: an event
/// added is picked where the page shows it, a deleted one no longer is, one changed stays picked
/// with its details as they were, and the editor closes on the event it saved or deleted. A change
/// refused leaves both as they were: the editor keeps what was written in it, as the person is told
/// why, say the event was deleted elsewhere meanwhile.
pub(crate) fn act<H: CalendarHost>(host: &mut H, event: Event) {
    let half = host.calendar_half_mut();
    let Some(intent) = step(&mut half.asking, event) else { return };
    let deletes = matches!(intent, CalendarIntent::Delete { .. });
    let added = match &intent {
        CalendarIntent::Create { event, .. } => {
            let (first, _) = days_of(&event.time, half.zone());
            half.browsing().page().contains(first).then(|| first_occurrence(event))
        }
        _ => None,
    };
    let closes_editor = half.editor.is_done_by(&intent);
    let held = Held::by(host, &intent);
    if !host.change_calendars(intent) {
        return;
    }
    if let Some(held) = held {
        held.pick_again(host);
    }
    let half = host.calendar_half_mut();
    if deletes || added.is_some() {
        half.browsing_mut().pick(added);
    }
    if closes_editor {
        half.editor.done();
    }
}

/// The event picked as a change to it is made, by what tells it after. A series moved in time names
/// its instances by their new starts, one split in two gives those that follow to another series,
/// and an event on another calendar is that calendar's: the event the person has in hand goes on
/// under another id.
struct Held {
    event: EventId,
    title: String,
    time: EventTime,
    details: bool,
}

impl Held {
    /// The event `intent` changes, as it will be after, when it is the one picked.
    fn by<H: CalendarHost>(host: &H, intent: &CalendarIntent) -> Option<Self> {
        let (occurrence, calendar, changes) = match intent {
            CalendarIntent::Update { occurrence, changes, .. } => (occurrence, occurrence.calendar, changes),
            CalendarIntent::Move { occurrence, to, changes, .. } => (occurrence, *to, changes),
            _ => return None,
        };
        let browsing = host.calendar_half().browsing();
        let picked = browsing.picked().filter(|&picked| picked == occurrence)?;
        let was = host.calendars().occurrence(picked)?;
        Some(Self {
            event: EventId { calendar, ..picked.clone() },
            title: changes.title.clone().unwrap_or_else(|| was.event.title.clone()),
            time: changes.time.clone().unwrap_or(was.time),
            details: browsing.details().is_some(),
        })
    }

    /// Picks it again where the change let it go: the same event at its time, else the one its
    /// title and time tell.
    fn pick_again<H: CalendarHost>(self, host: &mut H) {
        let half = host.calendar_half();
        if half.browsing().picked().is_some() {
            return;
        }
        let zone = half.zone();
        let (first, last) = days_of(&self.time, zone);
        let there = host.calendars().occurrences(Window::days(first, last, zone), zone).into_iter();
        let same = there.filter(|occurrence| {
            let event = &occurrence.event;
            event.calendar == self.event.calendar && event.title == self.title && occurrence.time == self.time
        });
        let Some(id) = same.map(|occurrence| occurrence.id()).min_by_key(|id| id.event != self.event.event) else {
            return;
        };
        let browsing = host.calendar_half_mut().browsing_mut();
        if self.details {
            browsing.open(id);
        } else {
            browsing.pick(Some(id));
        }
    }
}

/// Lets go of the question about deleting an event, or answering its invitation, once the event is
/// gone, as its menu and its details go: nothing is left to do. One about what was written in the
/// editor stays, for saving to say that the event is gone.
pub(crate) fn follow<H: CalendarHost>(host: &mut H) {
    let gone = match &host.calendar_half().asking {
        Asking::Scope { pending, .. } | Asking::Notify { pending, .. } => match pending {
            Pending::Delete(id) | Pending::Respond(id, _) => host.calendars().occurrence(id).is_none(),
            Pending::Save(_) => false,
        },
        Asking::Nothing => false,
    };
    if gone {
        host.calendar_half_mut().asking = Asking::Nothing;
    }
}

/// The first time a new `event` happens: the event itself, or a series' first instance.
pub(crate) fn first_occurrence(event: &CalendarEvent) -> EventId {
    let repeats = matches!(event.series, Series::Recurring(_));
    EventId { instance: repeats.then(|| event.time.instance_start()), ..event.id() }
}

/// The question waiting, as a dialog over the window.
pub(crate) fn dialog<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) {
    match &host.calendar_half().asking {
        Asking::Nothing => {}
        Asking::Scope { pending, .. } => scope_dialog::<H>(pending, scheme, layer),
        Asking::Notify { pending, .. } => notify_dialog::<H>(pending, scheme, layer),
    }
}

/// Which events a change reaches. It goes no further than asked: Cancel is the default.
fn scope_dialog<H: CalendarHost>(pending: &Pending, scheme: &Scheme, layer: &mut Vec<El>) {
    let k = &scheme.kit;
    let mut footer = row().gap(space::SM);
    for &scope in pending.scopes() {
        let (label, name) = match scope {
            Scope::ThisEvent => ("This Event", "this"),
            Scope::ThisAndFollowing => ("This and Following Events", "following"),
            Scope::AllEvents => ("All Events", "all"),
        };
        let button = Button::new(label)
            .variant(ButtonVariant::Neutral)
            .on_press(move |host: &mut H| act(host, Event::Scope(scope)))
            .build(k)
            .key(format!("{KEY}-{name}"));
        footer = footer.child(button);
    }
    let cancel = cancel::<H>(scheme, ButtonVariant::Submit).default_button().autofocus();
    Dialog::new(format!("{KEY}-scope"), pending.scope_question())
        .description("This is a repeating event.")
        .footer(footer.child(cancel))
        .fit()
        .open(true)
        .on_close(|host: &mut H| act(host, Event::Cancel))
        .build(k, layer);
}

/// Whether to email the guests about a change, which they see in their calendars either way.
/// Telling them is the default, as in Google Calendar.
fn notify_dialog<H: CalendarHost>(pending: &Pending, scheme: &Scheme, layer: &mut Vec<El>) {
    let Some(title) = pending.notify_question() else { return };
    let k = &scheme.kit;
    let dont = Button::new("Don’t Send")
        .variant(ButtonVariant::Neutral)
        .on_press(|host: &mut H| act(host, Event::Notify(false)))
        .build(k)
        .key(format!("{KEY}-dont-send"));
    let send = Button::new("Send")
        .variant(ButtonVariant::Submit)
        .on_press(|host: &mut H| act(host, Event::Notify(true)))
        .build(k)
        .key(format!("{KEY}-send"))
        .default_button()
        .autofocus();
    let footer = row().gap(space::SM).child(cancel::<H>(scheme, ButtonVariant::Neutral)).child(dont).child(send);
    Dialog::new(format!("{KEY}-notify"), title)
        .description("Guests see the change in their calendars either way; an email tells them about it.")
        .footer(footer)
        .fit()
        .open(true)
        .on_close(|host: &mut H| act(host, Event::Cancel))
        .build(k, layer);
}

/// The button that lets the change go.
fn cancel<H: CalendarHost>(scheme: &Scheme, variant: ButtonVariant) -> El {
    Button::new("Cancel")
        .variant(variant)
        .on_press(|host: &mut H| act(host, Event::Cancel))
        .build(&scheme.kit)
        .key(format!("{KEY}-cancel"))
}

#[cfg(test)]
mod tests;

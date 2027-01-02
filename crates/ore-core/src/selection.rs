//! The messages the person has chosen in the list: none, one (the reader opens it) or several,
//! to act on together. Choosing follows the conventions of the system's lists: a click chooses a
//! row on its own, ⌘-click adds a row or takes it out, ⇧-click and ⇧↑/⇧↓ run from the row last
//! chosen to another, and ⌘A takes every row. Escape lets go of what is chosen, and the list
//! keeps its place: ↓ and ↑ go on from where the person was ([`Selection::Closed`]).
//!
//! When rows leave the list, what is chosen follows it ([`Event::Changed`], [`Event::Relisted`]),
//! and opens another message, which reads it, only where the person was done with the one open:
//! never for what happens to it without them, nor once they act on rows they checked, as Gmail has
//! it. A message the list no longer shows stays open while they read it, as one searched for by
//! `is:unread` does once read, and ↓ and ↑ go on from where its row was ([`Rows`]).
//!
//! Gmail checks rows without opening them: x checks the row the keyboard is on, as a press on a
//! row's face does, j and k move it among checked rows that stay checked ([`Event::Check`],
//! [`Event::Cursor`]), and * with a letter picks a kind of row ([`Event::Pick`]).
//!
//! [`step`] reads each [`Event`] against the rows the list shows, in their order, and says what
//! the reader does about the outcome ([`Effect`]).

use std::collections::{BTreeSet, HashSet};
use std::ops::Deref;
use std::sync::Arc;

use crate::MessageId;

/// What is chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    #[default]
    None,
    /// Nothing, since the person closed this message, or let go of the run ⇧ last drew to it: ↓
    /// and ↑ go on from it, as they would were it still open.
    Closed(MessageId),
    /// One message, open in the reader.
    One(MessageId),
    /// Several to act on together, none open: two or more chosen by pointer or ⇧, or one or more
    /// checked by Gmail's keys.
    Several(Several),
}

/// Chosen messages that none is open of, and the run ⇧ draws among them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Several {
    /// Two or more, when chosen by pointer or ⇧ (one left by ⌘ is open on its own); one or more,
    /// when checked ([`Event::Check`], [`Event::Pick`]) or when the list changed under them. They may
    /// be all the mail there is, so they are shared, and known at a glance for the same.
    messages: Arc<BTreeSet<MessageId>>,
    /// Where a run starts: the row last chosen on its own or with ⌘, whether it is still chosen
    /// or ⌘ took it out.
    anchor: MessageId,
    /// The row the keyboard is on: where the run ⇧ last drew ends, or where j and k moved to
    /// ([`Event::Cursor`]), checked or not.
    focus: MessageId,
}

/// Messages the pointer carries out of the list, for whatever takes mail let go on it: what a
/// drag begun on a row holds ([`Selection::carried`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Carried(pub Vec<MessageId>);

/// The rows the list shows, in their order, as what is chosen is read against them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rows {
    rows: Vec<MessageId>,
    /// Where the row of the open or closed message would lie, while it is here but the list doesn't
    /// show it: how many rows lie above.
    gap: Option<usize>,
}

impl Rows {
    /// `rows`, and the open or closed message's place among them where they don't hold it: `gap` of
    /// them lie above it.
    pub fn new(rows: Vec<MessageId>, gap: Option<usize>) -> Self {
        let gap = gap.map(|gap| gap.min(rows.len()));
        Self { rows, gap }
    }

    /// The rows above `message` and those below it, in their order: from its row, or, for the open
    /// or closed message the list doesn't show, from where its row would lie. None where it has no
    /// place among them.
    pub fn around(&self, message: MessageId) -> Option<(&[MessageId], &[MessageId])> {
        match position(self, message) {
            Some(at) => Some((&self.rows[..at], &self.rows[at + 1..])),
            None => self.gap.map(|gap| self.rows.split_at(gap)),
        }
    }

    /// Those of the rows `keep` picks.
    #[must_use]
    pub fn only(self, keep: impl Fn(MessageId) -> bool) -> Self {
        let gap = self.gap.map(|gap| self.rows.iter().take(gap).filter(|row| keep(**row)).count());
        Self { rows: self.rows.into_iter().filter(|row| keep(*row)).collect(), gap }
    }

    /// The row `by` rows down from the open or closed message's place among them (up, when
    /// negative): one down is the row below it, one up the row above.
    fn past_gap(&self, by: isize) -> Option<usize> {
        Some(on(self.gap?, if by > 0 { by - 1 } else { by }, self.rows.len()))
    }
}

impl From<Vec<MessageId>> for Rows {
    fn from(rows: Vec<MessageId>) -> Self {
        Self::new(rows, None)
    }
}

impl Deref for Rows {
    type Target = [MessageId];

    fn deref(&self) -> &[MessageId] {
        &self.rows
    }
}

/// Where what is chosen stood in the list before a change to mail, which says what follows it once
/// the change is made ([`Event::Changed`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stood {
    /// Whether the list showed any of it.
    pub listed: bool,
    /// The row to go on to where the change leaves none of it chosen: see [`Selection::stood`].
    pub next: Option<MessageId>,
}

/// Whose doing a change to mail is, as what is chosen follows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// The person's, in the window: they filed the open message, or deleted it, and are done with
    /// it, whether or not the list showed it.
    Filed,
    /// The person's, in the window, to the open conversation, or to what they chose, in any other
    /// way: they flagged it, say. They are done with it only where that took it out of the list.
    Marked,
    /// Not the person's to what is open, in the window: a notification's button, a snooze come due,
    /// a filter run from Settings, an account removed, a draft sent from its composer.
    Elsewhere,
}

/// What the person did, or what happened to the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// `message` on its own: a click.
    Choose(MessageId),
    /// `message` in, or out if it was in, the rest kept: ⌘-click.
    Toggle(MessageId),
    /// The run from the anchor to `message`, in place of the run drawn from it before; what was
    /// chosen apart from that run stays. With no anchor in the list, `message` on its own: ⇧-click.
    ExtendTo(MessageId),
    /// The row `by` rows down from what is chosen (up, when negative), on its own: ↓ and ↑. From
    /// several, a step down goes below the lowest of them and a step up above the highest; from a
    /// closed message, as from it open; and from one the list doesn't show, on from where its row
    /// would lie. With no place in the list to go on from, the first row going down and the last
    /// going up.
    Step(isize),
    /// The run's end `by` rows on, as [`Event::ExtendTo`] that row: ⇧↓ and ⇧↑.
    ExtendBy(isize),
    /// The row checked, or unchecked if it was, the rest kept, nothing opened and the keyboard on
    /// it: Gmail's x on the row the keyboard is on, or a press on a row's face. Checking from one
    /// open or closed message checks the row alone; unchecking the last leaves the place as Escape
    /// does ([`Selection::Closed`]). Nothing for a row the list doesn't show.
    Check(MessageId),
    /// While several are chosen, the keyboard `by` rows down (up, when negative), what is chosen
    /// kept: Gmail's j and k, to check rows as it goes. Otherwise [`Event::Step`].
    Cursor(isize),
    /// Exactly these messages checked, the listed ones among them, nothing opened: Gmail's * with a
    /// letter. None listed leaves the place as Escape does.
    Pick(Vec<MessageId>),
    /// Every row: ⌘A.
    All,
    /// These messages, the listed ones among them: what a change taken back brings back. Nothing
    /// changes when none of them is listed.
    These(Vec<MessageId>),
    /// The mail changed by `cause`, what is chosen having `stood` as it did in the list before: what
    /// that took out of the list is no longer chosen, the open message included. Once nothing chosen
    /// is left, the row to go on to opens where the person was done with the open message, and else
    /// only keeps the place, as Escape does: nothing opens, and is read, without them, nor after what
    /// they did to several. An open message the list didn't show before either stays open, unless
    /// they filed it or it is gone.
    Changed { stood: Stood, cause: Cause },
    /// The list shows other rows, as a search does: several keep only the rows still listed (even
    /// one, which doesn't open), while one open message stays open, since the reader shows it
    /// whatever the list shows.
    Relisted,
    /// Nothing, the place kept ([`Selection::Closed`]): the open message, or the end of the run
    /// ⇧ last drew, is where ↓ and ↑ go on from. Escape.
    Close,
    /// Nothing: another scope is open.
    Clear,
}

/// What the reader does about a step.
#[must_use]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Effect {
    /// The same messages are chosen: nothing.
    None,
    /// Other messages are chosen, and not one alone: the reader leaves what it showed for no
    /// message, or for several.
    Left,
    /// `message` alone is chosen, in place of what was: the reader opens it.
    Opened(MessageId),
}

impl Selection {
    /// The message open in the reader: the one chosen, when it is one.
    pub fn open(&self) -> Option<MessageId> {
        match self {
            Self::One(message) => Some(*message),
            Self::None | Self::Closed(_) | Self::Several(_) => None,
        }
    }

    /// Every chosen message, in no particular order.
    pub fn messages(&self) -> impl Iterator<Item = MessageId> + '_ {
        let several = match self {
            Self::Several(several) => Some(&*several.messages),
            Self::None | Self::Closed(_) | Self::One(_) => None,
        };
        self.open().into_iter().chain(several.into_iter().flatten().copied())
    }

    /// How many messages are chosen.
    pub fn len(&self) -> usize {
        match self {
            Self::None | Self::Closed(_) => 0,
            Self::One(_) => 1,
            Self::Several(several) => several.messages.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn contains(&self, message: MessageId) -> bool {
        match self {
            Self::None | Self::Closed(_) => false,
            Self::One(open) => *open == message,
            Self::Several(several) => several.messages.contains(&message),
        }
    }

    /// The row the list keeps in view: the open message, or the end of the run ⇧ last drew.
    pub fn focus(&self) -> Option<MessageId> {
        match self {
            Self::None | Self::Closed(_) => None,
            Self::One(message) => Some(*message),
            Self::Several(several) => Some(several.focus),
        }
    }

    /// The row the keyboard is on among several, which the list marks as such: what x checks, and
    /// j and k move ([`Event::Check`], [`Event::Cursor`]). `None` unless several are chosen: one
    /// open message is where the keyboard is plainly.
    pub fn cursor(&self) -> Option<MessageId> {
        match self {
            Self::Several(several) => Some(several.focus),
            Self::None | Self::Closed(_) | Self::One(_) => None,
        }
    }

    /// Where what is chosen stands in the list, before a change to mail ([`Event::Changed`]). The
    /// row to go on to is the first below the last of the chosen that isn't chosen, or, with none
    /// below, the nearest above; a closed message's place goes on the same way, and that of an open
    /// or closed one the list doesn't show. `None` when nothing chosen or closed has a place in the
    /// list, or every row is chosen.
    pub fn stood(&self, rows: &Rows) -> Stood {
        let last = rows.iter().copied().rfind(|m| self.contains(*m) || self.closed() == Some(*m));
        let place = last.or(self.open()).or(self.closed());
        let Some((above, below)) = place.and_then(|place| rows.around(place)) else { return Stood::default() };
        let free = |m: &&MessageId| !self.contains(**m);
        let next = below.iter().find(free).or_else(|| above.iter().rev().find(free)).copied();
        Stood { listed: last.is_some(), next }
    }

    /// The message closed, while nothing is chosen since: see [`Selection::Closed`].
    pub fn closed(&self) -> Option<MessageId> {
        match self {
            Self::Closed(message) => Some(*message),
            Self::None | Self::One(_) | Self::Several(_) => None,
        }
    }

    /// What a context menu opened on `row` acts on, as the system's lists have it: every chosen
    /// message when `row` is one of them, else `row` alone. Opening the menu chooses nothing.
    pub fn menu_targets(&self, row: MessageId) -> Vec<MessageId> {
        if self.contains(row) { self.messages().collect() } else { vec![row] }
    }

    /// What a drag begun on `row` carries, as a context menu opened on it acts
    /// ([`Selection::menu_targets`]): every chosen message when `row` is one of them, else `row`
    /// alone. Carrying chooses nothing.
    pub fn carried(&self, row: MessageId) -> Carried {
        Carried(self.menu_targets(row))
    }

    /// The same choice with each message called as `now` calls it: one that gave way to another goes
    /// on chosen, and open, as that one ([`MailStore::goes_on_as`](crate::MailStore::goes_on_as)).
    pub fn renamed(&self, now: impl Fn(MessageId) -> MessageId) -> Self {
        match self {
            Self::None => Self::None,
            Self::Closed(message) => Self::Closed(now(*message)),
            Self::One(message) => Self::One(now(*message)),
            Self::Several(Several { messages, anchor, focus }) => {
                several(messages.iter().copied().map(&now).collect(), now(*anchor), now(*focus))
            }
        }
    }

    /// Whether the same messages are chosen in both, wherever a run starts and ends.
    fn chooses_as(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Several(a), Self::Several(b)) => a.messages == b.messages,
            _ => self.open() == other.open() && self.len() == other.len(),
        }
    }
}

/// Moves `selection` on by `event`, read against `rows`, the rows the list shows in their order.
pub fn step(selection: &mut Selection, event: Event, rows: &Rows) -> Effect {
    let next = next(selection, event, rows);
    let effect = if next.chooses_as(selection) {
        Effect::None
    } else {
        match next {
            Selection::One(message) => Effect::Opened(message),
            Selection::None | Selection::Closed(_) | Selection::Several(_) => Effect::Left,
        }
    };
    // The same kept as it is: what was worked out of it still holds.
    if next != *selection {
        *selection = next;
    }
    effect
}

fn next(selection: &Selection, event: Event, rows: &Rows) -> Selection {
    match event {
        Event::Choose(message) => Selection::One(message),
        Event::Toggle(message) => toggled(selection, message),
        Event::ExtendTo(message) => extended(selection, message, rows),
        Event::Step(by) => stepped(selection, by, rows).map_or_else(|| selection.clone(), Selection::One),
        Event::ExtendBy(by) => {
            let Some(focus) = selection.focus().and_then(|focus| position(rows, focus)) else {
                return next(selection, Event::Step(by), rows);
            };
            extended(selection, rows[on(focus, by, rows.len())], rows)
        }
        Event::Check(row) if rows.contains(&row) => checking(selection, row),
        Event::Check(_) => selection.clone(),
        Event::Cursor(by) => match selection {
            Selection::Several(several) => {
                let Some(at) = position(rows, several.focus) else { return selection.clone() };
                Selection::Several(Several { focus: rows[on(at, by, rows.len())], ..several.clone() })
            }
            Selection::None | Selection::Closed(_) | Selection::One(_) => next(selection, Event::Step(by), rows),
        },
        Event::Pick(messages) => {
            let wanted: HashSet<MessageId> = messages.into_iter().collect();
            let picked: BTreeSet<MessageId> = rows.iter().copied().filter(|m| wanted.contains(m)).collect();
            let place = selection.focus().or(selection.closed());
            match (place, picked.first()) {
                (_, None) => place.map_or(Selection::None, Selection::Closed),
                (Some(focus), Some(_)) => checked(picked, focus, focus),
                (None, Some(&first)) => checked(picked, first, first),
            }
        }
        Event::All => match (rows.first(), rows.last()) {
            (Some(&first), Some(&last)) => settle(rows.iter().copied().collect(), first, last),
            _ => selection.clone(),
        },
        Event::These(messages) => {
            let wanted: HashSet<MessageId> = messages.into_iter().collect();
            let listed: Vec<MessageId> = rows.iter().copied().filter(|m| wanted.contains(m)).collect();
            match (listed.first(), listed.last()) {
                (Some(&first), Some(&last)) => settle(listed.into_iter().collect(), first, last),
                _ => selection.clone(),
            }
        }
        Event::Changed { stood, cause } => changed(selection, stood, cause, rows),
        Event::Relisted => match selection {
            Selection::Several(_) => listed(selection, rows).unwrap_or_default(),
            Selection::None | Selection::Closed(_) | Selection::One(_) => selection.clone(),
        },
        Event::Close => match selection {
            Selection::None | Selection::Closed(_) => selection.clone(),
            Selection::One(open) => Selection::Closed(*open),
            Selection::Several(several) => Selection::Closed(several.focus),
        },
        Event::Clear => Selection::None,
    }
}

/// What is chosen once the mail changed: see [`Event::Changed`].
fn changed(selection: &Selection, stood: Stood, cause: Cause, rows: &Rows) -> Selection {
    let next = stood.next.filter(|next| rows.contains(next));
    let place = || next.map_or(Selection::None, Selection::Closed);
    match selection {
        Selection::None => Selection::None,
        // Nothing is chosen to follow: the place stays, or goes to the row that took it.
        Selection::Closed(closed) if rows.contains(closed) || !stood.listed && rows.gap.is_some() => selection.clone(),
        Selection::Closed(_) => place(),
        Selection::One(open) if rows.contains(open) => selection.clone(),
        // Here still, where the list didn't show it before either.
        Selection::One(_) if cause != Cause::Filed && !stood.listed && rows.gap.is_some() => selection.clone(),
        Selection::One(_) if cause != Cause::Elsewhere => next.map_or(Selection::None, Selection::One),
        Selection::One(_) => place(),
        Selection::Several(_) => listed(selection, rows).unwrap_or_else(place),
    }
}

/// `message` in, or out if it was in: the anchor of the next run either way. Taking out the one
/// open closes it.
fn toggled(selection: &Selection, message: MessageId) -> Selection {
    match selection {
        Selection::None | Selection::Closed(_) => Selection::One(message),
        Selection::One(open) if *open == message => Selection::Closed(message),
        Selection::One(open) => settle(BTreeSet::from([*open, message]), message, message),
        Selection::Several(several) => {
            let mut messages = BTreeSet::clone(&several.messages);
            if !messages.remove(&message) {
                messages.insert(message);
            }
            settle(messages, message, message)
        }
    }
}

/// `row` checked, or unchecked if it was: see [`Event::Check`].
fn checking(selection: &Selection, row: MessageId) -> Selection {
    let Selection::Several(several) = selection else { return checked(BTreeSet::from([row]), row, row) };
    let mut messages = BTreeSet::clone(&several.messages);
    if !messages.remove(&row) {
        messages.insert(row);
    }
    checked(messages, several.anchor, row)
}

/// What checked `messages` come to, the keyboard on `focus`: several, even one, with none open;
/// none checked leaves the place at `focus`.
fn checked(messages: BTreeSet<MessageId>, anchor: MessageId, focus: MessageId) -> Selection {
    if messages.is_empty() { Selection::Closed(focus) } else { several(messages, anchor, focus) }
}

/// The run from the anchor to `to` in place of the one drawn from it before.
fn extended(selection: &Selection, to: MessageId, rows: &[MessageId]) -> Selection {
    let (mut messages, anchor, focus) = match selection {
        Selection::None | Selection::Closed(_) => return Selection::One(to),
        Selection::One(open) => (BTreeSet::from([*open]), *open, *open),
        Selection::Several(several) => (BTreeSet::clone(&several.messages), several.anchor, several.focus),
    };
    let Some(drawn) = run(rows, anchor, to) else { return Selection::One(to) };
    for message in run(rows, anchor, focus).unwrap_or(&[anchor]) {
        messages.remove(message);
    }
    messages.extend(drawn);
    settle(messages, anchor, to)
}

/// The row a step of `by` reaches; see [`Event::Step`]. `None` for an empty list.
fn stepped(selection: &Selection, by: isize, rows: &Rows) -> Option<MessageId> {
    let is_from = |row: &MessageId| selection.contains(*row) || selection.closed() == Some(*row);
    let from = if by < 0 { rows.iter().position(is_from) } else { rows.iter().rposition(is_from) };
    let last = rows.len().checked_sub(1)?;
    let reached = from.map(|i| on(i, by, rows.len())).or_else(|| rows.past_gap(by));
    Some(rows[reached.unwrap_or(if by < 0 { last } else { 0 })])
}

/// What is chosen, of what `rows` lists; `None` when nothing is. Several stay several, even one
/// of them, so that nothing opens (and is read) by the list changing under it.
fn listed(selection: &Selection, rows: &[MessageId]) -> Option<Selection> {
    let kept: BTreeSet<MessageId> = rows.iter().copied().filter(|m| selection.contains(*m)).collect();
    let first = *kept.first()?;
    Some(match selection {
        Selection::Several(several) => checked(kept, several.anchor, several.focus),
        Selection::None | Selection::Closed(_) | Selection::One(_) => settle(kept, first, first),
    })
}

/// What `messages` come to: none, one, or several with a run from `anchor` to `focus`.
fn settle(messages: BTreeSet<MessageId>, anchor: MessageId, focus: MessageId) -> Selection {
    match messages.len() {
        0 => Selection::None,
        1 => messages.first().map_or(Selection::None, |only| Selection::One(*only)),
        _ => several(messages, anchor, focus),
    }
}

fn several(messages: BTreeSet<MessageId>, anchor: MessageId, focus: MessageId) -> Selection {
    Selection::Several(Several { messages: Arc::new(messages), anchor, focus })
}

/// The rows from `from` to `to`, both included, in either order; `None` unless both are listed.
fn run(rows: &[MessageId], from: MessageId, to: MessageId) -> Option<&[MessageId]> {
    let (a, b) = (position(rows, from)?, position(rows, to)?);
    Some(&rows[a.min(b)..=a.max(b)])
}

fn position(rows: &[MessageId], message: MessageId) -> Option<usize> {
    rows.iter().position(|m| *m == message)
}

/// Row `i` moved `by` rows, kept within a list of `len` rows.
fn on(i: usize, by: isize, len: usize) -> usize {
    i.saturating_add_signed(by).min(len.saturating_sub(1))
}

#[cfg(test)]
mod tests;

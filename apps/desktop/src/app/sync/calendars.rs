//! Keeping each account's calendars in step with its calendar service, beside its mail and as it is
//! ([`Lines`]): a Google account's through Google Calendar, a demo account's with a service in Ore's
//! memory.
//!
//! An account gone takes its calendars with it, from the store too. A change its service didn't take
//! is told to the person ([`told`]). A calendar the person asked to add waits for its
//! service's answer, which [`CalendarSyncs::take_added`] gives, and so does asking when people are
//! busy ([`CalendarSyncs::take_found`]).

use std::collections::BTreeSet;

use ore_calendar::busy::{BusyQuery, BusyTimes};
use ore_calendar::request::{RequestId, Work};
use ore_calendar::sync::{Ask, Event, Searched};
use ore_calendar::{CalendarId, CalendarStore, Setback, Window};
use ore_core::sync::Status;
use ore_core::{Account, AccountId, MailStore, ServerError, Timestamp};
use ore_sync::calendar::Syncing;
use ore_sync::{CalendarSession, Kept};
use ore_ui::format;
use rune::Tx;

use super::lines::{Kind, Lines};
use super::{Servers, title};
use crate::App;
use crate::app::wake::Wake;

/// Each account's calendars kept up to date, and what no service will be asked.
pub(super) struct CalendarSyncs {
    pub(super) lines: Lines<Syncing>,
    /// The calendars asked to be added to accounts whose calendars aren't kept up to date, until
    /// taken.
    given_up: Vec<Added>,
    /// The questions of when people are busy asked of such accounts, until taken.
    unasked: Vec<Found>,
}

/// How adding a calendar the person asked for went: whether the calendar `account`'s service knows
/// by `remote` is on its list, as the store's calendar, or why it isn't.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Added {
    pub(super) account: AccountId,
    pub(super) remote: String,
    pub(super) result: Result<CalendarId, ServerError>,
}

/// What asking `account`'s calendar service when the people of `query` are busy came to: when each
/// is, or why that isn't known.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Found {
    pub(super) account: AccountId,
    pub(super) query: BusyQuery,
    pub(super) result: Result<BusyTimes, ServerError>,
}

/// What moving the accounts' calendar syncing on came to.
#[derive(Debug, Default)]
pub(super) struct Polled {
    /// Whether what the window shows did: the calendars, or where keeping an account's in step
    /// stands.
    pub(super) changed: bool,
    /// What to tell the person, each a sentence or two.
    pub(super) problems: Vec<String>,
    /// The changes let go of, as their services refused them or had lost what they changed.
    pub(super) let_go: Vec<RequestId>,
}

impl CalendarSyncs {
    pub(super) fn new(wake: Wake) -> Self {
        Self { lines: Lines::new(wake), given_up: Vec::new(), unasked: Vec::new() }
    }

    /// When an account's calendars were last read whole, of those that stand where that left them.
    fn synced_at(&self) -> Option<Timestamp> {
        self.lines.kept().filter_map(|(_, syncing)| syncing.state().synced_at()).max()
    }

    /// Why calendar `id` of `account` couldn't be read in the last full pass, when it couldn't.
    fn unread(&self, account: AccountId, id: CalendarId) -> Option<ServerError> {
        let unread = self.lines.get(account)?.state().unread();
        unread.iter().find(|(calendar, _)| *calendar == id).map(|(_, why)| why.clone())
    }

    /// What the window shows of keeping them up to date, beside the calendars themselves.
    fn standing(&self) -> impl PartialEq + use<> {
        self.lines.kept().map(|(account, syncing)| (account, syncing.standing())).collect::<Vec<_>>()
    }

    /// Takes in what the workers finished and starts what came due by `now`, the accounts being those
    /// in `mail`.
    fn poll(&mut self, mail: &MailStore, store: &mut CalendarStore, now: Timestamp) -> Polled {
        let mut polled = Polled::default();
        let (revision, standing) = (store.revision(), self.standing());
        for (account, setbacks) in self.lines.take_finished(store, now) {
            polled.problems.extend(told(title(mail, account), store, &setbacks));
            polled.let_go.extend(setbacks.iter().filter_map(Setback::let_go));
        }
        self.lines.start_due(store, now);
        polled.changed = store.revision() != revision || self.standing() != standing;
        polled.problems.extend(self.lines.take_problems(mail));
        polled
    }

    /// Whether a worker is at what brings its service's answer for a change made here by `now`.
    pub(super) fn await_answers(&self, store: &CalendarStore, now: Timestamp) -> bool {
        self.lines.kept().any(|(account, syncing)| syncing.state().is_at_work() && store.awaits_answer(account, now))
    }

    /// The person sees `window` of the calendars shown at `now`: each account's are read for what
    /// of it isn't here yet ([`Syncing::see`]).
    fn see(&mut self, store: &mut CalendarStore, window: Window, now: Timestamp) {
        self.lines.step_each(store, now, |syncing, store| syncing.see(store, window, now));
    }

    /// The person asked at `now` for the events each account's calendar service finds for each of
    /// `words`, on the calendars they see.
    fn search(&mut self, store: &mut CalendarStore, words: &[String], now: Timestamp) {
        self.lines.step_each(store, now, |syncing, store| syncing.search(store, words.to_vec(), now));
    }

    /// The person asked at `now` for the calendar `account`'s service knows by `remote` on its list.
    /// How it went comes from [`take_added`](Self::take_added).
    fn add(&mut self, store: &mut CalendarStore, account: AccountId, remote: String, now: Timestamp) {
        let asked = |syncing: &mut Syncing, store: &mut CalendarStore| syncing.add(store, remote.clone(), now);
        if !self.lines.step(store, account, now, asked) {
            self.given_up.push(Added { account, remote, result: Err(not_kept()) });
        }
    }

    /// How adding each calendar the person asked for went, since this was last asked: those still
    /// being added are followed on.
    fn take_added(&mut self) -> Vec<Added> {
        let mut added = std::mem::take(&mut self.given_up);
        for (account, syncing) in self.lines.all_mut() {
            let ended = syncing.take_added().into_iter();
            added.extend(ended.map(|(remote, result)| Added { account, remote, result }));
        }
        added
    }

    /// The person asked at `now` when the people of `query` are busy, of `account`'s calendar
    /// service. What it said comes from [`take_found`](Self::take_found).
    fn find_busy(&mut self, store: &mut CalendarStore, account: AccountId, query: BusyQuery, now: Timestamp) {
        let asked = |syncing: &mut Syncing, store: &mut CalendarStore| syncing.find_busy(store, query.clone(), now);
        if !self.lines.step(store, account, now, asked) {
            self.unasked.push(Found { account, query, result: Err(not_kept()) });
        }
    }

    /// What asking when people are busy came to at each account, since this was last asked: what
    /// is still being asked is followed on.
    fn take_found(&mut self) -> Vec<Found> {
        let mut found = std::mem::take(&mut self.unasked);
        for (account, syncing) in self.lines.all_mut() {
            found.extend(syncing.take_busy().map(|(query, result)| Found { account, query, result }));
        }
        found
    }

    /// How asking for `words` stands at each account of `mail` whose calendars are kept up to date,
    /// in the person's order: None where they weren't asked for, or other words were since.
    fn searched(&self, mail: &MailStore, words: &[String]) -> Vec<(AccountId, Option<Searched>)> {
        let searched = |account: &Account| Some((account.id, self.lines.get(account.id)?.searched(words)));
        mail.accounts().iter().filter_map(searched).collect()
    }
}

impl Kind for Syncing {
    const WORKER: &'static str = "ore-calendar";
    const STOPPED: &'static str = "Ore’s calendar worker for this account stopped. Get Mail starts it again.";

    fn session(servers: &mut dyn Servers, account: &Account) -> Option<Box<dyn CalendarSession>> {
        servers.calendar(account)
    }

    fn named(title: &str) -> String {
        format!("{title}’s calendars")
    }
}

/// Why what the person asked of an account's calendar service won't be asked: Ore isn't keeping its
/// calendars up to date.
fn not_kept() -> ServerError {
    ServerError::Unavailable(
        "Ore isn’t keeping this account’s calendars up to date right now. Get Mail tries again.".to_owned(),
    )
}

/// What to tell the person of the changes to `account`'s calendars that didn't go through, each
/// kind of setback in a sentence or two: none when every change did. An event `store` keeps unsaved
/// is named, for them to find it.
fn told(account: &str, store: &CalendarStore, setbacks: &[Setback]) -> Vec<String> {
    let mut told = Vec::new();
    let elsewhere = setbacks.iter().filter(|setback| matches!(setback, Setback::DeletedElsewhere { .. })).count();
    match elsewhere {
        0 => {}
        1 => told.push(format!("An event you changed in {account} was deleted elsewhere, so your change is let go.")),
        count => told.push(format!(
            "{count} events you changed in {account} were deleted elsewhere, so your changes are let go."
        )),
    }
    let unsaved: Vec<(RequestId, &str)> = setbacks
        .iter()
        .filter_map(|setback| match setback {
            Setback::NotSaved { request, reason } => Some((*request, reason.as_str())),
            _ => None,
        })
        .collect();
    match unsaved.as_slice() {
        [] => {}
        [(request, why)] => {
            let event = event_named(store, *request);
            told.push(format!(
                "{account} didn’t save your change to {event}. Open it to try again or discard it. {why}"
            ));
        }
        [(_, why), ..] => told.push(format!(
            "{account} didn’t save {} of your changes to events. Open each to try again or discard it. {why}",
            unsaved.len()
        )),
    }
    let mut kinds = BTreeSet::new();
    for setback in setbacks {
        if let Setback::UnsupportedKind { kind, reason, .. } = setback
            && kinds.insert(kind.as_str())
        {
            let kind = kind_name(kind);
            told.push(format!("{account} can’t keep {kind} events, so Ore won’t offer them there again. {reason}"));
        }
    }
    let refused: Vec<(&Work, &str)> = setbacks
        .iter()
        .filter_map(|setback| match setback {
            Setback::Refused { work, reason, .. } => Some((work.as_ref(), reason.as_str())),
            _ => None,
        })
        .collect();
    match refused.as_slice() {
        [] => {}
        [(work, why)] => told.push(format!("{account} {}. {why}", refusal(work))),
        [(_, why), ..] => told
            .push(format!("{account} refused {} of your changes to events, so they’re undone. {why}", refused.len())),
    }
    told
}

/// The event `request` changes, by its title in a sentence.
fn event_named(store: &CalendarStore, request: RequestId) -> String {
    let changed = store.request(request).and_then(|request| match &request.work {
        Work::Update { target, .. } => Some(target.clone()),
        work => work.events().next(),
    });
    let title = changed.as_ref().and_then(|event| store.event(event)).map(|event| event.title.trim());
    match title.filter(|title| !title.is_empty()) {
        Some(title) => format!("“{title}”"),
        None => "an event".to_owned(),
    }
}

/// What `account` did, said after its name, when it refused `work`: what the change did is undone.
fn refusal(work: &Work) -> &'static str {
    match work {
        Work::Delete { .. } => "refused to delete an event, so it’s back",
        Work::Respond { .. } => "refused your answer to an invitation, so it’s as it was",
        Work::Move { .. } => "refused to move an event, so it’s back where it was",
        Work::Restore(_) => "refused to put back an event you deleted, so it stays deleted",
        Work::ChangeCalendar { .. } => "refused your change to a calendar, so it’s as it was",
        Work::Unsubscribe { .. } => "refused to remove a calendar, so it’s back in your list",
        Work::Create(_) | Work::Update { .. } | Work::Split { .. } => "refused your change to an event, so it’s undone",
    }
}

/// A kind of event, by the name its service gives it, in the words of a sentence.
fn kind_name(name: &str) -> &str {
    match name {
        "outOfOffice" => "out-of-office",
        "focusTime" => "focus time",
        "workingLocation" => "working location",
        "fromGmail" => "from Gmail",
        other => other,
    }
}

impl App {
    /// Moves each account's calendar syncing on by `now`: takes in what its worker finished and
    /// starts what came due, and lets go of the changes that leaves nothing to take back, their
    /// notices closing by the window's clock. True when what the window shows changed.
    pub(super) fn poll_calendars(&mut self, now: Timestamp, tx: &Tx) -> bool {
        let kept = self.calendars.revision();
        self.syncs.follow_calendars(&self.store, &mut self.calendars, now);
        self.follow_calendar_services(now);
        let polled = self.syncs.calendars.poll(&self.store, &mut self.calendars, now);
        self.tell_all(polled.problems);
        self.forget_saved(&polled.let_go, tx.clock());
        let changed = self.answer_added() | self.answer_found() | polled.changed | (self.calendars.revision() != kept);
        if changed {
            ore_feature_calendar::follow(self);
        }
        changed
    }

    /// Asks `account`'s calendar service to put the calendar it knows by `remote` on the account's
    /// list: Add Calendar hears how it went, now or once the service answers.
    pub(crate) fn add_calendar(&mut self, account: AccountId, remote: String) {
        self.syncs.calendars.add(&mut self.calendars, account, remote, format::now());
        self.answer_added();
    }

    /// Tells Add Calendar how adding each calendar went that the person asked for. True when any
    /// went either way.
    fn answer_added(&mut self) -> bool {
        let added = self.syncs.calendars.take_added();
        let any = !added.is_empty();
        for Added { account, remote, result } in added {
            ore_feature_calendar::calendar_added(self, account, remote, result);
        }
        any
    }

    /// Asks `account`'s calendar service when the people of `query` are busy: Find a Time hears what
    /// it said, now or once it answers.
    pub(crate) fn find_busy(&mut self, account: AccountId, query: BusyQuery) {
        self.syncs.calendars.find_busy(&mut self.calendars, account, query, format::now());
        self.answer_found();
    }

    /// Tells Find a Time what each account's calendar service said of when people are busy, or why
    /// it couldn't. True when any did.
    fn answer_found(&mut self) -> bool {
        let found = self.syncs.calendars.take_found();
        let any = !found.is_empty();
        for Found { account, query, result } in found {
            ore_feature_calendar::busy_found(self, account, query, result);
        }
        any
    }

    /// Has each account's calendars followed as closely as the person sees them: while the window
    /// shows them, at the pace its mail is watched at. What changed elsewhere is asked for at once as
    /// they come to them ([`Syncing::follow`]).
    pub(crate) fn follow_calendar_services(&mut self, now: Timestamp) {
        let pace = self.shows_calendar().then_some(self.syncs.pace);
        self.syncs
            .calendars
            .lines
            .step_each(&mut self.calendars, now, |syncing, store| syncing.follow(store, pace, now));
    }

    /// When an account's calendars were last read whole.
    pub(crate) fn calendars_synced_at(&self) -> Option<Timestamp> {
        self.syncs.calendars.synced_at()
    }

    /// The person sees `window` of the calendars shown: each account's are read for what of it
    /// isn't here yet, once.
    pub(crate) fn see_in_calendars(&mut self, window: Window) {
        self.syncs.calendars.see(&mut self.calendars, window, format::now());
    }

    /// Asks each account's calendar service for the events its search finds for each of `words`,
    /// on the calendars the person sees: what they find joins the calendars.
    pub(crate) fn search_calendar_services(&mut self, words: &[String]) {
        self.syncs.calendars.search(&mut self.calendars, words, format::now());
    }

    /// How asking for `words` stands at each account whose calendars are kept up to date, in the
    /// person's order: None where they weren't asked for, or other words were since.
    pub(crate) fn calendar_services_searched(&self, words: &[String]) -> Vec<(AccountId, Option<Searched>)> {
        self.syncs.calendars.searched(&self.store, words)
    }

    /// Whether there is a calendar service to ask what changed: Refresh Calendars.
    pub(crate) fn can_refresh_all_calendars(&self) -> bool {
        self.syncs.calendars.lines.can_refresh()
    }

    /// Asks every account's calendar service what changed, now: Refresh Calendars. False when there
    /// is none to ask.
    pub(crate) fn refresh_all_calendars(&mut self) -> bool {
        if !self.syncs.calendars.lines.can_refresh() {
            return false;
        }
        self.syncs.refresh_calendars(&self.store, &mut self.calendars, format::now());
        true
    }

    /// Has `account`'s calendars read again: mail brought an invitation they don't show yet.
    pub(crate) fn await_invitation(&mut self, account: AccountId) {
        self.syncs.calendars.lines.tell(&mut self.calendars, account, Event::Asked(Ask::Invited), format::now());
    }

    /// Where keeping `account`'s calendars in step with its calendar service stands; None when Ore
    /// doesn't keep them.
    pub(crate) fn calendar_status(&self, account: AccountId) -> Option<Status> {
        Some(self.syncs.calendars.lines.get(account)?.state().status())
    }

    /// Why calendar `id` couldn't be read when its account's calendars were last read whole, when
    /// it couldn't: what it shows may be out of date.
    pub(crate) fn unread_calendar(&self, id: CalendarId) -> Option<ServerError> {
        let account = self.calendars.calendar(id)?.account;
        self.syncs.calendars.unread(account, id)
    }
}

#[cfg(test)]
mod tests;

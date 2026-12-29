//! One account's calendar syncing, between its state machine ([`ore_calendar::sync`]) and the
//! store: what each step asks of the store before the account's worker can start its job, and what
//! the worker's result does to the store before the state machine hears how it went. It follows the
//! last search of the account's calendar service that the person asked for, too, each calendar
//! they asked to add to the account's list, and the last time they asked when people are busy, until
//! the app takes how that went.
//!
//! While the person sees the calendars it looks at what changed on its own, every so often
//! ([`Syncing::follow`]), and it has those short to read read together ([`ahead`]).

use jiff::{SignedDuration, Timestamp};
use ore_calendar::busy::{BusyQuery, BusyTimes};
use ore_calendar::request::Setback;
use ore_calendar::store::{EventPage, Listing};
use ore_calendar::sync::{
    Adding, Answer, Ask, CalendarTask, Event, EventRead, Finding, HORIZON, Page, Past, Progress, Search, Searched,
    State, looking_back,
};
use ore_calendar::{Calendar, CalendarId, CalendarStore, Window};
use ore_core::sync::{Effect, step};
use ore_core::{AccountId, ServerError};

use super::{AccountRead, CalendarSession, Done, EventsRead, Job, Next, Performed, Read, run};
use crate::Pace;
use crate::kept::{Kept, Turn};
use ahead::Ahead;
use attention::Attention;

mod ahead;
mod attention;

/// How long after all the service has of the account beside its events was read it is read again, a
/// read of what changed in the calendar list doing until then. That seldom misses anything: the
/// service's colours, the account's settings, and what a calendar's owner changed of it, which
/// Google Calendar doesn't count as a change to the list (its name, what the account may do on it).
pub const WHOLE_EVERY: SignedDuration = SignedDuration::from_hours(1);

/// One account's calendar syncing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Syncing {
    account: AccountId,
    state: State,
    /// When all the service has of the account beside its events was last read; none when the next
    /// full pass is to read it, however lately: Ore just opened, or the person asked for their
    /// calendars or signed in again.
    read_whole: Option<Timestamp>,
    /// What of each calendar's past before the horizon was read since Ore opened.
    past: Past,
    /// The last search of the account's calendar service the person asked for since Ore opened.
    search: Option<Search>,
    /// The calendars the person asked to add to the account's list, in the order asked, until the
    /// app takes how adding each went.
    adding: Vec<Adding>,
    /// The last time the person asked when people are busy, until the app takes how that went.
    finding: Option<Finding>,
    attention: Attention,
    ahead: Ahead,
}

impl Kept for Syncing {
    type Task = CalendarTask;
    type Store = CalendarStore;
    type Session = dyn CalendarSession;
    type Job = Job;
    type Done = Done;
    /// The changes that didn't go through, each for the person to be told.
    type News = Vec<Setback>;

    fn new(account: AccountId, now: Timestamp) -> Self {
        Self {
            account,
            state: State::new(now),
            read_whole: None,
            past: Past::default(),
            search: None,
            adding: Vec::new(),
            finding: None,
            attention: Attention::Away,
            ahead: Ahead::new(),
        }
    }

    fn state(&self) -> &State {
        &self.state
    }

    fn requests_due(&self, store: &CalendarStore) -> Option<Timestamp> {
        store.requests_due(self.account)
    }

    fn handle(&mut self, store: &mut CalendarStore, event: Event, now: Timestamp) -> Option<Job> {
        let job = self.advance(store, event, now);
        self.settle();
        job
    }

    fn run(session: &mut Self::Session, job: Job) -> Done {
        run(session, job)
    }

    fn finished(&mut self, store: &mut CalendarStore, done: Done, now: Timestamp) -> Turn<Self> {
        let mut setbacks = Vec::new();
        if let (Some(search), Done::Read { read, result: Err(why), .. }) = (&mut self.search, &done) {
            search.failed(read, why);
        }
        let event = match done {
            Done::Listed { whole, result: Ok(read) } => {
                self.take_account(store, read);
                if whole {
                    self.read_whole = Some(now);
                }
                Event::Listed(store.to_read(self.account))
            }
            Done::Listed { result: Err(error), .. } => Event::Failed(error),
            Done::Read { calendar, read, result } => self.take_read(store, Read { calendar, read, result }, now),
            Done::ReadTogether(Ok(reads)) => {
                let mut reads = reads.into_iter();
                // The first is of the calendar the pass is at.
                let first = reads.next();
                self.ahead.hold(reads);
                first.map_or(Event::Did(Answer::Read(Progress::Done)), |read| self.take_read(store, read, now))
            }
            Done::ReadTogether(Err(error)) => {
                self.ahead = Ahead::Apart;
                Event::Failed(error)
            }
            Done::Performed(performed) => take_answers(store, performed, &mut setbacks, now),
            Done::Subscribed { remote, result } => self.take_subscribed(store, &remote, result),
            Done::Busy { query, result } => self.take_found(&query, result),
        };
        // Requests that came due during the job go before the pass's next one: noted, they start
        // nothing yet.
        if self.is_due(store, now) {
            step(&mut self.state, Event::Due, now);
        }
        Turn { job: self.handle(store, event, now), news: setbacks }
    }

    /// While it rests: in a pass, it waits for its end.
    fn next_look(&self) -> Option<Timestamp> {
        self.attention.next().filter(|_| matches!(self.state, State::Resting { .. }))
    }

    fn look(&mut self, store: &mut CalendarStore, now: Timestamp) -> Option<Job> {
        self.attention.looked(now);
        self.handle(store, Event::Asked(Ask::Look), now)
    }

    fn lost_worker(&mut self, store: &mut CalendarStore, why: ServerError, now: Timestamp) {
        store.lose_answers(self.account, now);
        self.state = State::restarted(why, now);
        self.settle();
        self.search = None;
    }
}

impl Syncing {
    /// Steps the state machine on from `event` at `now` as long as what it asks needs no worker.
    fn advance(&mut self, store: &mut CalendarStore, event: Event, now: Timestamp) -> Option<Job> {
        if matches!(event, Event::Refresh | Event::SignedIn) {
            self.read_whole = None;
        }
        let mut event = event;
        loop {
            match step(&mut self.state, event, now) {
                Effect::None | Effect::Changed => return None,
                Effect::List { hurry } => {
                    self.ahead.let_go();
                    self.attention.looked(now);
                    if hurry {
                        store.hurry(self.account, now);
                    }
                    let token = store.account(self.account).and_then(|account| account.list_token.clone());
                    return Some(Job::List { since: token.filter(|_| self.has_read_whole(now)) });
                }
                Effect::Perform => {
                    self.ahead.let_go();
                    let calls = store.claim(self.account, now);
                    if !calls.is_empty() {
                        return Some(Job::Perform(calls));
                    }
                    // Nothing came due after all: done at once.
                    event = Event::Performed;
                }
                Effect::Do(CalendarTask::Read { calendar, page }) => {
                    let held = if page.is_none() { self.ahead.take(calendar, store.listing(calendar)) } else { None };
                    if let Some(held) = held {
                        event = self.take_read(store, held, now);
                        continue;
                    }
                    match read(store, calendar, page, now) {
                        Some(job) => return Some(self.ahead.with_others(job, store, &self.state, now)),
                        // Gone from the list since: nothing left to read of it.
                        None => event = Event::Did(Answer::Read(Progress::Done)),
                    }
                }
                Effect::Do(CalendarTask::Subscribe { remote }) => return Some(Job::Subscribe { remote }),
                Effect::Do(CalendarTask::FindBusy { query }) => return Some(Job::Busy { query }),
            }
        }
    }

    /// Ends what the person waits for that the state machine no longer asks: its account stopped. A
    /// pass over, nothing read ahead is of use, and one that came through has the next read together.
    fn settle(&mut self) {
        match self.state {
            State::Resting { .. } if self.state.synced_at().is_some() => self.ahead = Ahead::new(),
            State::Working { .. } => {}
            _ => self.ahead.let_go(),
        }
        if let Some(search) = &mut self.search {
            search.settle(&self.state);
        }
        for adding in &mut self.adding {
            adding.settle(&self.state);
        }
        if let Some(finding) = &mut self.finding {
            finding.settle(&self.state);
        }
    }

    /// Whether all the service has of the account beside its events was read lately, at `now`. A read
    /// the clock was since set back before may be long ago.
    fn has_read_whole(&self, now: Timestamp) -> bool {
        self.read_whole.is_some_and(|read| read <= now && now < read + WHOLE_EVERY)
    }

    /// The person sees the calendars from `now` on, and what changes there is followed at `pace`; or
    /// they don't, for none. The job for the worker, when one starts.
    pub fn follow(&mut self, store: &mut CalendarStore, pace: Option<Pace>, now: Timestamp) -> Option<Job> {
        self.attention.turn(pace, now);
        if self.next_look().is_some_and(|next| next <= now) { self.look(store, now) } else { None }
    }

    /// The person sees `window` of the calendars shown at `now`: a calendar of the account not read
    /// yet, as nobody saw it, is read, and each for what of `window` lies before the horizon, as far
    /// as it wasn't since Ore opened. One the last full pass couldn't read waits for the next. The
    /// job for the worker, when one starts.
    pub fn see(&mut self, store: &mut CalendarStore, window: Window, now: Timestamp) -> Option<Job> {
        let shown = self.shown(store);
        let failed: Vec<CalendarId> = self.state.unread().iter().map(|(calendar, _)| *calendar).collect();
        let is_new = |id: &CalendarId| store.listing(*id) == Some(&Listing::Unread) && !failed.contains(id);
        let new: Vec<CalendarId> = shown.iter().copied().filter(is_new).collect();
        let first = if new.is_empty() { None } else { self.handle(store, Event::Asked(Ask::Shown(new)), now) };
        let reading: Vec<(CalendarId, Window)> = looking_back(&self.state).collect();
        let wanted = self.past.wanted(&shown, window, now, &reading);
        let back = if wanted.is_empty() { None } else { self.handle(store, Event::Asked(Ask::LookBack(wanted)), now) };
        first.or(back)
    }

    /// The person asked the account's calendar service at `now` for the events its search finds
    /// for each of `words`: each calendar of the account they see is searched for each, in place of
    /// an earlier search. The job for the worker, when one starts.
    pub fn search(&mut self, store: &mut CalendarStore, words: Vec<String>, now: Timestamp) -> Option<Job> {
        let searches = self
            .shown(store)
            .into_iter()
            .flat_map(|calendar| words.iter().map(move |words| (calendar, words.clone())))
            .collect();
        self.search = Some(Search::new(words));
        self.handle(store, Event::Asked(Ask::Search(searches)), now)
    }

    /// How the last search of the account's calendar service stands, when it asked for `words`.
    pub fn searched(&self, words: &[String]) -> Option<Searched> {
        self.search.as_ref().filter(|search| search.is_for(words)).map(Search::searched)
    }

    /// What the person is shown of it beside the calendars themselves: where it stands, the
    /// calendars the last full pass couldn't read, and how the last search stands.
    pub fn standing(&self) -> impl PartialEq + use<> {
        (self.state.status(), self.state.unread().to_vec(), self.search.as_ref().map(Search::searched))
    }

    /// The person asked at `now` for the calendar the account's service knows by `remote` on its
    /// list. The job for the worker, when one starts.
    pub fn add(&mut self, store: &mut CalendarStore, remote: String, now: Timestamp) -> Option<Job> {
        self.adding.push(Adding::new(remote.clone()));
        self.handle(store, Event::Asked(Ask::Subscribe(remote)), now)
    }

    /// How adding each calendar the person asked for ended, since it was last asked, each by the id
    /// they gave: the store's calendar on the list, or why it isn't there. Those still being added
    /// are followed on.
    pub fn take_added(&mut self) -> Vec<(String, Result<CalendarId, ServerError>)> {
        self.adding.extract_if(.., |adding| adding.ended().is_some()).filter_map(Adding::into_ended).collect()
    }

    /// The person asked at `now` when the people of `query` are busy, in place of what they asked
    /// before. The job for the worker, when one starts.
    pub fn find_busy(&mut self, store: &mut CalendarStore, query: BusyQuery, now: Timestamp) -> Option<Job> {
        self.finding = Some(Finding::new(query.clone()));
        self.handle(store, Event::Asked(Ask::FindBusy(query)), now)
    }

    /// How the last time the person asked when people are busy ended, once it has: what they asked,
    /// and when each is busy or why that isn't known. Given once.
    pub fn take_busy(&mut self) -> Option<(BusyQuery, Result<BusyTimes, ServerError>)> {
        self.finding.take_if(|finding| finding.ended().is_some())?.into_ended()
    }

    /// The account's calendars the person sees, that its full passes read.
    fn shown(&self, store: &CalendarStore) -> Vec<CalendarId> {
        let shown = |id: &CalendarId| store.calendar(*id).is_some_and(Calendar::is_shown);
        store.to_read(self.account).into_iter().filter(shown).collect()
    }

    /// Takes the account as its service has it into `store`: its calendar list, and its colours and
    /// settings when they were given.
    fn take_account(&self, store: &mut CalendarStore, read: AccountRead) {
        store.apply_calendar_list(self.account, read.calendars);
        if let Some(palette) = read.palette {
            store.set_palette(self.account, palette);
        }
        if let Some(settings) = read.settings {
            store.set_settings(self.account, settings);
        }
    }

    /// Takes the calendar asked for by `remote`, as the account's list has it now, into `store`, or
    /// why it isn't there: how the job went. It is read next when it shows.
    fn take_subscribed(
        &mut self,
        store: &mut CalendarStore,
        remote: &String,
        result: Result<Box<Calendar>, ServerError>,
    ) -> Event {
        let (answer, event) = match result {
            Ok(calendar) => {
                let id = store.take_added(self.account, *calendar);
                let read = store.to_read(self.account).contains(&id).then_some(id);
                (Ok(id), Event::Did(Answer::Subscribed(read)))
            }
            Err(error) => (Err(error.clone()), Event::Failed(error)),
        };
        for adding in self.adding.iter_mut().filter(|adding| adding.is_for(remote)) {
            adding.answered(answer.clone());
        }
        event
    }

    /// Takes when the people `query` asked about are busy, or why that isn't known: how the job went.
    /// What the person moved on from is let go.
    fn take_found(&mut self, query: &BusyQuery, result: Result<BusyTimes, ServerError>) -> Event {
        let event = match &result {
            Ok(_) => Event::Did(Answer::FoundBusy),
            Err(error) => Event::Failed(error.clone()),
        };
        if let Some(finding) = self.finding.as_mut().filter(|finding| finding.is_for(query)) {
            finding.answered(result);
        }
        event
    }

    /// Takes what reading a calendar's page came to into `store` at `now`: how the job went.
    fn take_read(&mut self, store: &mut CalendarStore, read: Read, now: Timestamp) -> Event {
        let Read { calendar, read, result } = read;
        match result {
            Ok(events) => self.take_events(store, calendar, read, events, now),
            Err(error) => Event::Failed(error),
        }
    }

    /// Takes a page of `calendar`'s events, read by `read`, into `store` at `now`: where reading
    /// the calendar stands after it. A token that ran out has the calendar read whole again, from
    /// [`HORIZON`] back; a stretch of its past read to the end isn't asked for again.
    fn take_events(
        &mut self,
        store: &mut CalendarStore,
        calendar: CalendarId,
        read: EventRead,
        events: EventsRead,
        now: Timestamp,
    ) -> Event {
        let (events, removed, next) = match events {
            EventsRead::Page { events, removed, next } => (events, removed, next),
            EventsRead::Expired => {
                store.begin_rereading(calendar, now - HORIZON);
                return Event::Did(Answer::Read(Progress::More { page: None }));
            }
        };
        let (listing, progress) = match next {
            Next::Page(token) => (None, Progress::More { page: Some(Page { read, token: Some(token) }) }),
            Next::End { token } => match read.listing_after(token) {
                Ok(listing) => {
                    if let EventRead::Past(stretch) = read {
                        self.past.read(calendar, stretch);
                    }
                    (listing, read.ended())
                }
                Err(error) => return Event::Failed(error),
            },
        };
        store.apply_events(EventPage { calendar, events, removed, listing });
        Event::Did(Answer::Read(progress))
    }
}

/// The job that reads a page of `calendar`'s events at `now`: the one `page` names, or the first
/// of the read its listing calls for. A read of it whole, after a first look at its weeks or once
/// its token ran out, notes what it lists for its end to take out what it doesn't: what went
/// meanwhile, which no token will tell of. Each try at it starts over. None for a calendar no
/// longer listed.
fn read(store: &mut CalendarStore, calendar: CalendarId, page: Option<Page>, now: Timestamp) -> Option<Job> {
    let shown = Box::new(store.calendar(calendar)?.clone());
    if let Some(Page { read, token }) = page {
        return Some(Job::Read { calendar: shown, read, page: token });
    }
    match *store.listing(calendar)? {
        Listing::Glimpsed => store.begin_rereading(calendar, now - HORIZON),
        Listing::Rereading { since } => store.begin_rereading(calendar, since),
        Listing::Unread | Listing::Read { .. } => {}
    }
    let read = EventRead::of(store.listing(calendar)?, now);
    Some(Job::Read { calendar: shown, read, page: None })
}

/// Takes the service's answers to the calls handed over into `store` at `now`, adding to
/// `setbacks` the changes that didn't go through: how the job went.
fn take_answers(store: &mut CalendarStore, performed: Performed, setbacks: &mut Vec<Setback>, now: Timestamp) -> Event {
    for (call, outcome) in performed.answers {
        setbacks.extend(store.answer(&call, outcome, now));
    }
    match performed.failure {
        Some(error) => Event::Failed(error),
        None => Event::Performed,
    }
}

#[cfg(test)]
mod tests;

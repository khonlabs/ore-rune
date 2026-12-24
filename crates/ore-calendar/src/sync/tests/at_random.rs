//! An account's calendar syncing through whatever may happen to it, in orders drawn at random: the
//! person asking for things, the clock moving on or set back, the way to the service closing and
//! opening, and each job's answer coming, good or bad, whenever it does. A run that goes wrong says
//! the seed it was drawn from and what happened in it.

use jiff::{SignedDuration, Timestamp};
use ore_core::ServerError;
use ore_core::sync::{Status, step};

use super::{HOME, WORK, at, offline, old_month, refused};
use crate::CalendarId;
use crate::busy::BusyQuery;
use crate::sync::{Answer, Ask, CalendarTask, Effect, Event, EventRead, Page, Progress, State};

/// Draws numbers from a seed, the same ones each time (xorshift).
struct Dice(u64);

impl Dice {
    fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % count as u64).unwrap()
    }
}

/// A calendar being added by its id, numbered so that each is another.
fn remote(number: usize) -> String {
    format!("team{number}@group.calendar.google.com")
}

struct Run {
    state: State,
    now: Timestamp,
    /// The job with the worker.
    job: Option<Effect>,
    /// The calendars the person asked to add, until the service is asked for each or the
    /// account stops.
    adding: Vec<String>,
    asked: usize,
    log: Vec<String>,
}

impl Run {
    /// Hears `event` now, and starts the job it asks for: only ever one, and only while there is one
    /// is the account at work.
    fn hear(&mut self, event: Event) {
        let effect = step(&mut self.state, event.clone(), self.now);
        self.log.push(format!("{} {event:?} -> {effect:?}", self.now));
        if !matches!(effect, Effect::None | Effect::Changed) {
            assert_eq!(self.job, None, "two jobs at once\n{}", self.history());
            if let Effect::Do(CalendarTask::Subscribe { remote }) = &effect {
                self.adding.retain(|adding| adding != remote);
            }
            self.job = Some(effect);
        }
        assert_eq!(matches!(self.state, State::Working { .. }), self.job.is_some(), "{}", self.history());
        if self.state.stopped_for().is_some() {
            // The person was told they aren't added.
            self.adding.clear();
        }
        match self.state.next_tick() {
            Some(next) => {
                let longest = SignedDuration::from_hours(6);
                assert!(next <= self.now + longest || self.job.is_some(), "waits too long\n{}", self.history());
            }
            None => assert!(
                self.job.is_some() || matches!(self.state, State::SignedOut),
                "nothing would move it on\n{}",
                self.history()
            ),
        }
    }

    /// The job with the worker is answered: as it should be, or by a failure when `fails` says.
    fn answer(&mut self, dice: &mut Dice, fails: bool) {
        let Some(job) = self.job.take() else { return };
        if fails && dice.below(4) == 0 {
            let error = match dice.below(6) {
                0 => ServerError::RateLimited("Too many requests.".to_owned()),
                1 => ServerError::SignInRefused("Not allowed.".to_owned()),
                2 => ServerError::NoCredentials,
                3 => refused(),
                _ => offline(),
            };
            return self.hear(Event::Failed(error));
        }
        self.hear(match job {
            Effect::List { .. } => Event::Listed([WORK, HOME, CalendarId(3)][..dice.below(4)].to_vec()),
            Effect::Perform => Event::Performed,
            Effect::Do(CalendarTask::Read { page, .. }) => match dice.below(4) {
                0 => {
                    let read = page.map_or(EventRead::Changes("sync-1".to_owned()), |page| page.read);
                    Event::Did(Answer::Read(Progress::More {
                        page: Some(Page { read, token: Some("page-2".to_owned()) }),
                    }))
                }
                1 => Event::Did(Answer::Read(Progress::Later)),
                _ => Event::Did(Answer::Read(Progress::Done)),
            },
            Effect::Do(CalendarTask::Subscribe { .. }) => {
                Event::Did(Answer::Subscribed((dice.below(2) == 0).then_some(CalendarId(4))))
            }
            Effect::Do(CalendarTask::FindBusy { .. }) => Event::Did(Answer::FoundBusy),
            Effect::None | Effect::Changed => unreachable!("no job"),
        });
    }

    /// Something happens that no job is behind.
    fn happen(&mut self, dice: &mut Dice) {
        let event = match dice.below(13) {
            0 => Event::Due,
            1 => Event::Refresh,
            2 => Event::SignedIn,
            3 => Event::Reconnect,
            4 => Event::Asked(Ask::Invited),
            5 => Event::Asked(Ask::Look),
            6 => Event::Asked(Ask::LookBack(vec![(WORK, old_month(1)), (HOME, old_month(2))])),
            7 => Event::Asked(Ask::Search(vec![(WORK, "kickoff".to_owned()), (HOME, "kickoff".to_owned())])),
            8 => {
                self.asked += 1;
                self.adding.push(remote(self.asked));
                Event::Asked(Ask::Subscribe(remote(self.asked)))
            }
            9 => {
                let people = vec![format!("guest{}@example.com", dice.below(9))];
                Event::Asked(Ask::FindBusy(BusyQuery { people, window: old_month(0) }))
            }
            10 => Event::Asked(Ask::Shown(vec![HOME, CalendarId(3)])),
            11 => {
                self.now -= SignedDuration::from_hours(24);
                Event::Tick
            }
            _ => {
                self.now += SignedDuration::from_secs(i64::try_from(dice.below(600)).unwrap());
                Event::Tick
            }
        };
        self.hear(event);
    }

    fn history(&self) -> String {
        self.log.join("\n")
    }
}

#[test]
fn whatever_happens_one_job_runs_at_a_time_and_something_always_moves_it_on() {
    for seed in 1..=400_u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let state = State::new(at(0));
        let mut run =
            Run { state, now: at(0), job: None, adding: Vec::new(), asked: 0, log: vec![format!("seed {seed}")] };
        for _ in 0..200 {
            if dice.below(2) == 0 { run.answer(&mut dice, true) } else { run.happen(&mut dice) }
        }
        // The service does as it is asked from here on, and only the clock moves.
        run.hear(Event::SignedIn);
        let mut steps = 0;
        while !matches!((&run.state, run.state.status()), (State::Resting { .. }, Status::Updated(Some(_)))) {
            steps += 1;
            assert!(steps < 400, "it never comes to rest\n{}", run.history());
            if run.job.is_some() {
                run.answer(&mut dice, false);
            } else {
                run.now = run.now.max(run.state.next_tick().unwrap());
                run.hear(Event::Tick);
            }
        }
        assert_eq!(run.adding, [""; 0], "asked to be added, and never was\n{}", run.history());
    }
}

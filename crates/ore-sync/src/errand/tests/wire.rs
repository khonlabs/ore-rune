//! The way to a web service, which may fail one request, or close Ore as it asks one.

use std::sync::{Arc, Mutex, PoisonError};

use ore_net::{FetchError, Http, Progress, Request, Response};

use super::{Ore, World};

/// What becomes of a request.
#[derive(Clone, Copy, Debug)]
pub(super) enum Fate {
    /// It never gets there.
    Lost,
    /// It does, and is done, and its answer never comes.
    Unanswered,
    /// It is answered with this status, nothing done.
    TurnedBack(u16),
    /// It is answered with this status, though done.
    DoneWith(u16),
    /// Something on the way answers in the service's place, with a page of its own.
    Intercepted,
}

/// Everything that keeps an answer from coming, or says it will do better later.
const FATES: [Fate; 8] = [
    Fate::Lost,
    Fate::Unanswered,
    Fate::TurnedBack(429),
    Fate::TurnedBack(500),
    Fate::TurnedBack(503),
    Fate::DoneWith(500),
    Fate::DoneWith(503),
    Fate::Intercepted,
];

/// What happens on the way.
#[derive(Clone, Copy, Debug)]
struct Break {
    /// To which request from now on, by its number.
    at: usize,
    fate: Fate,
    /// To how many in a row.
    times: usize,
    /// Whether Ore is closed then: nothing it asks after gets there.
    closes_ore: bool,
}

/// The way to `service`.
pub(super) struct Wire {
    service: Arc<dyn Http>,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    /// How many requests were asked since the break was set.
    asked: usize,
    breaks: Option<Break>,
}

impl Wire {
    pub(super) fn to(service: Arc<dyn Http>) -> Arc<Self> {
        Arc::new(Self { service, state: Mutex::default() })
    }

    /// Whether Ore was closed as it asked something, since last asked: it is open again, and every
    /// request gets there.
    pub(super) fn closed_ore(&self) -> bool {
        self.with(|state| state.breaks.take_if(|broken| broken.closes_ore && state.asked >= broken.at).is_some())
    }

    fn set(&self, breaks: Break) {
        self.with(|state| *state = State { asked: 0, breaks: Some(breaks) });
    }

    fn with<T>(&self, does: impl FnOnce(&mut State) -> T) -> T {
        does(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// What comes of a request the service `answers`.
    fn meet<T: From<Response>>(&self, answers: impl FnOnce() -> Result<T, FetchError>) -> Result<T, FetchError> {
        let fate = self.with(|state| {
            state.asked += 1;
            let broken = state.breaks?;
            if state.asked < broken.at {
                None
            } else if state.asked < broken.at + broken.times {
                Some(broken.fate)
            } else {
                broken.closes_ore.then_some(Fate::Lost)
            }
        });
        let answer = |status, content_type: &str, body: &str| {
            let (content_type, body) = (Some(content_type.to_owned()), body.as_bytes().to_vec());
            Ok(T::from(Response { status, content_type, retry_after: None, body }))
        };
        let failing =
            |status| answer(status, "application/json", r#"{"error":{"code":"Busy","message":"Backend Error"}}"#);
        match fate {
            None => answers(),
            Some(Fate::Lost) => Err(FetchError::Unreachable("offline".to_owned())),
            Some(Fate::Unanswered) => {
                answers()?;
                Err(FetchError::Unanswered("reset".to_owned()))
            }
            Some(Fate::TurnedBack(status)) => failing(status),
            Some(Fate::DoneWith(status)) => {
                answers()?;
                failing(status)
            }
            Some(Fate::Intercepted) => answer(200, "text/html", "<!DOCTYPE html><title>Blocked</title>"),
        }
    }
}

impl Http for Wire {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        self.meet(|| self.service.send(request))
    }

    fn upload(&self, request: &Request) -> Result<Progress, FetchError> {
        self.meet(|| self.service.upload(request))
    }
}

/// Sends a message through what `opens`, the way `wire` names failing at each request in turn, once and
/// for a while, and Ore being closed as it asks it or not, for as long as there are any: what `went` makes
/// of each.
pub(super) fn breaks_at_each_request<W: World>(
    opens: impl Fn() -> Ore<W>,
    wire: impl Fn(&W) -> &Wire,
    mut went: impl FnMut(Ore<W>, &str),
) {
    for at in 1.. {
        for fate in FATES {
            for (times, closes_ore) in [(1, false), (4, false), (20, false), (1, true)] {
                let mut ore = opens();
                let breaks = Break { at, fate, times, closes_ore };
                wire(&ore.world).set(breaks);
                ore.send(Vec::new());
                ore.go_on();
                let asked = wire(&ore.world).with(|state| state.asked);
                went(ore, &format!("{breaks:?}"));
                if asked < at {
                    assert!(at > 3, "it broke at some");
                    return;
                }
            }
        }
    }
}

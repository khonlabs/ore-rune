//! Keeping Ore's accounts in step with their servers, and sending their mail. A [`Session`] is what
//! Ore asks of a server, whatever kind it is, and a [`Transport`] what sends through it: each
//! provider gives its own ([`imap`] with [`smtp`], [`gmail`], [`graph`], the [`demo`] server). A connection that
//! signs in with a password reads it from the system's credential store ([`Credentials`]) each
//! time, and an account is signed in to before it is added, or its password kept ([`sign_in`]);
//! people sign in to Google on its page ([`google`]), through a client of their choosing, and to Outlook
//! on Microsoft's ([`graph`]), through the client Ore is there, and the refresh token is kept in the same
//! store ([`google::GoogleGrant`], [`RefreshToken`]). An
//! account's worker holds its session and does one [`Job`] at a time ([`run`]). Beside it, a
//! [`Watch`] waits for the server to say what changes, unasked. [`Syncing`] stands between the
//! account's state machine ([`ore_core::sync`]) and the store: what each job takes from the store,
//! and what its result does to it. An [`Errand`] does the same for one message on its way out.
//!
//! Nothing here touches the disk, the screen or the clock: the app runs the workers and the timers,
//! and gives the requests that keep to an API's quota the time ([`Timer`], [`quota`]).

#![forbid(unsafe_code)]

pub mod calendar;
mod credentials;
pub mod demo;
#[cfg(test)]
mod dice;
mod digest;
mod errand;
pub mod gmail;
pub mod google;
pub mod google_calendar;
pub mod graph;
pub mod imap;
#[cfg(test)]
mod in_step;
mod job;
mod kept;
pub mod quota;
mod reach;
mod searching;
mod session;
mod sign_in;
pub mod smtp;
mod standing;
mod syncing;
mod transport;
mod watch;
mod web;

pub use calendar::{CalendarSession, CallError, EventsRead, Next};
pub use credentials::{Credentials, RefreshToken};
pub use errand::{Errand, Report, Upshot};
pub use job::{
    Answer, Done, DoubtAnswer, DoubtReply, Job, Listing, Performed, ReadBack, Reply, Reread, SaveAnswer, SaveReply, run,
};
pub use kept::{Kept, Turn};
pub use quota::Timer;
pub use session::{Answered, Fate, Session};
pub use sign_in::sign_in;
pub use syncing::{News, Older, Syncing};
pub use transport::{Prepared, ReadyMessage, SendError, Settled, Sought, Transport, Unfinished};
pub use watch::{Pace, Unwatched, Watch, WatchHandle};

use ore_core::ServerError;
use ore_net::stream::ConnectError;

/// A server that couldn't be reached, or not privately, stops everything until it can.
fn unreachable(error: ConnectError) -> ServerError {
    ServerError::Unavailable(error.to_string())
}

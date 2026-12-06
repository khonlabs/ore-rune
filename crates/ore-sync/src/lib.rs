//! Keeping Ore's accounts in step with their servers. A [`Session`] is what Ore asks of a server,
//! whatever kind it is: each provider gives its own (the [`demo`] server for now). An account's
//! worker holds its session and does one [`Job`] at a time ([`run`]). [`Syncing`] stands between
//! the account's state machine ([`ore_core::sync`]) and the store: what each job takes from the
//! store, and what its result does to it.
//!
//! Nothing here touches the disk, the screen or the clock: the app runs the workers and the timers.

#![forbid(unsafe_code)]

pub mod demo;
mod job;
mod session;
mod syncing;

pub use job::{Answer, Done, Job, Listing, Performed, ReadBack, Reply, run};
pub use session::{Session, Synced};
pub use syncing::{Syncing, Turn};

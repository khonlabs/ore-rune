//! What Ore takes with a great deal to show, a frame at a time and with nothing drawn on a screen: years
//! of mail ([`mail`]), large pages, letters and pictures ([`pages`]), and a full calendar ([`calendar`]).
//! Each prints what it measured and checks nothing, so it runs only when asked for, at the speed of a
//! release:
//!
//! `cargo test --profile release-quick -p ore-desktop scale -- --ignored --nocapture --test-threads 1`

mod calendar;
mod mail;
mod pages;

use std::time::{Duration, Instant};

use rune::Runtime;

use super::App;

/// How many times each thing is done, for the middle one and the slowest to be told.
const TIMES: usize = 24;

/// Does `what` once, and tells how long it took.
fn once<T>(name: &str, what: impl FnOnce() -> T) -> T {
    let started = now();
    let made = what();
    tell(name, &[now() - started]);
    made
}

/// Does `what` in the window [`TIMES`] times, letting what it began come to rest after each, and tells how
/// long each took.
fn times(rt: &mut Runtime<App>, name: &str, mut what: impl FnMut(&mut Runtime<App>, usize)) {
    let took: Vec<Duration> = (0..TIMES)
        .map(|nth| {
            let started = now();
            measured(rt, nth, &mut what);
            let took = now() - started;
            rest(rt);
            took
        })
        .collect();
    tell(name, &took);
}

/// Lets what the window began come to rest.
fn rest(rt: &mut Runtime<App>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

/// Does `what` once: never inlined, so a profile tells it from the frames that follow.
#[inline(never)]
fn measured(rt: &mut Runtime<App>, nth: usize, what: &mut impl FnMut(&mut Runtime<App>, usize)) {
    what(rt, nth);
}

fn tell(name: &str, took: &[Duration]) {
    let mut took: Vec<f64> = took.iter().map(|took| took.as_secs_f64() * 1000.0).collect();
    took.sort_by(f64::total_cmp);
    let (middle, slowest) = (took[took.len() / 2], took[took.len() - 1]);
    if took.len() == 1 {
        println!("{name:>28}  {middle:8.2} ms");
    } else {
        println!("{name:>28}  {middle:8.2} ms  slowest {slowest:8.2} ms");
    }
}

fn now() -> Instant {
    rune::time::now()
}

//! The open scope's mail at a glance: what heads the page while no message is open. It greets the
//! person, shows the people whose mail waits as a strip of their faces, says in one figure how
//! much mail waits, draws the week's mail a bar a day and counts the rest ([`Glance`]). A press on
//! a face opens the newest of that person's mail as a press on its card would
//! ([`OverviewHost::open`]).
//!
//! It hides and reorders nothing: the board under it still shows every message.

#![forbid(unsafe_code)]

mod hero;
mod people;
mod week;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use ore_core::glance::{DAYS, Days, Glance};
use ore_core::{MailStore, Message, MessageId, Scope};
use ore_ui::face::Face;
use ore_ui::{Scheme, display, format, space};
use rune::{El, Image, Selector, col, row, text};
use rune_kit::Kit;

/// The narrowest the greeting gets before the people step under it rather than stand beside it.
const GREETING_LEAST: f32 = 40.0 * space::GRID;

/// What the overview needs from the app that embeds it.
pub trait OverviewHost: 'static {
    fn store(&self) -> &MailStore;
    /// What the board under the overview shows: the mail it sums up.
    fn scope(&self) -> Scope;
    fn overview(&self) -> &Overview;
    /// Opens `message` in the reader, as a press on its row in the list does.
    fn open(&mut self, message: MessageId);
    /// The logo of the company `email` writes from, where one is to be had and the person shows
    /// them: its face shows it in place of the sender's initials.
    fn logo(&self, email: &str) -> Option<&Image>;
}

/// The overview's own state.
#[derive(Default)]
pub struct Overview {
    /// The open scope at a glance, kept until the store, the scope or the day changes.
    glance: Selector<Glance>,
}

/// The open scope at a glance, over the week that ends today. Counted once per change to the
/// store, however many parts of the page ask.
pub fn glance<H: OverviewHost>(host: &H) -> Rc<Glance> {
    counted(host, week())
}

/// The week that ends today, a day at a time.
fn week() -> Days {
    format::last_days::<DAYS>(format::now())
}

fn counted<H: OverviewHost>(host: &H, days: Days) -> Rc<Glance> {
    let (store, scope) = (host.store(), host.scope());
    host.overview().glance.get_or_compute((scope, store.revision(), days), || Glance::of(store, scope, days))
}

/// The addresses of the senders whose faces the overview shows, for the host to have their logos
/// ready ([`OverviewHost::logo`]).
pub fn faces<H: OverviewHost>(host: &H) -> Vec<&str> {
    let store = host.store();
    let glance = glance(host);
    people::shown(&glance).filter_map(|id| store.message(id)).map(|message| message.from.email.as_str()).collect()
}

/// The head of the page: the day and a greeting, across from them the people whose mail waits,
/// then the scope at a glance. As tall as it is: the page it heads scrolls it away with the rest.
pub fn view<H: OverviewHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let days = week();
    let glance = counted(host, days);
    // The people beside the greeting where the page has room for both.
    let head = row()
        .w_full()
        .gap(space::MD)
        .flex_wrap()
        .items_end()
        .child(greeting(host, k).grow(1.0).flex_basis(GREETING_LEAST).min_w(0.0))
        .children(people::view(host, &glance, scheme));
    col().key("overview").w_full().gap(space::LG).child(head).child(hero::view(host, &glance, days, scheme))
}

/// The day it is, over a greeting for the part of it, by name where the person gave one.
fn greeting<H: OverviewHost>(host: &H, k: &Kit) -> El {
    let now = format::now();
    let day =
        text(format::full_day(now).to_uppercase()).key("overview-day").font(display::eyebrow(k)).color(k.c.text_faint);
    let part = format::part_of_day(now).greeting();
    let says = match greeted(host.store()) {
        Some(name) => format!("{part}, {name}"),
        None => part.to_owned(),
    };
    let hello =
        text(says).key("overview-greeting").font(display::banner(k)).color(k.c.text_base).role("heading").truncate();
    col().gap(space::XS).child(day).child(hello)
}

/// What to call the person: the first of the names they send mail under, from their first account.
fn greeted(store: &MailStore) -> Option<&str> {
    store.accounts().first()?.display_name.split_whitespace().next()
}

/// The face of `message`'s sender, `size` points across, ringed where `ringed`.
fn face<H: OverviewHost>(host: &H, message: &Message, size: f32, ringed: bool, scheme: &Scheme) -> El {
    let from = &message.from;
    Face::new(&from.initials())
        .tint(scheme.tint_of(&from.email))
        .logo(host.logo(&from.email))
        .size(size)
        .ringed(ringed)
        .build(scheme)
}

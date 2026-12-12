//! The open scope's mail at a glance: what stands beside the list while no message is open, where
//! an empty pane would otherwise say only that nothing is chosen. It greets the person, says in
//! one figure how much mail waits, draws the week's mail a bar a day and counts the rest
//! ([`Glance`]), and points into the list: the people whose mail waits, a card each in their own
//! colour, what the person flagged to come back to, and the files that came lately. A press on
//! any of them opens its message as a press on its row would ([`OverviewHost::open`]).
//!
//! It hides and reorders nothing: the list beside it still shows every message.

#![forbid(unsafe_code)]

mod files;
mod hero;
mod kept;
mod listing;
mod people;
mod week;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use ore_core::glance::{DAYS, Days, Glance};
use ore_core::{MailStore, Message, MessageId, Scope};
use ore_ui::face::Face;
use ore_ui::{Scheme, display, format, space};
use rune::{El, Image, ScrollSpec, Selector, col, el, row, text};
use rune_kit::Kit;

/// The widest the page's column runs: a hero and two lists side by side read well, and no wider.
const MEASURE: f32 = 104.0 * space::GRID;
/// The least a list is wide before the two stand one over the other rather than side by side.
const LIST_LEAST: f32 = 36.0 * space::GRID;

/// What the overview needs from the app that embeds it.
pub trait OverviewHost: 'static {
    fn store(&self) -> &MailStore;
    /// What the list beside the overview shows: the mail it sums up.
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
    let shown = people::shown(&glance).chain(kept::shown(&glance));
    shown.filter_map(|id| store.message(id)).map(|message| message.from.email.as_str()).collect()
}

/// The page: a greeting, the hero, who wrote, then what was kept beside what came with files,
/// each only while there is any.
pub fn view<H: OverviewHost>(host: &H, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let days = week();
    let glance = counted(host, days);
    let lists = [kept::view(host, &glance, scheme), files::view(host, &glance, scheme)];
    // Side by side where the page has room for two, each as wide as the other.
    let lists = row()
        .w_full()
        .flex_wrap()
        .items_start()
        .gap(space::LG)
        .children(lists.into_iter().flatten().map(|list| list.grow(1.0).flex_basis(LIST_LEAST).min_w(0.0)));
    let page = col()
        .w_full()
        .max_w(MEASURE)
        .px(space::LG)
        .pt(space::LG)
        .pb(space::XL)
        .gap(space::LG)
        .child(greeting(host, k))
        .child(hero::view(host, &glance, days, scheme))
        .children(people::view(host, &glance, scheme))
        .child(lists);
    // Centred in a pane wider than the page reads well in.
    let beside = || el().grow(1.0).a11y_hidden();
    let centred = row().w_full().child(beside()).child(page).child(beside());
    col().key("overview").w_full().h_full().min_h(0.0).scroll(ScrollSpec::default()).child(centred)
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
        text(says).key("overview-greeting").font(display::title(k)).color(k.c.text_base).role("heading").truncate();
    col().w_full().gap(space::XS).child(day).child(hello)
}

/// What to call the person: the first of the names they send mail under, from their first account.
fn greeted(store: &MailStore) -> Option<&str> {
    store.accounts().first()?.display_name.split_whitespace().next()
}

/// A part of the page: `title` over `content`, and beside the title how many of its kind there
/// are.
fn section(k: &Kit, key: &'static str, title: &str, count: usize, content: El) -> El {
    let heading = row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .child(text(title.to_owned()).font(display::heading(k)).color(k.c.text_base).role("heading"))
        .child(text(count.to_string()).key(format!("{key}-count")).font(display::heading(k)).color(k.c.text_faint));
    col().key(key).w_full().gap(space::SM + space::XS).child(heading).child(content)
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

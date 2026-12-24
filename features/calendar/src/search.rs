//! The calendar's search: a field at the head of the sidebar and, while it holds words, the events
//! they find in place of the page. Those coming up come first, the soonest at the top, then those
//! past, the latest at the top, each under the day it starts. A press shows the event on its day
//! and ends the search; so does moving the calendar to another page. Return and ↓ in the field go
//! on to what it finds, where the arrows go from one to the next, Return shows it and Escape goes
//! back to the field; there Escape empties it, and leaves it once it is empty. The button beside it
//! opens Search Options ([`options`]), a form that writes into it. The calendar services can be
//! asked for more, older events among them ([`services`]).

use std::rc::Rc;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use ore_calendar::event::EventId;
use ore_calendar::layout::days_of;
use ore_calendar::occurrence::Occurrence;
use ore_calendar::search::{Found, Index, service_searches};
use ore_calendar::store::CalendarStore;
use ore_core::search::SearchQuery;
use ore_ui::widgets::{empty_state, empty_state_with_actions};
use ore_ui::{Scheme, icons, space, surface};
use rune::{El, FocusGroupAxis, Key, KeyEvent, Selector, TextEdit, Tx, col, row, text};
use rune_kit::{Kit, TextInput};

use crate::header::reveal;
use crate::listing::MEASURE;
use crate::pen::Pen;
use crate::{CalendarHost, listing, when};

mod options;
mod services;

pub(crate) use options::{Options, open as open_options};

/// The field's height: a regular control's, as the mail list's search field is.
const HEIGHT: f32 = 4.0 * space::GRID;

/// What the search field holds, and the events its words find.
#[derive(Default)]
pub(crate) struct Search {
    field: TextEdit,
    /// The events made ready to search, kept while they stay as they are: what it folds of them for
    /// one search the next finds folded.
    index: Selector<Index>,
    /// Kept until the words, the events, the minute or the zone change.
    found: Selector<Found>,
    /// What the calendar services' searches are asked for, for the field's words.
    service_words: Selector<Vec<String>>,
    /// The form beside the field that writes into it.
    options: Options,
}

impl Search {
    /// Whether the field holds words, whose events show in place of the page.
    pub(crate) fn is_on(&self) -> bool {
        !self.field.text.trim().is_empty()
    }

    /// Holds `words` in the field, as if typed there.
    pub(crate) fn search_for(&mut self, words: &str) {
        self.field.replace_text(words);
    }

    /// Puts the person in the field, what it holds chosen.
    pub(crate) fn focus(&mut self) {
        self.field.focused = true;
        self.field.set_selection(0, self.field.text.len());
    }

    /// Empties the field, leaving the person where they were: the page shows again.
    pub(crate) fn end(&mut self) {
        self.field.clear();
    }

    /// What the calendar services' searches are asked for, for the field's words.
    fn service_words(&self) -> Rc<Vec<String>> {
        let text = self.field.text.as_str();
        self.service_words.get_or_compute(text, || service_searches(&SearchQuery::parse(text)))
    }

    /// The events the field's words find in `store`, as of `now` in `zone`; invitations the
    /// person declined only where `declined`, as the page shows them.
    fn found(&self, store: &CalendarStore, now: Timestamp, zone: &TimeZone, declined: bool) -> Rc<Found> {
        let key = (store.revision(), self.field.text.as_str(), now, zone.iana_name(), declined);
        self.found.get_or_compute(key, || {
            let index = self.index.get_or_compute(store.revision(), || store.search_index());
            index.search(&SearchQuery::parse(&self.field.text), now, zone, declined)
        })
    }
}

/// The key of the list of what the search finds.
const RESULTS: &str = "calendar-search-results";

/// Shows what other words find from the first of it, however far down the last words' list was
/// scrolled.
fn show_from_top(tx: &mut Tx) {
    tx.scroll_to_y(RESULTS, 0.0);
}

/// The search field, as wide as the sidebar it heads but for Search Options' button beside it,
/// whose form hangs in `layer` while it is open.
pub(crate) fn field<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let edit = &host.calendar_half().search.field;
    let mut input = TextInput::new(edit)
        .placeholder("Search Events")
        .label("Search events")
        .leading_icon(&icons::SEARCH)
        .spellcheck(false)
        .width(None)
        .height(HEIGHT);
    if !edit.text.is_empty() {
        input = input
            .clear_button()
            .clear_button_label("Clear Search")
            .on_action(|host: &mut H, _| host.calendar_half_mut().search.end());
    }
    let input = input
        .on_edit(|host: &mut H| &mut host.calendar_half_mut().search.field)
        .on_change(|_: &mut H, tx: &mut Tx| show_from_top(tx))
        .on_key(key::<H>)
        .on_submit(|host: &mut H, tx: &mut Tx| {
            if !enter_results(host, tx) {
                tx.blur();
            }
        })
        .build(&scheme.kit)
        .key("calendar-search");
    row()
        .w_full()
        .gap(space::XS)
        .center_y()
        .child(col().grow(1.0).min_w(0.0).child(input))
        .child(options::popover(host, scheme, layer))
}

/// Escape empties the field, or, empty, leaves it; ↓ goes on to what the search finds, as Return
/// does.
fn key<H: CalendarHost>(host: &mut H, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.shift {
        return false;
    }
    match ev.key {
        Key::Down => return enter_results(host, tx),
        Key::Escape if host.calendar_half().search.field.text.is_empty() => tx.blur(),
        Key::Escape => host.calendar_half_mut().search.end(),
        _ => return false,
    }
    true
}

/// Gives the keyboard to the first event the search finds, for the arrows to go on from and Return
/// to show. False when it finds none.
fn enter_results<H: CalendarHost>(host: &H, tx: &mut Tx) -> bool {
    if !host.calendar_half().is_searching() {
        return false;
    }
    let found = found(host);
    let Some(first) = found.coming.first().or(found.past.first()) else { return false };
    let first = result_key(&first.id());
    // However far down the list is scrolled: it is built, then focused.
    tx.scroll_into_view(first.clone());
    tx.focus_when_shown(first, true);
    true
}

/// The events the search finds now.
fn found<H: CalendarHost>(host: &H) -> Rc<Found> {
    let half = host.calendar_half();
    half.search.found(host.calendars(), half.now(), half.zone(), host.calendar_choices().declined)
}

/// The key of event `id` in the list of what the search finds.
fn result_key(id: &EventId) -> String {
    format!("calendar-found-{}", when::event_key(id))
}

/// The events the search finds, coming then past, or word that none were found.
pub(crate) fn view<H: CalendarHost>(host: &H, scheme: &Scheme) -> El {
    let half = host.calendar_half();
    let found = found(host);
    let foot = services::foot(host, scheme);
    if found.is_empty() {
        let title = format!("No Events Match “{}”", half.search.field.text.trim());
        let detail = "Events on the calendars shown were searched.";
        let empty = match foot {
            Some(foot) => empty_state_with_actions(&scheme.kit, &title, detail, foot),
            None => empty_state(&scheme.kit, &title, detail),
        };
        return empty.key("calendar-search-empty");
    }
    let mut lines = Vec::new();
    for (part, occurrences) in [(Part::Coming, &found.coming), (Part::Past, &found.past)] {
        if !occurrences.is_empty() {
            lines.push(Line::Heading(part));
        }
        let mut last_day = None;
        for occurrence in occurrences {
            let (day, _) = days_of(&occurrence.time, half.zone());
            if last_day.replace(day) != Some(day) {
                lines.push(Line::Day(part, day));
            }
            lines.push(Line::Event(occurrence.clone(), day));
        }
    }
    if foot.is_some() {
        lines.push(Line::Foot);
    }
    listing::page::<H>(RESULTS.to_owned(), lines, scheme)
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .focus_group_wrap(false)
        .on_escape(|host: &mut H, _: &mut Tx| host.calendar_half_mut().focus_search())
}

/// The two parts of what a search finds.
#[derive(Clone, Copy)]
enum Part {
    Coming,
    Past,
}

impl Part {
    const fn title(self) -> &'static str {
        match self {
            Self::Coming => "Coming Up",
            Self::Past => "Past",
        }
    }

    const fn key(self) -> &'static str {
        match self {
            Self::Coming => "calendar-search-coming",
            Self::Past => "calendar-search-past",
        }
    }
}

/// A line of what a search finds: what heads a part of it, the day the events after it start on, an
/// event and its day, or what the services are asked, under the rest.
enum Line {
    Heading(Part),
    Day(Part, Date),
    Event(Occurrence, Date),
    Foot,
}

impl listing::Line for Line {
    fn key(&self) -> String {
        match self {
            Self::Heading(part) => part.key().to_owned(),
            // Today may be in both parts.
            Self::Day(part, day) => format!("{}-{day}", part.key()),
            Self::Event(occurrence, _) => result_key(&occurrence.id()),
            Self::Foot => "calendar-search-foot".to_owned(),
        }
    }

    fn is_heading(&self) -> bool {
        matches!(self, Self::Heading(_))
    }

    fn height(&self, k: &Kit) -> Option<f32> {
        match self {
            Self::Heading(_) => Some(k.ty.ui_medium.line_height + 2.0 * space::SM),
            Self::Day(..) => Some(k.ty.small.line_height + space::SM + space::XS),
            Self::Event(occurrence, _) => Some(listing::event_height(occurrence, k)),
            Self::Foot => None,
        }
    }

    fn draw<H: CalendarHost>(&self, host: &H, scheme: &Scheme) -> El {
        let k = &scheme.kit;
        match self {
            Self::Heading(part) => surface::tile(k, row().w_full().px(space::MD).py(space::SM))
                .child(text(part.title()).font(k.ty.ui_medium).color(k.c.text_base)),
            &Self::Day(_, day) => day_line(day, host.calendar_half().browsing().today(), scheme),
            Self::Event(occurrence, day) => {
                let (id, day) = (occurrence.id(), *day);
                listing::on_page(&Pen::new(host, scheme), occurrence, day).focusable(true).press_on_return().on_press(
                    move |host: &mut H, tx: &mut Tx| {
                        reveal(host, id.clone(), day);
                        // To the event picked, not to the control before the list it was in.
                        tx.blur();
                    },
                )
            }
            // Within the events' measure.
            Self::Foot => row()
                .w_full()
                .px(space::SM)
                .child(col().w_full().max_w(MEASURE).center().py(space::MD).children(services::foot(host, scheme))),
        }
    }
}

/// The day a run of events found starts on, its year said when it isn't this year's.
fn day_line(day: Date, today: Date, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let mut said = when::weekday_and_date(day);
    if day.year() != today.year() {
        said = format!("{said} {}", day.year());
    }
    text(said)
        .font(k.ty.small)
        .color(k.c.text_muted)
        .px(space::MD)
        .pt(space::SM)
        // Clear of the ring around the event under it.
        .pb(space::XS)
}

#[cfg(test)]
mod tests;

//! Where the person is in the calendar: the view, the day it is made around, the event picked in it
//! and whether its details show, a day of the month or the year listed beside it, and the month the
//! sidebar shows. The app holds it rather than a view, so switching to mail and back finds the
//! calendar where it was.

use jiff::civil::Date;
use ore_calendar::event::EventId;
use ore_calendar::grid::month_start;

use crate::page::{Kind, Page, Weeks};

/// The event picked, which keys and the Event menu act on, and whether its details show beside it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Picked {
    #[default]
    Nothing,
    Event(EventId),
    /// Picked, its details showing beside it.
    Details(EventId),
}

/// What lies beside the view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Aside {
    /// Nothing: the view has the whole width.
    #[default]
    Nothing,
    /// The events of a day the month or the year shows, listed in full: the month folds a crowded
    /// day's away, and the year draws none.
    Day(Date),
}

/// The calendar as the person is browsing it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Browsing {
    /// The page shown, made around the day the person went to.
    page: Page,
    today: Date,
    /// The event picked: one drawn on the page, as a step to another page lets it go.
    picked: Picked,
    aside: Aside,
    /// The month the sidebar shows, its first day, when the person browsed it away from the page's
    /// own: the page moving brings it back.
    month: Option<Date>,
}

impl Browsing {
    /// The calendar on `today`, in `kind`, its weeks made as `weeks` says.
    pub fn new(kind: Kind, today: Date, weeks: Weeks) -> Self {
        let page = Page::new(kind, today, weeks);
        Self { page, today, picked: Picked::Nothing, aside: Aside::Nothing, month: None }
    }

    pub fn kind(&self) -> Kind {
        self.page.kind()
    }

    /// The day the page is made around: the one the person went to.
    pub fn anchor(&self) -> Date {
        self.page.anchor()
    }

    pub fn today(&self) -> Date {
        self.today
    }

    pub fn weeks(&self) -> Weeks {
        self.page.weeks()
    }

    /// The page the view draws.
    pub fn page(&self) -> &Page {
        &self.page
    }

    pub fn picked(&self) -> Option<&EventId> {
        match &self.picked {
            Picked::Nothing => None,
            Picked::Event(id) | Picked::Details(id) => Some(id),
        }
    }

    /// The event whose details show.
    pub fn details(&self) -> Option<&EventId> {
        match &self.picked {
            Picked::Details(id) => Some(id),
            Picked::Nothing | Picked::Event(_) => None,
        }
    }

    pub fn aside(&self) -> &Aside {
        &self.aside
    }

    /// The month the sidebar shows, its first day: the page's, unless the person browsed another.
    pub fn month(&self) -> Date {
        self.month.unwrap_or_else(|| month_start(self.anchor(), 0))
    }

    /// Shows the month `months` on from the one the sidebar shows, back when negative, leaving the
    /// page where it is.
    pub fn browse_month(&mut self, months: i32) {
        self.month = Some(month_start(self.month(), months));
    }

    /// Shows `kind`, around the same day.
    /// - Returns: whether it was another view, for the host to keep the new one.
    pub fn show(&mut self, kind: Kind) -> bool {
        if kind == self.kind() {
            return false;
        }
        self.set_page(Page::new(kind, self.anchor(), self.weeks()));
        self.leave_page();
        true
    }

    /// Goes to `day`, in the same view. A page of the same days keeps the event picked on it;
    /// another lets it go, as it may not draw it: a day of the month after, on the month's page,
    /// is on the page of that month.
    pub fn go_to(&mut self, day: Date) {
        let page = Page::new(self.kind(), day, self.weeks());
        if page.days() != self.page.days() {
            self.picked = Picked::Nothing;
        }
        self.aside = Aside::Nothing;
        self.set_page(page);
    }

    /// Moves `steps` pages on, back when negative: a day, a week, a month, a year or the
    /// schedule's run of days at a time.
    pub fn step(&mut self, steps: i32) {
        if steps != 0 {
            self.set_page(self.page.stepped(steps));
            self.leave_page();
        }
    }

    /// Follows the person scrolling the month or the year: `top` is the first day in sight now, and
    /// `middle` the one halfway down, whose month, or year, the page is of. What is picked and
    /// listed stays.
    pub fn scroll_to(&mut self, top: Date, middle: Date) {
        self.set_page(self.page.scrolled_to(top, middle));
    }

    /// Shows the event `id` that starts on `day`, picked, its details open. The month and the year
    /// don't draw every event, so they give way to the day, as does a week without its weekends
    /// for an event on one.
    pub fn reveal(&mut self, id: EventId, day: Date) {
        let kind = match self.kind() {
            Kind::Month | Kind::Year => Kind::Day,
            Kind::Week if !Page::new(Kind::Week, day, self.weeks()).contains(day) => Kind::Day,
            kind @ (Kind::Day | Kind::Week | Kind::Schedule) => kind,
        };
        self.set_page(Page::new(kind, day, self.weeks()));
        self.aside = Aside::Nothing;
        self.picked = Picked::Details(id);
    }

    /// Picks `id`, or nothing, its details closed.
    pub fn pick(&mut self, id: Option<EventId>) {
        self.picked = id.map_or(Picked::Nothing, Picked::Event);
    }

    /// Picks `id` in place of the event picked, as the keyboard goes through the page: its details
    /// show if the other's did, as a press on another event shows its.
    pub fn pick_in_turn(&mut self, id: EventId) {
        self.picked = match self.picked {
            Picked::Details(_) => Picked::Details(id),
            Picked::Nothing | Picked::Event(_) => Picked::Event(id),
        };
    }

    /// The event that went by `before` goes by `now`, or is nowhere, since a change to it: the one in
    /// hand stays so, its details open as they were.
    pub(crate) fn rename(&mut self, before: &EventId, now: Option<&EventId>) {
        if self.picked() == Some(before) {
            match now {
                Some(now) => self.pick_in_turn(now.clone()),
                None => self.pick(None),
            }
        }
    }

    /// Picks `id` and opens its details.
    pub fn open(&mut self, id: EventId) {
        self.picked = Picked::Details(id);
    }

    /// Closes the details, the event staying picked.
    /// - Returns: whether they showed.
    pub fn close_details(&mut self) -> bool {
        match std::mem::take(&mut self.picked) {
            Picked::Details(id) => {
                self.picked = Picked::Event(id);
                true
            }
            picked => {
                self.picked = picked;
                false
            }
        }
    }

    /// Lists the events of `day` beside the month or the year; nothing beside another view.
    pub fn list_day(&mut self, day: Date) {
        if matches!(self.kind(), Kind::Month | Kind::Year) {
            self.aside = Aside::Day(day);
        }
    }

    pub fn close_aside(&mut self) {
        self.aside = Aside::Nothing;
    }

    /// The day is now `today`, as the clock says: the page stays where the person put it.
    /// - Returns: whether it was another day.
    pub fn set_today(&mut self, today: Date) -> bool {
        let changed = today != self.today;
        self.today = today;
        changed
    }

    /// Makes weeks as `weeks` says from now on, after the person chose so in Settings: a page it gives
    /// other days is another one; what is picked and listed on any other stays.
    pub fn set_weeks(&mut self, weeks: Weeks) {
        if weeks != self.weeks() {
            let page = self.page.with_weeks(weeks);
            if page.days() != self.page.days() {
                self.leave_page();
            }
            self.set_page(page);
        }
    }

    /// Puts `page` up, the sidebar's month going back to its.
    fn set_page(&mut self, page: Page) {
        self.page = page;
        self.month = None;
    }

    /// Another page is up: what was picked or listed on the one left goes with it.
    fn leave_page(&mut self) {
        self.picked = Picked::Nothing;
        self.aside = Aside::Nothing;
    }
}

#[cfg(test)]
mod tests;

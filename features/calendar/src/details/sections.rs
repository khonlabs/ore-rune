//! The parts of an event's details, top to bottom, and the buttons under them.

use std::rc::Rc;

use jiff::SignedDuration;
use jiff::tz::TimeZone;
use ore_calendar::calendar::Calendar;
use ore_calendar::describe;
use ore_calendar::event::{Attendee, ReminderMethod, Response};
use ore_calendar::notes;
use ore_calendar::occurrence::Occurrence;
use ore_calendar::time::zone_named;
use ore_calendar::words::ANSWERS;
use ore_core::document::{Destination, Href, Text};
use ore_ui::prose::{self, TextScale};
use ore_ui::widgets::{avatar, selectable};
use ore_ui::{Scheme, icons, space};
use rune::{Color, El, Icon, Link, LinkPaint, Span, Tx, col, el, icon, rich, row, text};
use rune_kit::{
    Button, ButtonVariant, Callout, ControlSize, IconButton, IconButtonVariant, Link as TextLink, SegmentedControl,
};

use super::{KEY, press, words};
use crate::CalendarHost;
use crate::actions::{self, Actions, address};
use crate::look::{Answer, Look, calendar_tint};

/// The guests listed until the person asks for them all.
const GUESTS_SHOWN: usize = 8;
/// How long before an event starts its call's button stands out.
const STARTS_SOON: SignedDuration = SignedDuration::from_mins(10);
/// The marks beside a part's lines.
const MARK: f32 = 14.0;
/// The square of the event's colour by its title, and the dot of its calendar's.
const SQUARE: f32 = 12.0;
const DOT: f32 = space::SM;

/// What the details are drawn from.
pub(super) struct Details<'a, H> {
    pub host: &'a H,
    pub occurrence: &'a Occurrence,
    pub calendar: Option<&'a Calendar>,
    pub look: Look,
    /// What the person may do with it: none should its calendar be gone.
    pub actions: Option<Actions>,
    /// The person's zone.
    pub zone: &'a TimeZone,
    pub scheme: &'a Scheme,
}

impl<H: CalendarHost> Details<'_, H> {
    /// The parts the event has, top to bottom: what it is and when, that it isn't saved, then, when
    /// the person may read them, how to join its call, where it is, who is coming, its notes and its
    /// files; then its calendar and its reminders.
    pub(super) fn sections(&self) -> Vec<El> {
        let mut sections: Vec<El> = [self.header()].into_iter().chain(self.unsaved()).collect();
        if self.look.readable {
            let readable = [self.join(), self.location(), self.guests(), self.notes(), self.attachments()];
            sections.extend(readable.into_iter().flatten());
        }
        sections.extend([self.calendar(), self.reminders()].into_iter().flatten());
        sections
    }

    /// What is under the details, while there is any: whether the person is going, when they were
    /// invited, then the buttons that edit it, duplicate it, email the guests, delete it and show it
    /// on its calendar's own pages.
    pub(super) fn footer(&self) -> Option<El> {
        let k = &self.scheme.kit;
        let mut parts = Vec::new();
        if let Some(answer) = self.actions.as_ref().and_then(|actions| actions.answer) {
            parts.push(self.going(answer));
        }
        let buttons = self.buttons();
        if buttons.len() > 1 {
            parts.push(row().w_full().px(space::SM).py(space::XS).gap(space::XS).center_y().children(buttons));
        }
        (!parts.is_empty()).then(|| {
            col()
                .key(format!("{KEY}-footer"))
                .w_full()
                .border_sides([0.5, 0.0, 0.0, 0.0], k.c.border_muted)
                .children(parts)
        })
    }

    /// Whether the person is going: Yes, Maybe or No, their answer picked once they gave one.
    fn going(&self, answer: Response) -> El {
        let k = &self.scheme.kit;
        let picked = ANSWERS.iter().position(|&(_, each)| each == answer);
        let labels = ANSWERS.map(|(label, _)| label);
        let id = self.occurrence.id();
        let choice = SegmentedControl::new(&labels, picked)
            .label("Going?")
            .fit()
            .on_pick(move |host: &mut H, picked: usize, _: &mut Tx| {
                if let Some(&(_, response)) = ANSWERS.get(picked) {
                    actions::respond(host, &id, response);
                }
            })
            .build(k)
            .key(format!("{KEY}-going"));
        row()
            .w_full()
            .px(space::MD)
            .py(space::SM)
            .gap(space::SM)
            .center_y()
            .child(text("Going?").font(k.ty.ui_medium).color(k.c.text_base).a11y_hidden())
            .child(el().grow(1.0))
            .child(choice)
    }

    /// The buttons along the bottom, a gap between those that change it and the one that opens it
    /// elsewhere.
    fn buttons(&self) -> Vec<El> {
        let k = &self.scheme.kit;
        let event = &self.occurrence.event;
        let id = self.occurrence.id();
        let mut buttons = Vec::new();
        let actions = self.actions.as_ref();
        if actions.is_some_and(|actions| actions.may_edit) {
            let id = id.clone();
            let edit = IconButton::new(&icons::EDIT)
                .variant(IconButtonVariant::GhostMuted)
                .label("Edit Event")
                .help("Edit Event")
                .on_press(move |host: &mut H| {
                    actions::edit(host, &id);
                })
                .build(k)
                .key(format!("{KEY}-edit"));
            buttons.push(edit);
        }
        if actions.is_some_and(|actions| actions.may_duplicate) {
            let id = id.clone();
            let duplicate = IconButton::new(&icons::DUPLICATE)
                .variant(IconButtonVariant::GhostMuted)
                .label("Duplicate Event")
                .help("Duplicate Event")
                .on_press(move |host: &mut H| {
                    actions::duplicate(host, &id);
                })
                .build(k)
                .key(format!("{KEY}-duplicate"));
            buttons.push(duplicate);
        }
        if actions.is_some_and(|actions| actions.email.is_some()) {
            let id = id.clone();
            let email = IconButton::new(&icons::MAIL)
                .variant(IconButtonVariant::GhostMuted)
                .label("Email Guests")
                .help("Email Guests")
                .on_press(move |host: &mut H| {
                    actions::email_guests(host, &id);
                })
                .build(k)
                .key(format!("{KEY}-email"));
            buttons.push(email);
        }
        if actions.is_some_and(|actions| actions.may_delete) {
            let delete = IconButton::new(&icons::TRASH)
                .variant(IconButtonVariant::GhostMuted)
                .label("Delete Event")
                .help("Delete Event")
                .on_press(move |host: &mut H| {
                    actions::delete(host, &id);
                })
                .build(k)
                .key(format!("{KEY}-delete"));
            buttons.push(delete);
        }
        buttons.push(el().grow(1.0));
        if let Some(link) = event.link.as_deref().and_then(Href::parse) {
            let open = IconButton::new(&icons::OPEN_OUTSIDE)
                .variant(IconButtonVariant::GhostMuted)
                .label("Open in Google Calendar")
                .help("Open in Google Calendar")
                .on_press(move |host: &mut H, tx: &mut Tx| host.open_link(&link, tx))
                .build(k)
                .key(format!("{KEY}-open"));
            buttons.push(open);
        }
        buttons
    }

    /// Its colour, its title, when it is, how it repeats and the zone it keeps, when that isn't
    /// the person's.
    fn header(&self) -> El {
        let look = &self.look;
        let k = &self.scheme.kit;
        let event = &self.occurrence.event;
        let style = prose::heading(k, 3, TextScale::ACTUAL);
        let title =
            text(look.title.clone()).key(format!("{KEY}-title")).font(style).color(k.c.text_base).wrap_anywhere();
        let mut title = selectable(k, title);
        if look.answer == Answer::Declined {
            title = title.strike(0, look.title.len(), None);
        }
        let today = self.host.calendar_half().browsing().today();
        let when = ore_calendar::words::when(&self.occurrence.time, self.zone, today);
        let mut lines = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(space::XS)
            .child(title)
            .child(text(when).key(format!("{KEY}-when")).font(k.ty.ui).color(k.c.text_muted).wrap());
        if let Some(repeats) = describe::repeats(event, &self.series_zone()) {
            lines = lines.child(self.marked(&icons::REPEAT, repeats).key(format!("{KEY}-repeats")));
        }
        let start = self.occurrence.time.window(self.zone).start;
        if let Some(zone) = words::own_zone(&self.occurrence.time, start, self.zone) {
            lines = lines.child(self.marked(&icons::GLOBE, zone).key(format!("{KEY}-zone")));
        }
        let square =
            el().size(SQUARE, SQUARE).radius(k.radius.xs).fill(look.tint).mt(beside(style.line_height, SQUARE));
        row().w_full().items_start().gap(space::SM).child(square).child(lines)
    }

    /// That its service refused to save the person's change to it, and why, with the ways out: until
    /// one is taken, what shows is here alone.
    fn unsaved(&self) -> Option<El> {
        let k = &self.scheme.kit;
        let (request, why) = self.host.calendars().unsaved(&self.occurrence.id())?;
        let again = Button::new("Try Again")
            .control_size(ControlSize::Small)
            .on_press(move |host: &mut H| host.retry_change(request))
            .build(k)
            .key(format!("{KEY}-save-again"));
        let discard = Button::new("Discard")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |host: &mut H, tx: &mut Tx| host.discard_change(request, tx))
            .build(k)
            .key(format!("{KEY}-discard"));
        let title = self.calendar.map_or("Not saved".to_owned(), |to| format!("Not saved to {}", to.title()));
        let said = Callout::warning().title(title).description(why).action(again).action(discard);
        Some(said.build(k).key(format!("{KEY}-unsaved")))
    }

    /// The button that joins its video call, standing out from shortly before it starts until it
    /// ends; the call's address under it, and the numbers to dial in by.
    fn join(&self) -> Option<El> {
        let k = &self.scheme.kit;
        let conference = self.occurrence.event.conference.as_ref()?;
        let link = conference.video_link()?;
        let now = self.host.calendar_half().now();
        let window = self.occurrence.time.window(self.zone);
        let soon = now.duration_until(window.start) < STARTS_SOON && window.end > now;
        let variant = if soon { ButtonVariant::Submit } else { ButtonVariant::Neutral };
        let address = words::call_address(&link);
        let pressed = link.clone();
        let button = Button::new(words::join(conference))
            .icon(&icons::VIDEO)
            .variant(variant)
            .help(link.as_str())
            .on_press(move |host: &mut H, tx: &mut Tx| press(host, &pressed, [], tx))
            .build(k)
            .key(format!("{KEY}-join"));
        let mut section = col()
            .key(format!("{KEY}-call"))
            .w_full()
            .items_start()
            .gap(space::XS)
            .child(button)
            .child(selectable(k, text(address).font(k.ty.small).color(k.c.text_muted).truncate()));
        for entry in conference.phone_entry_points() {
            section = section.child(match Href::parse(&entry.uri) {
                Some(link) if link.destination() == Destination::Phone => {
                    let number = words::phone_number(entry).to_owned();
                    let pin = words::pin(entry).map(|pin| format!(", {pin}"));
                    self.link_in(&icons::PHONE, number, link, k.ty.small, pin)
                }
                _ => self.marked(&icons::PHONE, words::phone(entry)),
            });
        }
        Some(section)
    }

    /// Where it is: a link to a web page, a mail address or a phone number, else the place in words,
    /// the addresses written out among them links, and a button that shows it on a map.
    fn location(&self) -> Option<El> {
        let k = &self.scheme.kit;
        let location = self.occurrence.event.location.trim();
        if location.is_empty() {
            return None;
        }
        let key = format!("{KEY}-location");
        // An address with words after it is a place that says more than where its link goes.
        let alone = |link: &Href| link.destination() != Destination::Web || !location.contains(char::is_whitespace);
        if let Some(link) = Href::parse(location).filter(alone) {
            let (mark, shown) = match link.destination() {
                Destination::Web => (&icons::LINK, link.host().unwrap_or_else(|| location.to_owned())),
                Destination::Mail => (&icons::MAIL, words::address(location)),
                Destination::Phone => (&icons::PHONE, words::address(location)),
            };
            return Some(self.link(mark, shown, link).key(key));
        }
        let place = Rc::new(notes::linked(location));
        let mut line = row()
            .key(key)
            .w_full()
            .items_start()
            .gap(space::SM)
            .child(self.mark(&icons::PLACE, k.ty.ui))
            .child(self.written(place.clone()).key(format!("{KEY}-place")).grow(1.0).min_w(0.0));
        if let Some(map) = words::map_of(&words::to_look_for(&place)) {
            let open = IconButton::new(&icons::MAP)
                .variant(IconButtonVariant::GhostMuted)
                .label("Open in Maps")
                .help("Open in Maps")
                .on_press(move |host: &mut H, tx: &mut Tx| host.open_link(&map, tx))
                .build(k)
                .key(format!("{KEY}-map"));
            line = line.child(open);
        }
        Some(line)
    }

    /// Who is invited and how they answered, the first few until the person asks for them all: rooms
    /// left out, and only where the organizer lets guests see each other, or the person is the
    /// organizer.
    fn guests(&self) -> Option<El> {
        let k = &self.scheme.kit;
        let event = &self.occurrence.event;
        let people: Vec<&Attendee> = event.attendees.iter().filter(|attendee| !attendee.resource).collect();
        if people.is_empty() || !(event.guest_permissions.can_see_other_guests || event.is_organizer()) {
            return None;
        }
        let summary = text(words::guests(&people)).font(k.ty.small_medium).color(k.c.text_muted);
        let mut section = col().key(format!("{KEY}-guests")).w_full().gap(space::SM).child(summary);
        let unfolded = self.host.calendar_half().unfolded_guests.as_ref().is_some_and(|id| self.occurrence.is(id));
        let shown = if unfolded { people.len() } else { GUESTS_SHOWN };
        section = section.children(people.iter().take(shown).map(|person| self.guest(person)));
        let folds = people.len().checked_sub(GUESTS_SHOWN).filter(|rest| *rest > 0);
        Some(section.children(folds.map(|rest| self.guests_fold(rest, unfolded))))
    }

    /// The button under the first guests that lists the `rest`, and puts them away again.
    fn guests_fold(&self, rest: usize, unfolded: bool) -> El {
        let id = self.occurrence.id();
        Button::new(if unfolded { "Show Fewer".to_owned() } else { format!("Show {rest} More") })
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .expanded(unfolded)
            .on_press(move |host: &mut H| {
                host.calendar_half_mut().unfolded_guests = (!unfolded).then(|| id.clone());
            })
            .build(&self.scheme.kit)
            .key(format!("{KEY}-guests-fold"))
            .self_start()
    }

    /// A guest: their initials, their name, whether they organize it or may skip it, and their
    /// answer; their address under the pointer.
    fn guest(&self, person: &Attendee) -> El {
        let k = &self.scheme.kit;
        let mut name = col()
            .grow(1.0)
            .min_w(0.0)
            .child(text(person.display_name().to_owned()).font(k.ty.ui).color(k.c.text_base).truncate());
        let role = if person.organizer {
            Some("Organizer")
        } else if person.optional {
            Some("Optional")
        } else {
            None
        };
        if let Some(role) = role {
            name = name.child(text(role).font(k.ty.caption()).color(k.c.text_muted));
        }
        let mut row = row()
            .w_full()
            .gap(space::SM)
            .center_y()
            .label(format!("{}, {}", person.display_name(), words::answer(person.response)))
            .help(words::who(person))
            .child(avatar(k, &address(person).initials()))
            .child(name);
        if let Some((mark, ink)) = self.answer_mark(person.response) {
            row = row.child(icon(mark, MARK).color(ink).a11y_hidden());
        }
        row
    }

    /// The mark of a guest's answer: a tick, a cross or a question; none while it is awaited.
    fn answer_mark(&self, response: Response) -> Option<(&'static Icon, Color)> {
        let c = &self.scheme.kit.c;
        match response {
            Response::Accepted => Some((&icons::CHECK, c.success.fg)),
            Response::Declined => Some((&icons::CLOSE, c.danger.fg)),
            Response::Tentative => Some((&icons::QUESTION, c.text_muted)),
            Response::NeedsAction => None,
        }
    }

    /// Its notes, as Google Calendar wrote them: their styles kept, their links pressable.
    fn notes(&self) -> Option<El> {
        let notes = self
            .host
            .calendar_half()
            .notes
            .get_or_compute(&self.occurrence.event.details, || notes::read(&self.occurrence.event.details));
        if notes.is_empty() {
            return None;
        }
        Some(self.written(notes).key(format!("{KEY}-notes")))
    }

    /// `words` in lines, their styles kept and their links pressable. An address longer than a line
    /// breaks where the line ends.
    fn written(&self, words: Rc<Text>) -> El {
        let k = &self.scheme.kit;
        let ink = k.c.text_base;
        let mut spans = Vec::with_capacity(words.styles().len() + words.links().len());
        let mut strikes = Vec::new();
        for styled in words.styles() {
            let (range, style) = (&styled.range, styled.style);
            let mut span = Span::new(range.start, range.end);
            if style.bold {
                span = span.bold();
            }
            if style.italic {
                span = span.italic();
            }
            if style.underline {
                span = span.underline(ink);
            }
            if style.code {
                span = span.mono().bg(k.c.surface_weak, space::XS / 2.0);
            }
            if style.strike {
                strikes.push((range.start, range.end, None));
            }
            spans.push(span);
        }
        spans.extend(
            words.links().iter().map(|link| Span::new(link.range.start, link.range.end).underline(k.c.border_strong)),
        );
        let mut element = selectable(k, rich(words.content().to_owned(), spans))
            .font(k.ty.ui)
            .color(ink)
            .wrap_anywhere()
            .strikes(strikes);
        for link in words.links() {
            let href = link.href.as_str();
            element = element
                .link(Link::new(link.range.clone(), href).href(href).help(href).hover(LinkPaint::new().underline(ink)));
        }
        if words.links().is_empty() {
            return element;
        }
        // Each link's id is its address, which reads back as the same link.
        element.on_link(move |host: &mut H, id: &str, tx: &mut Tx| {
            let Some(href) = Href::parse(id) else { return };
            let shown = link_texts(&words, &href);
            press(host, &href, shown, tx);
        })
    }

    /// Its files, each a link where its address may open from an event.
    fn attachments(&self) -> Option<El> {
        let k = &self.scheme.kit;
        let files = &self.occurrence.event.attachments;
        if files.is_empty() {
            return None;
        }
        let mut section = col().key(format!("{KEY}-files")).w_full().gap(space::XS);
        for file in files {
            let title = if file.title.trim().is_empty() { file.link.clone() } else { file.title.clone() };
            section = section.child(match Href::parse(&file.link) {
                Some(link) => self.link(&icons::PAPERCLIP, title, link),
                None => self.marked_in(&icons::PAPERCLIP, title, k.ty.ui, k.c.text_base),
            });
        }
        Some(section)
    }

    /// Its calendar, the others it is on too and, when someone else organizes it, who.
    fn calendar(&self) -> Option<El> {
        let k = &self.scheme.kit;
        let calendar = self.calendar?;
        let store = self.host.calendars();
        let name = row()
            .gap(space::SM)
            .center_y()
            .child(el().size(DOT, DOT).radius(DOT / 2.0).fill(calendar_tint(calendar, k.dark)))
            .child(
                text(calendar.title().to_owned())
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .truncate()
                    .shrink()
                    .help_when_truncated(calendar.title()),
            );
        let mut section = col().key(format!("{KEY}-calendar")).w_full().gap(space::XS).child(name);
        let also_on = self.occurrence.also_on.iter();
        let others: Vec<&str> = also_on.filter_map(|copy| store.calendar(copy.calendar)).map(Calendar::title).collect();
        if !others.is_empty() {
            section = section.child(self.secondary(format!("Also on {}", listed(&others))));
        }
        let event = &self.occurrence.event;
        if let Some(organizer) = event.organizer.as_ref().filter(|_| !event.is_organizer()) {
            section = section.child(self.secondary(format!("Organized by {}", organizer.display_name())));
        }
        Some(section)
    }

    /// When its alerts come, each lead once: an email and an alert at the same time read the same.
    fn reminders(&self) -> Option<El> {
        let event = &self.occurrence.event;
        let all_day = event.time.is_all_day();
        let defaults = self.calendar.map_or(&[][..], |calendar| &calendar.default_reminders);
        let mut leads: Vec<u32> = event
            .reminders
            .effective(defaults, all_day)
            .iter()
            .filter(|reminder| reminder.method == ReminderMethod::Popup)
            .map(|reminder| reminder.minutes)
            .collect();
        leads.sort_unstable();
        leads.dedup();
        if leads.is_empty() {
            return None;
        }
        let lines = leads.into_iter().map(|minutes| self.marked(&icons::BELL, words::reminder(minutes, all_day)));
        Some(col().key(format!("{KEY}-reminders")).w_full().gap(space::XS).children(lines))
    }

    /// The zone the event's series counts in: its own, else its calendar's, else the person's.
    fn series_zone(&self) -> TimeZone {
        let calendar_zone = || self.calendar.and_then(|calendar| calendar.zone.as_deref()).and_then(zone_named);
        self.occurrence.event.time.zone().or_else(calendar_zone).unwrap_or_else(|| self.zone.clone())
    }

    /// A quiet line of `words`, a `mark` before it.
    fn marked(&self, mark: &'static Icon, words: String) -> El {
        let k = &self.scheme.kit;
        self.marked_in(mark, words, k.ty.small, k.c.text_muted)
    }

    /// `words` in `style` and `ink`, a quiet `mark` before them on their first line.
    fn marked_in(&self, mark: &'static Icon, words: String, style: rune::TextStyle, ink: Color) -> El {
        let k = &self.scheme.kit;
        row()
            .w_full()
            .items_start()
            .gap(space::SM)
            .child(self.mark(mark, style))
            .child(selectable(k, text(words).font(style).color(ink).wrap_anywhere().grow(1.0).min_w(0.0)))
    }

    /// A quiet `mark` before words in `style`, on their first line.
    fn mark(&self, mark: &'static Icon, style: rune::TextStyle) -> El {
        icon(mark, MARK).color(self.scheme.kit.c.text_muted).mt(beside(style.line_height, MARK))
    }

    /// A quiet line under the calendar's name.
    fn secondary(&self, words: String) -> El {
        let k = &self.scheme.kit;
        text(words).font(k.ty.small).color(k.c.text_muted).wrap()
    }

    /// A link reading `shown` to `link`, a `mark` before it.
    fn link(&self, mark: &'static Icon, shown: String, link: Href) -> El {
        self.link_in(mark, shown, link, self.scheme.kit.ty.ui, None)
    }

    /// [`Self::link`] in `style`, with quiet words `after` it that aren't part of it: the PIN after
    /// a number to dial in on.
    fn link_in(
        &self,
        mark: &'static Icon,
        shown: String,
        link: Href,
        style: rune::TextStyle,
        after: Option<String>,
    ) -> El {
        let k = &self.scheme.kit;
        let pressed = (link.clone(), shown.clone());
        let words = TextLink::new(shown)
            .font(style)
            .href(link.as_str())
            .help(link.as_str())
            .truncate()
            .on_press(move |host: &mut H, tx: &mut Tx| press(host, &pressed.0, [pressed.1.as_str()], tx))
            .build(k);
        row().w_full().gap(space::SM).center_y().child(icon(mark, MARK).color(k.c.text_muted)).child(
            row()
                .grow(1.0)
                .min_w(0.0)
                .child(words)
                .children(after.map(|after| selectable(k, text(after).font(style).color(k.c.text_muted).nowrap()))),
        )
    }
}

/// What each link in `words` to `href` reads as.
fn link_texts<'t>(words: &'t Text, href: &Href) -> impl Iterator<Item = &'t str> {
    let content = words.content();
    words.links().iter().filter(move |link| link.href == *href).map(move |link| &content[link.range.clone()])
}

/// `names` as a sentence lists them: "Work", "Work and Home", "Work, Home and Family".
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// How far down a mark `height` tall sits to centre on a first line `line_height` tall.
fn beside(line_height: f32, height: f32) -> f32 {
    ((line_height - height) / 2.0).max(0.0)
}

//! The editor, where the person adds an event or changes one: what it is, when, on which calendar,
//! where, who comes, how it reminds them, and how it shows to others. Every rule about what a
//! change does lives in the domain's [`Draft`]; the editor shows the draft and hands it the
//! person's changes.
//!
//! It takes one of two forms ([`Form`]). Beside the page, it holds every field. A new event placed
//! or drawn on the page opens in the quick editor first ([`quick`]), hanging from it: its title,
//! saved at once, or More Options to carry on beside the page.
//!
//! Whether it is open is a state machine ([`Editing`], [`step`]): opening another event, or
//! closing it, with changes made beside the page asks first whether to let them go; the quick
//! editor lets its title go as it closes, as a press elsewhere closes it. Saving asks what the
//! change reaches and who hears of it ([`asking`]); the editor closes once the change is made, and
//! stays open should the person let it go.

pub(crate) mod custom_repeat;
pub(crate) mod find_time;
mod guests;
mod quick;
mod reminders;
mod sections;
mod suggestions;
mod when;

use jiff::civil::{DateTime, Time};
use jiff::tz::TimeZone;
use ore_calendar::draft::{Draft, GuestError};
use ore_calendar::event::EventId;
use ore_calendar::intent::CalendarIntent;
use ore_calendar::repeat::CustomRepeat;
use ore_core::{Address, single_line};
use ore_ui::suggestions::Suggestions;
use ore_ui::widgets::{Answer, Confirm};
use ore_ui::{Scheme, icons, space};
use rune::{El, ScrollSpec, TextEdit, Tx, col, el, row};
use rune_kit::{Button, ButtonVariant, DateFieldState, IconButton, IconButtonVariant, Kit, TimeFieldState};

use crate::{CalendarHost, actions, asking, header, keys, values};
pub(crate) use guests::type_guests;

/// The editor's key; its parts are keyed under it (`calendar-editor-title`).
pub(crate) const KEY: &str = "calendar-editor";
/// How wide it is: room for a date and a time side by side, and a guest's name beside their
/// controls.
const WIDTH: f32 = 43.0 * space::GRID;

/// Whether the editor is open, and on what.
#[derive(Debug, Default)]
pub(crate) enum Editing {
    #[default]
    Closed,
    Open(Box<Editor>),
    /// Asking whether to let go of the changes made in `editor`, before what `then` says.
    Discarding {
        editor: Box<Editor>,
        then: Then,
    },
}

/// What happens once the person lets go of their changes.
#[derive(Debug)]
pub(crate) enum Then {
    Close,
    /// Another event opens in the editor.
    Open(Box<Editor>),
}

/// What the person did.
#[derive(Debug)]
pub(crate) enum Event {
    /// Asked to edit an event, as `editor` holds it.
    Open(Box<Editor>),
    /// Asked to close the editor: Cancel, or Escape.
    Close,
    /// Let their changes go, as asked.
    Discard,
    /// Kept them, as asked.
    Keep,
    /// Saved its event, or deleted it: it closes, asking nothing.
    Done,
    /// Asked for every field of the event in the quick editor: More Options.
    Expand,
}

/// Moves `editing` on by `event`. The event already open opens again as it is, changes and all.
pub(crate) fn step(editing: &mut Editing, event: Event) {
    *editing = match (std::mem::take(editing), event) {
        (Editing::Open(editor), Event::Open(next)) if editor.edits_the_same(&next) => Editing::Open(editor),
        (Editing::Open(editor), Event::Expand) => Editing::Open(Box::new(Editor { form: Form::Beside, ..*editor })),
        (Editing::Open(editor), Event::Open(next)) if editor.asks_to_discard() => {
            Editing::Discarding { editor, then: Then::Open(next) }
        }
        (Editing::Open(editor), Event::Close) if editor.asks_to_discard() => {
            Editing::Discarding { editor, then: Then::Close }
        }
        (Editing::Closed | Editing::Open(_), Event::Open(next)) => Editing::Open(next),
        (Editing::Discarding { editor, .. }, Event::Open(next)) => {
            Editing::Discarding { editor, then: Then::Open(next) }
        }
        (Editing::Open(_), Event::Close) | (_, Event::Done) => Editing::Closed,
        (Editing::Discarding { then: Then::Close, .. }, Event::Discard) => Editing::Closed,
        (Editing::Discarding { then: Then::Open(next), .. }, Event::Discard) => Editing::Open(next),
        (Editing::Discarding { editor, .. }, Event::Keep) => Editing::Open(editor),
        // An answer to a question not asked, as a press that came late: nothing changes.
        (unchanged, Event::Close | Event::Discard | Event::Keep | Event::Expand) => unchanged,
    };
}

/// Where the editor shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    /// Beside the page, with every field.
    Beside,
    /// Hanging from a new event on the page, with its title alone.
    Quick,
}

/// An event in the editor: the draft, and the fields the person edits it in.
#[derive(Debug)]
pub(crate) struct Editor {
    form: Form,
    draft: Draft,
    fields: Fields,
    /// What was wrong with the guests typed, until they are typed again.
    guest_error: Option<GuestError>,
    over: Over,
    /// Whom the guests field suggests for the guest being typed: until the person chooses one, or
    /// sends the list away until the next keystroke.
    suggesting: Option<Suggestions<Address>>,
}

/// What the editor lays over the window beside it.
#[derive(Debug, Default, PartialEq, Eq)]
enum Over {
    #[default]
    Nothing,
    /// One of its menus, open.
    Menu(Menu),
    /// The sheet building a repeat of the person's own, as it is so far.
    CustomRepeat(CustomRepeat),
    /// Find a Time, on the day it shows.
    FindingTime(find_time::FindingTime),
}

impl Editor {
    /// `draft` in the editor in `form`, its times shown on the clocks of `zone`. Its title takes the
    /// keyboard, so the person can write at once, and no letter reaches the calendar's own keys.
    pub(crate) fn new(draft: Draft, form: Form, zone: &TimeZone) -> Self {
        let mut fields = Fields::default();
        fields.show(&draft, zone);
        fields.edit_mut(Field::Title).focused = true;
        Self { form, draft, fields, guest_error: None, over: Over::Nothing, suggesting: None }
    }

    pub(crate) fn draft(&self) -> &Draft {
        &self.draft
    }

    /// Whether closing it would lose anything: a change to the event, or guests typed and not yet
    /// added.
    pub(crate) fn has_changes(&self) -> bool {
        self.draft.has_changes() || !self.fields.edit(Field::Guests).text.trim().is_empty()
    }

    /// Whether closing it, or opening another event in it, asks first whether to let its changes
    /// go: beside the page, where the person may have filled in much; never in the quick editor,
    /// which a press elsewhere closes, as it holds no more than a title.
    fn asks_to_discard(&self) -> bool {
        self.form == Form::Beside && self.has_changes()
    }

    /// Whether Add or Save would save anything: a new event, a change to it, or guests typed and
    /// not yet added, whom saving adds first.
    fn can_save(&self) -> bool {
        self.draft.is_new() || self.has_changes()
    }

    /// Whether `other` edits the same event already there.
    fn edits_the_same(&self, other: &Editor) -> bool {
        self.draft.occurrence().is_some() && self.draft.occurrence() == other.draft.occurrence()
    }

    /// Whether `intent` saves or deletes the event it edits.
    fn is_done_by(&self, intent: &CalendarIntent) -> bool {
        match intent {
            CalendarIntent::Create { event, .. } => self.draft.is_new() && event.remote == self.draft.event().remote,
            CalendarIntent::Update { occurrence, .. }
            | CalendarIntent::Move { occurrence, .. }
            | CalendarIntent::Delete { occurrence, .. } => self.draft.occurrence() == Some(occurrence),
            _ => false,
        }
    }

    /// Changes the draft by `change`, then shows it again in the fields, which it may have changed
    /// beyond the one the person used: a kind's usual title, an end moved with the start.
    fn change(&mut self, zone: &TimeZone, change: impl FnOnce(&mut Draft)) {
        change(&mut self.draft);
        self.fields.show(&self.draft, zone);
    }

    /// Hands the draft what the person wrote in `field`; the guests there wait to be added.
    fn take_words(&mut self, field: Field, zone: &TimeZone) {
        let words = self.fields.edit(field).text.clone();
        self.change(zone, |draft| match field {
            // However a break got into it, a title is on one line.
            Field::Title => draft.set_title(single_line(&words)),
            Field::Location => draft.set_location(words),
            Field::Notes => draft.set_notes(words),
            Field::Decline => draft.set_decline_message(words),
            Field::Place => draft.set_place_name(words),
            Field::Guests => {}
        });
    }

    /// Hands the draft what its fields show and it doesn't have yet: a word an input method is still
    /// composing, a date or a time typed whose field is not yet left.
    fn take_all(&mut self, zone: &TimeZone) {
        for field in Field::ALL {
            if self.fields.edit_mut(field).finish_composition() {
                self.take_words(field, zone);
            }
        }
        self.take_times(zone);
    }

    /// Hands the draft the start and the end as their fields show them.
    fn take_times(&mut self, zone: &TimeZone) {
        self.take_time(Bound::Start, zone);
        self.take_time(Bound::End, zone);
    }

    /// Hands the draft the start or end the person set in its fields, when they show otherwise than
    /// the draft: a date or time typed and not yet committed by leaving its field counts too.
    fn take_time(&mut self, bound: Bound, zone: &TimeZone) {
        let all_day = self.draft.event().time.is_all_day();
        let fields = self.fields.bound(bound);
        let Some(at) = fields.value(all_day) else { return };
        let drafted = match bound {
            Bound::Start => self.draft.starts(zone),
            Bound::End => self.draft.ends(zone),
        };
        if !fields.shows(drafted) {
            self.change(zone, |draft| match bound {
                Bound::Start => draft.set_start(at, zone),
                Bound::End => draft.set_end(at, zone),
            });
        }
    }
}

/// Where the editor's fields are: the open editor's, else ones that keep nothing, for typing
/// that reaches a field once the editor has closed.
#[derive(Debug, Default)]
pub(crate) struct Panel {
    editing: Editing,
    nowhere: Fields,
}

impl Panel {
    /// The event in the editor, also while asking whether to let its changes go.
    pub(crate) fn editor(&self) -> Option<&Editor> {
        match &self.editing {
            Editing::Closed => None,
            Editing::Open(editor) | Editing::Discarding { editor, .. } => Some(editor),
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        !matches!(self.editing, Editing::Closed)
    }

    /// Whether it is open beside the page.
    pub(crate) fn is_beside(&self) -> bool {
        self.editor().is_some_and(|editor| editor.form == Form::Beside)
    }

    /// Whether it is open in its quick form, hanging from a new event on the page.
    pub(crate) fn is_quick(&self) -> bool {
        self.editor().is_some_and(|editor| editor.form == Form::Quick)
    }

    /// The new event the quick editor is open on, as it is so far, to draw on the page where it
    /// will be; None while the quick editor is closed.
    pub(crate) fn quick_event(&self) -> Option<&ore_calendar::event::Event> {
        self.editor().filter(|editor| editor.form == Form::Quick).map(|editor| editor.draft.event())
    }

    /// Closes the quick editor, its title let go, as the page it hangs on moves away or is pressed
    /// elsewhere. False when it wasn't open.
    pub(crate) fn close_quick(&mut self) -> bool {
        let quick = self.is_quick();
        if quick {
            step(&mut self.editing, Event::Close);
        }
        quick
    }

    /// Whether it asks something over the window: whether to let changes go, one of its menus, how
    /// the event repeats, or when its guests are free.
    pub(crate) fn is_asking(&self) -> bool {
        match &self.editing {
            Editing::Closed => false,
            Editing::Open(editor) => editor.over != Over::Nothing,
            Editing::Discarding { .. } => true,
        }
    }

    /// Whether it is open on event `id`.
    pub(crate) fn edits(&self, id: &EventId) -> bool {
        self.editor().is_some_and(|editor| editor.draft.occurrence() == Some(id))
    }

    /// Whether Add or Save would save anything: the editor is open, not asking, on something to
    /// save ([`Editor::can_save`]).
    pub(crate) fn can_save(&self) -> bool {
        matches!(&self.editing, Editing::Open(editor) if editor.can_save())
    }

    /// Answers what is asked over the window as the person leaves the calendar: the changes are
    /// kept, and its menu, sheet or people suggested close as if cancelled.
    pub(crate) fn dismiss(&mut self) {
        step(&mut self.editing, Event::Keep);
        if let Editing::Open(editor) = &mut self.editing {
            editor.over = Over::Nothing;
            editor.suggesting = None;
        }
    }

    /// Whether `intent`, a change about to be made, saves or deletes the event the editor is open
    /// on: it closes once the change is made ([`Panel::done`]).
    pub(crate) fn is_done_by(&self, intent: &CalendarIntent) -> bool {
        self.editor().is_some_and(|editor| editor.is_done_by(intent))
    }

    /// Closes the editor, its event saved or deleted.
    pub(crate) fn done(&mut self) {
        step(&mut self.editing, Event::Done);
    }

    /// Shows when its event is on the clocks of `to`, the person's zone after `from`. A time typed
    /// and not yet taken was meant on the clocks of `from`.
    pub(crate) fn turn_clocks(&mut self, from: &TimeZone, to: &TimeZone) {
        let editors = match &mut self.editing {
            Editing::Closed => [None, None],
            Editing::Open(editor) | Editing::Discarding { editor, then: Then::Close } => [Some(editor), None],
            Editing::Discarding { editor, then: Then::Open(next) } => [Some(editor), Some(next)],
        };
        for editor in editors.into_iter().flatten() {
            editor.take_times(from);
            editor.fields.show(&editor.draft, to);
        }
    }

    /// The fields of the editor shown, for a field to edit: behind the question about its changes
    /// too, which takes the keyboard from one of them.
    fn fields_mut(&mut self) -> &mut Fields {
        match &mut self.editing {
            Editing::Open(editor) | Editing::Discarding { editor, .. } => &mut editor.fields,
            Editing::Closed => {
                self.nowhere = Fields::default();
                &mut self.nowhere
            }
        }
    }
}

/// The fields the person types in, each showing the draft until they change it.
#[derive(Debug, Default)]
struct Fields {
    /// By [`Field`].
    words: [TextEdit; Field::ALL.len()],
    /// By [`Bound`].
    times: [When; 2],
    /// The custom repeat sheet's.
    repeat: custom_repeat::Fields,
}

impl Fields {
    /// Shows `draft` in each field that shows otherwise; the one being typed in shows it already.
    fn show(&mut self, draft: &Draft, zone: &TimeZone) {
        let event = draft.event();
        show(self.edit_mut(Field::Title), &event.title);
        show(self.edit_mut(Field::Location), &event.location);
        show(self.edit_mut(Field::Notes), draft.notes());
        show(self.edit_mut(Field::Decline), sections::decline_message(event).unwrap_or_default());
        show(self.edit_mut(Field::Place), sections::place_label(event).unwrap_or_default());
        self.bound_mut(Bound::Start).show(draft.starts(zone));
        self.bound_mut(Bound::End).show(draft.ends(zone));
    }

    fn edit(&self, field: Field) -> &TextEdit {
        &self.words[field as usize]
    }

    fn edit_mut(&mut self, field: Field) -> &mut TextEdit {
        &mut self.words[field as usize]
    }

    fn bound(&self, bound: Bound) -> &When {
        &self.times[bound as usize]
    }

    fn bound_mut(&mut self, bound: Bound) -> &mut When {
        &mut self.times[bound as usize]
    }
}

/// `edit` showing `text`, its caret kept unless the text changes.
fn show(edit: &mut TextEdit, text: &str) {
    if edit.text != text {
        edit.replace_text(text);
    }
}

/// One of the fields the person types words in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Title,
    Location,
    Notes,
    /// Guests to add, typed and not yet added.
    Guests,
    /// What an out-of-office or focus-time event answers the invitations it declines with.
    Decline,
    /// The name of an office, or of another place, a working-location event says the person works.
    Place,
}

impl Field {
    const ALL: [Self; 6] = [Self::Title, Self::Location, Self::Notes, Self::Guests, Self::Decline, Self::Place];
}

/// The start or the end of the event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bound {
    Start,
    End,
}

/// A day and a time of day, as the fields for the start or the end hold them.
#[derive(Debug, Default)]
struct When {
    day: DateFieldState,
    time: TimeFieldState,
}

impl When {
    /// Shows `at`, unless the fields show it already.
    fn show(&mut self, at: DateTime) {
        let (day, time) = (values::date_value(at.date()), values::time_value(at.time()));
        if self.day.value() != day {
            self.day.set_value(day);
        }
        if self.time.value() != time {
            self.time.set_value(time);
        }
    }

    /// Whether the fields show `at`, to the minute, as they do: an event may start or end at a
    /// second they leave out.
    fn shows(&self, at: DateTime) -> bool {
        self.day.value() == values::date_value(at.date()) && self.time.value() == values::time_value(at.time())
    }

    /// The moment the fields say; an all-day event's day, at its start. None while one is empty.
    fn value(&self, all_day: bool) -> Option<DateTime> {
        let day = values::date(self.day.value()?)?;
        let time = if all_day { Time::midnight() } else { values::time(self.time.value()?)? };
        Some(day.to_datetime(time))
    }
}

/// One of the editor's menus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Kind,
    Repeat,
    Calendar,
    /// The minutes before of the reminder at this place in the event's own.
    Reminder(usize),
    ShowAs,
    Visibility,
    AutoDecline,
    WorkPlace,
}

impl Menu {
    /// What it chooses, as assistive technology names it.
    fn label(self) -> &'static str {
        match self {
            Self::Kind => "Kind",
            Self::Repeat => "Repeat",
            Self::Calendar => "Calendar",
            Self::Reminder(_) => "Notification",
            Self::ShowAs => "Show as",
            Self::Visibility => "Visibility",
            Self::AutoDecline => "Invitations",
            Self::WorkPlace => "Where",
        }
    }

    /// The key of its control.
    fn key(self) -> String {
        let name = match self {
            Self::Kind => "kind",
            Self::Repeat => "repeat",
            Self::Calendar => "calendar",
            Self::Reminder(at) => return format!("{KEY}-reminder-{at}"),
            Self::ShowAs => "show-as",
            Self::Visibility => "visibility",
            Self::AutoDecline => "auto-decline",
            Self::WorkPlace => "work-place",
        };
        format!("{KEY}-{name}")
    }
}

/// Opens the editor in `form` on `draft`: at once, or once the person lets go of the changes made to
/// the event open in it. The details close for it.
pub(crate) fn open<H: CalendarHost>(host: &mut H, draft: Draft, form: Form) {
    let half = host.calendar_half_mut();
    let editor = Editor::new(draft, form, half.zone());
    half.browsing_mut().close_details();
    act(host, Event::Open(Box::new(editor)));
}

/// Closes the editor, once the person lets go of the changes made in it.
pub(crate) fn close<H: CalendarHost>(host: &mut H) {
    act(host, Event::Close);
}

/// Moves the editor on by `event`.
fn act<H: CalendarHost>(host: &mut H, event: Event) {
    step(&mut host.calendar_half_mut().editor.editing, event);
}

/// Saves the event in the editor, as Add or Save does: the guests typed join it first, and while
/// one isn't an address nothing is saved, and the person is taken to the field that says so. What
/// the change reaches, and whether its guests hear of it, is asked first; the editor closes once it
/// is made. False when there is nothing to save.
pub(crate) fn save<H: CalendarHost>(host: &mut H, tx: &mut Tx) -> bool {
    edit(host, |editor, host| {
        editor.take_all(host.calendar_half().zone());
        guests::add_typed(editor, host);
    });
    let Some(editor) = host.calendar_half().editor.editor() else { return false };
    if editor.guest_error.is_some() {
        guests::show_field(tx);
        return false;
    }
    if !editor.draft.can_save() {
        return false;
    }
    let draft = editor.draft.clone();
    asking::act(host, asking::Event::saving(draft));
    true
}

/// Deletes `occurrence`, the event in the editor, asking what deleting asks. One deleted elsewhere
/// meanwhile is gone as the person wants it: the editor closes on it.
fn delete<H: CalendarHost>(host: &mut H, occurrence: &EventId) {
    match host.calendars().occurrence(occurrence) {
        Some(_) => {
            actions::delete(host, occurrence);
        }
        None => host.calendar_half_mut().editor.done(),
    }
}

/// Changes the open editor by `change`, which reads the calendars and the clock through `host`.
fn edit<H: CalendarHost>(host: &mut H, change: impl FnOnce(&mut Editor, &H)) {
    let editing = std::mem::take(&mut host.calendar_half_mut().editor.editing);
    let editing = match editing {
        Editing::Open(mut editor) => {
            change(&mut editor, host);
            Editing::Open(editor)
        }
        other => other,
    };
    host.calendar_half_mut().editor.editing = editing;
}

/// Changes the open editor's draft by `change`, and shows it again.
fn change<H: CalendarHost>(host: &mut H, change: impl FnOnce(&mut Draft, &H)) {
    edit(host, |editor, host| {
        let zone = host.calendar_half().zone().clone();
        editor.change(&zone, |draft| change(draft, host));
    });
}

/// Opens menu `menu` of the editor, or closes it when it is open.
fn toggle_menu<H: CalendarHost>(host: &mut H, menu: Menu) {
    edit(host, |editor, _| {
        editor.over = if editor.over == Over::Menu(menu) { Over::Nothing } else { Over::Menu(menu) };
    });
}

/// Closes the menu open in the editor, if one is.
fn close_menu<H: CalendarHost>(host: &mut H) {
    edit(host, |editor, _| {
        if matches!(editor.over, Over::Menu(_)) {
            editor.over = Over::Nothing;
        }
    });
}

/// The editor beside the page, its menus, sheet and question laid over the window in `layer`; None
/// while it is closed, or open in its quick form, which hangs from its event in `layer` instead.
pub(crate) fn view<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El> {
    let k = &scheme.kit;
    let editor = host.calendar_half().editor.editor()?;
    if editor.form == Form::Quick {
        quick::popover(host, editor, scheme, layer);
        return None;
    }
    let sections = sections::Sections { host, editor, scheme };
    let body = col()
        .key(format!("{KEY}-body"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(space::MD)
        .gap(space::LG)
        .scroll(ScrollSpec::default())
        // Rune brings the line typed on into sight: the field around it, and its ring, come with it.
        .scroll_margin(space::MD)
        .children(sections.all(layer));
    custom_repeat::view(host, editor, k, layer);
    find_time::view(host, editor, scheme, layer);
    discard_dialog::<H>(&host.calendar_half().editor.editing, scheme, layer);
    Some(
        col()
            .key(KEY)
            .w(WIDTH)
            .h_full()
            .role("form")
            .label(if editor.draft.is_new() { "New Event" } else { "Edit Event" })
            .border_sides([0.0, 0.0, 0.0, 0.5], k.c.border_muted)
            // Closing hands the keyboard to New Event, not to the field beside it in the window,
            // so the calendar's keys work again at once.
            .focus_return(header::NEW_EVENT_BUTTON)
            .on_escape(|host: &mut H, _: &mut Tx| close(host))
            .child(body)
            .child(footer(k, buttons(host, editor, k)).key(format!("{KEY}-footer"))),
    )
}

/// What the editor ends in: Delete, for an event already there the person may delete; then Cancel,
/// and Add or Save.
fn buttons<H: CalendarHost>(host: &H, editor: &Editor, k: &Kit) -> Vec<El> {
    let draft = &editor.draft;
    let may_delete = draft.permissions(host.calendars()).delete;
    let delete = draft.occurrence().filter(|_| may_delete).map(|id| delete_button::<H>(id.clone(), k));
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Neutral)
        .on_press(|host: &mut H| close(host))
        .build(k)
        .key(format!("{KEY}-cancel"));
    let says = if draft.is_new() { "Add" } else { "Save" };
    let save = save_button(host, editor, says, k).key(format!("{KEY}-save"));
    delete.into_iter().chain([el().grow(1.0), cancel, save]).collect()
}

/// The button that saves `editor`'s event, which waits for something to save.
fn save_button<H: CalendarHost>(host: &H, editor: &Editor, says: &'static str, k: &Kit) -> El {
    let mut button = Button::new(says).variant(ButtonVariant::Submit).disabled(!editor.can_save()).on_press(
        |host: &mut H, tx: &mut Tx| {
            save(host, tx);
        },
    );
    if let Some(hint) = host.keyboard().hint(&keys::SAVE) {
        button = button.shortcut(hint);
    }
    button.build(k)
}

/// The foot of either form, holding `buttons`.
fn footer(k: &Kit, buttons: Vec<El>) -> El {
    row()
        .w_full()
        .px(space::MD)
        .py(space::SM)
        .gap(space::SM)
        .center_y()
        .border_sides([0.5, 0.0, 0.0, 0.0], k.c.border_muted)
        .children(buttons)
}

fn delete_button<H: CalendarHost>(occurrence: EventId, k: &Kit) -> El {
    IconButton::new(&icons::TRASH)
        .variant(IconButtonVariant::GhostDanger)
        .label("Delete Event")
        .help("Delete Event")
        .on_press(move |host: &mut H| delete(host, &occurrence))
        .build(k)
        .key(format!("{KEY}-delete"))
}

/// Whether to let go of the changes made, while the editor asks. Keeping them is the default.
fn discard_dialog<H: CalendarHost>(editing: &Editing, scheme: &Scheme, layer: &mut Vec<El>) {
    if !matches!(editing, Editing::Discarding { .. }) {
        return;
    }
    Confirm {
        key: &format!("{KEY}-discarding"),
        title: "Discard your changes to this event?".to_owned(),
        body: None,
        go: Answer { says: "Discard Changes", key: &format!("{KEY}-discard"), variant: ButtonVariant::Danger },
        stay: Answer { says: "Keep Editing", key: &format!("{KEY}-keep"), variant: ButtonVariant::Neutral },
        stay_first: true,
    }
    .build(
        &scheme.kit,
        |host: &mut H| act(host, Event::Discard),
        |host: &mut H, _: &mut Tx| act(host, Event::Keep),
        layer,
    );
}

#[cfg(test)]
mod tests;

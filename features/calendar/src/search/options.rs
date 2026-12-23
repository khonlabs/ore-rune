//! Search Options: a form that drops down from the button beside the search field, as Google
//! Calendar's search options drop down from its field. It asks for words, who organized the event
//! or comes to it, words it doesn't have, and the days it happens on from and to ([`Criteria`]).
//! It opens holding what the field asks for; Search, or Return in one of its fields, writes it into
//! the field as the operators the field reads, and closes. Reset empties it. Escape, or a press
//! elsewhere, closes it as it was.

use ore_calendar::search::Criteria;
use ore_ui::{Scheme, icons, space};
use rune::{El, TextEdit, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, DateField, DateFieldState, IconButton, IconButtonVariant, Kit, Placement, Popover, TextInput,
};

use crate::values::{date, date_value, weekday};
use crate::{CalendarHalf, CalendarHost};

/// The popover's key; the button beside the field is its trigger.
pub(crate) const KEY: &str = "calendar-search-options";
/// How wide the form is: a label over each field, and two days side by side.
const WIDTH: f32 = 40.0 * space::GRID;

/// Whether the form is open, and what it holds: made again from the search field each time it
/// opens, as [`GoToDate`](crate::go_to::GoToDate) keeps its month, so its fields always have
/// something to edit.
#[derive(Debug, Default)]
pub(crate) struct Options {
    open: bool,
    form: Form,
}

impl Options {
    pub(crate) fn close(&mut self) {
        self.open = false;
    }
}

/// The form's fields.
#[derive(Debug, Default)]
pub(crate) struct Form {
    words: TextEdit,
    who: TextEdit,
    without: TextEdit,
    from: DateFieldState,
    to: DateFieldState,
}

impl Form {
    /// The form holding `criteria`, its first field taking the keyboard.
    fn of(criteria: &Criteria) -> Self {
        let text = |words: &str| {
            let mut edit = TextEdit::default();
            edit.replace_text(words);
            edit
        };
        let day = |day: Option<jiff::civil::Date>| {
            let mut field = DateFieldState::default();
            field.set_value(day.and_then(date_value));
            field
        };
        let mut words = text(&criteria.words);
        words.focused = true;
        Self {
            words,
            who: text(&criteria.who),
            without: text(&criteria.without),
            from: day(criteria.from),
            to: day(criteria.to),
        }
    }

    /// What the form asks for.
    fn criteria(&self) -> Criteria {
        Criteria {
            words: self.words.text.clone(),
            who: self.who.text.clone(),
            without: self.without.text.clone(),
            from: self.from.value().and_then(date),
            to: self.to.value().and_then(date),
        }
    }
}

/// One of the form's text fields.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Line {
    Words,
    Who,
    Without,
}

impl Line {
    const ALL: [Self; 3] = [Self::Words, Self::Who, Self::Without];

    fn name(self) -> &'static str {
        match self {
            Self::Words => "words",
            Self::Who => "who",
            Self::Without => "without",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Words => "Has the words",
            Self::Who => "Who",
            Self::Without => "Doesn’t have",
        }
    }

    fn placeholder(self) -> &'static str {
        match self {
            Self::Words => "Words in the title, place, notes or people",
            Self::Who => "Organizer or guest, by name or email",
            Self::Without => "Words to leave out",
        }
    }

    fn of(self, form: &Form) -> &TextEdit {
        match self {
            Self::Words => &form.words,
            Self::Who => &form.who,
            Self::Without => &form.without,
        }
    }

    fn of_mut(self, form: &mut Form) -> &mut TextEdit {
        match self {
            Self::Words => &mut form.words,
            Self::Who => &mut form.who,
            Self::Without => &mut form.without,
        }
    }
}

/// One of the form's days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Day {
    From,
    To,
}

impl Day {
    fn of_mut(self, form: &mut Form) -> &mut DateFieldState {
        match self {
            Self::From => &mut form.from,
            Self::To => &mut form.to,
        }
    }
}

/// Opens the form holding what the search field asks for. False when it is open already.
pub(crate) fn open(half: &mut CalendarHalf) -> bool {
    let search = &mut half.search;
    if search.options.open {
        return false;
    }
    search.options = Options { open: true, form: Form::of(&Criteria::read(&search.field.text)) };
    true
}

/// Writes what the form asks for into the search field, which searches for it, and closes it.
pub(crate) fn search<H: CalendarHost>(host: &mut H, tx: &mut Tx) {
    let search = &mut host.calendar_half_mut().search;
    if search.options.open {
        search.options.close();
        let typed = search.options.form.criteria().typed();
        search.field.replace_text(&typed);
        super::show_from_top(tx);
    }
}

fn close<H: CalendarHost>(host: &mut H) {
    host.calendar_half_mut().search.options.close();
}

/// The form, for its fields to edit.
fn form_mut(half: &mut CalendarHalf) -> &mut Form {
    &mut half.search.options.form
}

/// The button beside the search field, with the form hanging under it while it is open, in
/// `layer`.
pub(crate) fn popover<H: CalendarHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    let k = &scheme.kit;
    let options = &host.calendar_half().search.options;
    let trigger = IconButton::new(&icons::FILTER)
        .variant(IconButtonVariant::GhostMuted)
        .label("Search Options")
        .help("Search Options")
        .on_press(|host: &mut H| {
            open(host.calendar_half_mut());
        })
        .build(k)
        .key(format!("{KEY}-button"));
    let mut popover = Popover::new(KEY)
        .trigger(trigger)
        .label("Search Options")
        .open(options.open)
        .placement(Placement::BottomEnd)
        .width(WIDTH)
        .padding(space::MD)
        .on_close(close::<H>);
    if options.open {
        let content = content::<H>(host, &options.form, k, layer);
        popover = popover.child(content);
    }
    popover.build(k, layer)
}

/// The form: its text fields, the days, and Reset and Search.
fn content<H: CalendarHost>(host: &H, form: &Form, k: &Kit, layer: &mut Vec<El>) -> El {
    let browsing = host.calendar_half().browsing();
    let mut fields = col().w_full().gap(space::SM);
    for line in Line::ALL {
        let input = TextInput::new(line.of(form))
            .label(line.label())
            .placeholder(line.placeholder())
            .spellcheck(false)
            .width(None)
            .on_edit(move |host: &mut H| line.of_mut(form_mut(host.calendar_half_mut())))
            .on_submit(search::<H>)
            .build(k)
            .key(format!("{KEY}-{}", line.name()));
        fields = fields.child(labelled(k, line.label(), input));
    }
    let day = |which: Day, words: &str, name: &str, state: &DateFieldState, layer: &mut Vec<El>| {
        let mut field = DateField::new(state)
            .key(format!("{KEY}-{name}"))
            .label(words.to_owned())
            .width(None)
            .first_day_of_week(weekday(browsing.weeks().first))
            .on_edit(move |host: &mut H| which.of_mut(form_mut(host.calendar_half_mut())));
        if let Some(today) = date_value(browsing.today()) {
            field = field.today(today);
        }
        col().grow(1.0).min_w(0.0).child(field.build(k, layer))
    };
    let days = row()
        .w_full()
        .gap(space::XS)
        .center_y()
        .child(day(Day::From, "From", "from", &form.from, layer))
        .child(text("–").color(k.c.text_muted))
        .child(day(Day::To, "To", "to", &form.to, layer));
    fields = fields.child(labelled(k, "Date", days));
    let reset = Button::new("Reset")
        .variant(ButtonVariant::GhostMuted)
        .on_press(|host: &mut H| *form_mut(host.calendar_half_mut()) = Form::default())
        .build(k)
        .key(format!("{KEY}-reset"));
    let go = Button::new("Search")
        .variant(ButtonVariant::Submit)
        .on_press(search::<H>)
        .build(k)
        .key(format!("{KEY}-search"));
    let actions = row().w_full().gap(space::SM).child(rune::el().grow(1.0)).child(reset).child(go);
    col().key(format!("{KEY}-form")).w_full().gap(space::MD).child(fields).child(actions)
}

/// `control` under `label`.
fn labelled(k: &Kit, label: &str, control: El) -> El {
    col().w_full().gap(space::XS).child(text(label.to_owned()).font(k.ty.small).color(k.c.text_muted)).child(control)
}

#[cfg(test)]
mod tests;

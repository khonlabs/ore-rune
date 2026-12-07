//! A calendar's settings, in a sheet its row's context menu opens (Calendar Settings…): the name it
//! shows under, its colour from its account's palette, the notifications its events get, and, for
//! someone else's calendar, taking it off the list. Save makes the changes; Cancel and Escape
//! leave the calendar as it was. Every rule about the settings lives in the domain's
//! [`CalendarEdit`]; the changes reach the calendar's service as any change does, the same on the
//! web and every device.

use ore_calendar::calendar::edit::CalendarEdit;
use ore_calendar::calendar::{Calendar, CalendarId, Palette};
use ore_calendar::event::Reminders;
use ore_calendar::intent::CalendarIntent;
use ore_ui::{icons, space, widgets};
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, Dialog, Field, IconButton, IconButtonVariant, Kit, Select, SelectAppearance, SelectOption,
    TextInput,
};

use crate::CalendarHost;
use crate::details::words::reminder as reminder_words;
use crate::look::{calendar_tint, swatch_tint};

/// The sheet's key; its parts are keyed under it (`calendar-settings-name`).
const KEY: &str = "calendar-settings";
/// How wide the sheet is: room for the palette's colours in two rows.
const WIDTH: f32 = 46.0 * space::GRID;
/// The size of a colour's swatch.
const SWATCH: f32 = 2.5 * space::GRID;

/// The sheet of a calendar's settings, while it is open.
#[derive(Debug, Default)]
pub struct CalendarSettings {
    open: Option<Open>,
    /// The name field: the open sheet's, else empty.
    name: TextEdit,
}

/// What the open sheet edits, and what it asks.
#[derive(Debug)]
struct Open {
    edit: CalendarEdit,
    stage: Stage,
}

/// Where the open sheet stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Editing,
    /// The menu of the notification at this place is open.
    Choosing(usize),
    /// Whether to take the calendar off its account's list, asked over the sheet.
    ConfirmingRemoval,
}

impl CalendarSettings {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// The calendar whose settings are open.
    pub fn calendar(&self) -> Option<CalendarId> {
        self.edit().map(CalendarEdit::calendar)
    }

    /// The settings as the open sheet has them.
    pub fn edit(&self) -> Option<&CalendarEdit> {
        self.open.as_ref().map(|open| &open.edit)
    }
}

/// Opens the sheet on calendar `id`'s settings as they are.
pub(crate) fn open<H: CalendarHost>(host: &mut H, id: CalendarId) {
    let Some(calendar) = host.calendars().calendar(id) else { return };
    let edit = CalendarEdit::of(calendar);
    let sheet = &mut host.calendar_half_mut().calendar_settings;
    sheet.name.replace_text(edit.name());
    sheet.open = Some(Open { edit, stage: Stage::Editing });
}

/// Closes the sheet when its calendar is gone, or its account.
pub(crate) fn follow<H: CalendarHost>(host: &mut H) {
    let Some(id) = host.calendar_half().calendar_settings.calendar() else { return };
    let listed = host
        .calendars()
        .calendar(id)
        .is_some_and(|calendar| host.accounts().iter().any(|account| account.id == calendar.account));
    if !listed {
        host.calendar_half_mut().calendar_settings.close();
    }
}

/// Moves the open sheet on by `step`.
fn change<H: CalendarHost>(host: &mut H, step: impl FnOnce(&mut Open)) {
    if let Some(open) = host.calendar_half_mut().calendar_settings.open.as_mut() {
        step(open);
    }
}

/// Makes the changes the person made, and closes the sheet.
fn save<H: CalendarHost>(host: &mut H) {
    let Some(open) = host.calendar_half_mut().calendar_settings.open.take() else { return };
    let store = host.calendars();
    let Some(calendar) = store.calendar(open.edit.calendar()) else { return };
    let changes = open.edit.changes(calendar, &palette(host, calendar));
    let id = calendar.id;
    for change in changes {
        host.change_calendars(CalendarIntent::ChangeCalendar { calendar: id, change });
    }
}

/// Closes the sheet, the calendar as it was.
fn cancel<H: CalendarHost>(host: &mut H) {
    host.calendar_half_mut().calendar_settings.close();
}

/// Takes the calendar off its account's list, and closes the sheet.
fn remove<H: CalendarHost>(host: &mut H) {
    let Some(open) = host.calendar_half_mut().calendar_settings.open.take() else { return };
    host.change_calendars(CalendarIntent::RemoveCalendar { calendar: open.edit.calendar() });
}

/// Asks whether to take the calendar off its account's list, over the sheet.
pub(crate) fn ask_to_remove<H: CalendarHost>(host: &mut H) {
    change(host, |open| open.stage = Stage::ConfirmingRemoval);
}

/// Steps back from asking, or from a menu, to the sheet.
fn back<H: CalendarHost>(host: &mut H) {
    change(host, |open| open.stage = Stage::Editing);
}

/// The colours `calendar`'s account offers calendars.
fn palette<H: CalendarHost>(host: &H, calendar: &Calendar) -> Palette {
    host.calendars().account(calendar.account).map(|account| account.palette.clone()).unwrap_or_default()
}

/// The sheet over the window in `layer`, while it is open on a calendar still here; the question
/// before the calendar is removed goes over it.
pub(crate) fn overlay<H: CalendarHost>(host: &H, k: &Kit, layer: &mut Vec<El>) {
    let sheet = &host.calendar_half().calendar_settings;
    let Some(open) = &sheet.open else { return };
    let Some(calendar) = host.calendars().calendar(open.edit.calendar()) else { return };
    let palette = palette(host, calendar);
    // What the sheet lays over itself goes over it once it is laid.
    let mut over = Vec::new();
    let mut fields = vec![name::<H>(calendar, &sheet.name, k)];
    if !palette.calendars.is_empty() {
        fields.push(Field::new().label("Color").control(colors::<H>(open, calendar, &palette, k)).build(k));
    }
    if CalendarEdit::sets_alerts(calendar) {
        let alerts = alerts::<H>(open, k, &mut over);
        let field = Field::new().label("Notifications").control(alerts);
        fields.push(field.suffix("For events that use the calendar’s notifications.").build(k));
    }
    let mut dialog = Dialog::new(KEY, calendar.summary.clone())
        .width(WIDTH)
        .child(widgets::dialog_body(k, col().w_full().gap(space::MD).children(fields)))
        .footer(footer::<H>(calendar, k))
        .fit()
        .open(true)
        .on_close(cancel::<H>);
    if let Some(details) = calendar.details.as_deref().filter(|details| !details.trim().is_empty()) {
        dialog = dialog.description(details);
    }
    dialog.build(k, layer);
    layer.extend(over);
    if open.stage == Stage::ConfirmingRemoval {
        confirm_removal::<H>(calendar, k, layer);
    }
}

/// The name it shows under: the person's own, or, left blank, its own.
fn name<H: CalendarHost>(calendar: &Calendar, typed: &TextEdit, k: &Kit) -> El {
    let input = TextInput::new(typed)
        .label("Name")
        .placeholder(calendar.summary.clone())
        .width(None)
        .on_edit(|host: &mut H| &mut host.calendar_half_mut().calendar_settings.name)
        .on_change(|host: &mut H, _: &mut Tx| {
            let typed = host.calendar_half().calendar_settings.name.text.clone();
            change(host, |open| open.edit.set_name(typed));
        })
        .on_submit(|host: &mut H, _: &mut Tx| save(host))
        .build(k)
        .key(format!("{KEY}-name"));
    Field::new().label("Name").control(input).build(k)
}

/// The palette's colours, the one the calendar takes ringed; a colour of its own the palette
/// hasn't leads them, ringed, until another is picked.
fn colors<H: CalendarHost>(open: &Open, calendar: &Calendar, palette: &Palette, k: &Kit) -> El {
    let picked = open.edit.color(calendar, palette);
    let mut swatches = Vec::new();
    if picked.is_none() {
        swatches.push(swatch::<H>(k, calendar_tint(calendar, k.dark), None, true));
    }
    for (id, colors) in palette.calendar_colors() {
        let Some(tint) = swatch_tint(colors, k.dark) else { continue };
        swatches.push(swatch::<H>(k, tint, Some(id), picked == Some(id)));
    }
    row()
        .key(format!("{KEY}-colors"))
        .role("radiogroup")
        .label("Color")
        .w_full()
        .gap(space::XS)
        .flex_wrap()
        .children(swatches)
}

/// One colour, `tint`, by its id in the palette (None for the calendar's own); ringed when
/// `chosen`.
fn swatch<H: CalendarHost>(k: &Kit, tint: rune::Color, id: Option<&str>, chosen: bool) -> El {
    let name = id.map_or_else(|| "Its own color".to_owned(), |id| format!("Color {id}"));
    let key = format!("{KEY}-color-{}", id.unwrap_or("own"));
    let mut dot = el().size(SWATCH, SWATCH).radius(SWATCH / 2.0).fill(tint).role("radio").label(name).checked(chosen);
    if chosen {
        dot = dot.outline(2.0, 2.0, k.c.border_focus);
    }
    let Some(id) = id.map(str::to_owned) else { return dot.key(key) };
    k.interactive(dot).key(key).on_press(move |host: &mut H| {
        let id = id.clone();
        change(host, |open| open.edit.pick_color(&id));
    })
}

/// The notifications its events get, each some time before them, up to as many as a calendar
/// keeps; their menus laid over the window in `layer`.
fn alerts<H: CalendarHost>(open: &Open, k: &Kit, layer: &mut Vec<El>) -> El {
    let choices: Vec<SelectOption> = open
        .edit
        .alert_choices()
        .into_iter()
        .map(|minutes| SelectOption::new(minutes.to_string(), reminder_words(minutes, false)))
        .collect();
    let mut rows: Vec<El> = open
        .edit
        .alerts()
        .iter()
        .enumerate()
        .map(|(at, minutes)| alert::<H>(open, at, *minutes, &choices, k, layer))
        .collect();
    if open.edit.alerts().len() < Reminders::MOST {
        let add = Button::new("Add Notification")
            .variant(ButtonVariant::Neutral)
            .icon(&icons::ADD)
            .on_press(|host: &mut H| change(host, |open| open.edit.add_alert()))
            .build(k)
            .key(format!("{KEY}-add-alert"));
        rows.push(row().child(add));
    }
    col().w_full().gap(space::XS).children(rows)
}

/// The notification at place `at`: how long before an event it comes, and the button that takes
/// it off.
fn alert<H: CalendarHost>(
    open: &Open,
    at: usize,
    minutes: u32,
    choices: &[SelectOption],
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let menu = Select::options(format!("{KEY}-alert-{at}"), choices)
        .current(Some(&minutes.to_string()))
        .label("Notification")
        .appearance(SelectAppearance::Field)
        .fill()
        .open(open.stage == Stage::Choosing(at))
        .on_toggle(move |host: &mut H| {
            change(host, |open| {
                open.stage = if open.stage == Stage::Choosing(at) { Stage::Editing } else { Stage::Choosing(at) };
            });
        })
        .on_close(back::<H>)
        .on_choose(move |host: &mut H, id: &str, _: &mut Tx| {
            let minutes = id.parse().ok();
            change(host, |open| {
                open.stage = Stage::Editing;
                if let Some(minutes) = minutes {
                    open.edit.set_alert_minutes(at, minutes);
                }
            });
        })
        .build(k, layer);
    let remove = IconButton::new(&icons::CLOSE)
        .variant(IconButtonVariant::GhostMuted)
        .label("Remove Notification")
        .help("Remove Notification")
        .on_press(move |host: &mut H| change(host, |open| open.edit.remove_alert(at)))
        .build(k)
        .key(format!("{KEY}-remove-alert-{at}"));
    row().w_full().gap(space::XS).center_y().child(menu).child(remove)
}

/// Remove Calendar… for someone else's calendar, then Cancel and Save.
fn footer<H: CalendarHost>(calendar: &Calendar, k: &Kit) -> El {
    let mut footer = row().w_full().gap(space::SM).center_y();
    if calendar.is_removable() {
        footer = footer.child(
            Button::new("Remove Calendar…")
                .variant(ButtonVariant::Neutral)
                .on_press(ask_to_remove::<H>)
                .build(k)
                .key(format!("{KEY}-remove")),
        );
    }
    footer
        .child(el().grow(1.0))
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Neutral)
                .on_press(cancel::<H>)
                .build(k)
                .key(format!("{KEY}-cancel")),
        )
        .child(
            Button::new("Save")
                .variant(ButtonVariant::Submit)
                .on_press(save::<H>)
                .build(k)
                .key(format!("{KEY}-save"))
                .default_button(),
        )
}

/// Whether to take `calendar` off its account's list, asked over the sheet. Keeping it is the
/// default.
fn confirm_removal<H: CalendarHost>(calendar: &Calendar, k: &Kit, layer: &mut Vec<El>) {
    let said = "It’s taken off this account’s calendar list everywhere, on the web and your other devices too. \
                You can add it again by its ID.";
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::Neutral)
        .on_press(back::<H>)
        .build(k)
        .key(format!("{KEY}-remove-cancel"))
        .default_button()
        .autofocus();
    let remove = Button::new("Remove Calendar")
        .variant(ButtonVariant::Danger)
        .on_press(remove::<H>)
        .build(k)
        .key(format!("{KEY}-remove-confirm"));
    Dialog::new(format!("{KEY}-removal"), format!("Remove “{}”?", calendar.title()))
        .child(widgets::dialog_body(k, text(said).font(k.ty.ui).color(k.c.text_base).wrap()))
        .footer(row().gap(space::SM).child(cancel).child(remove))
        .fit()
        .open(true)
        .on_close(back::<H>)
        .build(k, layer);
}

#[cfg(test)]
mod tests;

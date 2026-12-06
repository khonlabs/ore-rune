//! The editor's fields, top to bottom: the kind of event, its title, why it can't be changed when
//! it can't, when it is, then for an ordinary event its calendar and colour, where it is and its
//! notes, its guests, its notifications and how it shows to others; for one of a calendar's own
//! kinds, what it does while it is on.

use ore_calendar::draft::KindChoice;
use ore_calendar::event::{AutoDecline, Availability, ChatStatus, Event as CalendarEvent, Kind, Visibility, WorkPlace};
use ore_calendar::permissions::Permissions;
use ore_ui::prose::{self, TextScale};
use ore_ui::{Scheme, icons, space};
use rune::{El, Tx, col, el, icon, row, text};
use rune_kit::{Kit, Select, SelectOption, Switch, TextArea, TextInput};

use super::{Editor, Field, KEY, Menu, Over, change, close_menu, edit, guests, reminders, toggle_menu, when};
use crate::CalendarHost;
use crate::look::{calendar_tint, swatch_tint};

/// How wide the names in front of a row's control are: room for "Visibility".
pub(super) const LABEL_WIDTH: f32 = 10.0 * space::GRID;
/// The line a radio choice's words are set on.
const CHOICE_LINE: f32 = 20.0;
/// The lines of the notes field before it scrolls.
const NOTE_ROWS: usize = 4;
/// The size of a colour's swatch, and of the dot by a calendar's name.
const SWATCH: f32 = 2.5 * space::GRID;
const DOT: f32 = space::SM;
/// The mark beside a note.
const MARK: f32 = 14.0;

/// What the fields are drawn from.
pub(super) struct Sections<'a, H> {
    pub host: &'a H,
    pub editor: &'a Editor,
    pub scheme: &'a Scheme,
}

impl<H: CalendarHost> Sections<'_, H> {
    /// Every field the event has, top to bottom, their menus laid over the window in `layer`.
    pub(super) fn all(&self, layer: &mut Vec<El>) -> Vec<El> {
        let mut all = Vec::new();
        all.extend(self.kind(layer));
        all.push(self.title());
        all.extend(self.read_only());
        all.push(when::section(self, layer));
        if self.event().kind == Kind::Standard {
            all.push(self.calendar(layer));
            all.push(self.details());
            all.extend(guests::section(self, layer));
            all.push(reminders::section(self, layer));
            all.push(self.availability(layer));
        } else {
            all.extend(self.kind_details(layer));
        }
        all
    }

    pub(super) fn kit(&self) -> &Kit {
        &self.scheme.kit
    }

    pub(super) fn event(&self) -> &CalendarEvent {
        self.editor.draft.event()
    }

    pub(super) fn permissions(&self) -> Permissions {
        self.editor.draft.permissions(self.host.calendars())
    }

    /// Menu `which` of `options`, the one named `chosen` picked; `choose` makes the choice the
    /// person picks, by its name.
    pub(super) fn menu(
        &self,
        which: Menu,
        options: &[SelectOption],
        chosen: &str,
        choose: impl Fn(&mut H, &str) + Clone + 'static,
    ) -> Select {
        Select::options(which.key(), options)
            .current(Some(chosen))
            .label(which.label())
            .fill()
            .open(self.editor.over == Over::Menu(which))
            .on_toggle(move |host: &mut H| toggle_menu(host, which))
            .on_close(|host: &mut H| close_menu(host))
            .on_choose(move |host: &mut H, id: &str, _: &mut Tx| {
                close_menu(host);
                choose(host, id);
            })
    }

    /// What kind of event a new one is, on a calendar that has kinds of its own: a menu, as four
    /// kinds side by side are wider than the editor.
    fn kind(&self, layer: &mut Vec<El>) -> Option<El> {
        let kinds = self.editor.draft.kinds(self.host.calendars());
        if kinds.is_empty() {
            return None;
        }
        let options: Vec<SelectOption> =
            kinds.iter().map(|&choice| SelectOption::new(kind_name(choice), choice.title())).collect();
        let chosen = KindChoice::of(&self.event().kind).map_or("", kind_name);
        let menu = self.menu(Menu::Kind, &options, chosen, move |host: &mut H, id| {
            let Some(&choice) = kinds.iter().find(|&&choice| kind_name(choice) == id) else { return };
            edit(host, |editor, host| {
                let zone = host.calendar_half().zone().clone();
                editor.change(&zone, |draft| draft.set_kind(choice, &zone));
                // Only an ordinary event has guests.
                super::show(&mut editor.fields.guests, "");
                editor.guest_error = None;
            });
        });
        Some(menu.build(self.kit(), layer))
    }

    /// The title, as large as the details show it.
    fn title(&self) -> El {
        let k = self.kit();
        TextInput::new(&self.editor.fields.title)
            .plain()
            .width(None)
            .text_style(prose::heading(k, 3, TextScale::ACTUAL))
            .label("Title")
            .placeholder("Add title")
            .disabled(!self.permissions().edit_details)
            .on_edit(|host: &mut H| host.calendar_half_mut().editor.fields_mut().edit_mut(Field::Title))
            .on_change(|host: &mut H, _: &mut Tx| {
                let words = typed(host, Field::Title);
                change(host, |draft, _| draft.set_title(words));
            })
            .on_submit(|host: &mut H, _: &mut Tx| {
                super::save(host);
            })
            .build(k)
            .key(format!("{KEY}-title"))
    }

    /// Why the event can't be changed, by a lock, when it can't.
    fn read_only(&self) -> Option<El> {
        let reason = self.editor.draft.read_only_reason(self.host.calendars())?;
        Some(note(self.kit(), &icons::LOCK, reason).key(format!("{KEY}-read-only")))
    }

    /// Which calendar the event is on, and its colour: the calendar's own, or one of its account's.
    fn calendar(&self, layer: &mut Vec<El>) -> El {
        let k = self.kit();
        let store = self.host.calendars();
        let draft = &self.editor.draft;
        let calendar = draft.calendar(store);
        let dot = |tint| el().size(DOT, DOT).radius(DOT / 2.0).fill(tint);
        let tint = calendar.map(|calendar| calendar_tint(calendar, k.dark));
        let place = if draft.is_new() || self.permissions().move_to_another_calendar {
            let choices = draft.calendar_choices(store);
            let accounts = self.host.accounts();
            let grouped =
                choices.iter().any(|choice| Some(choice.account) != calendar.map(|calendar| calendar.account));
            let options: Vec<SelectOption> = choices
                .iter()
                .map(|choice| {
                    let option = SelectOption::new(choice.id.0.to_string(), choice.title());
                    let account = accounts.iter().find(|account| account.id == choice.account);
                    match account.filter(|_| grouped) {
                        Some(account) => option.group(account.title()),
                        None => option,
                    }
                })
                .collect();
            let chosen = draft.event().calendar.0.to_string();
            let mut menu = self.menu(Menu::Calendar, &options, &chosen, |host: &mut H, id| {
                let Ok(id) = id.parse().map(ore_calendar::calendar::CalendarId) else { return };
                change(host, |draft, host| {
                    if let Some(calendar) = host.calendars().calendar(id) {
                        draft.set_calendar(calendar);
                    }
                });
            });
            if let Some(tint) = tint {
                menu = menu.leading(dot(tint));
            }
            menu.build(k, layer)
        } else {
            let title = calendar.map_or("", |calendar| calendar.title());
            row()
                .gap(space::SM)
                .center_y()
                .children(tint.map(dot))
                .child(text(title).font(k.ty.ui).color(k.c.text_base).truncate())
                .key(format!("{KEY}-calendar"))
        };
        section(k, "Calendar", "calendar-section", vec![place, self.colors()])
    }

    /// The colours the event can take: its calendar's, then its account's event colours.
    fn colors(&self) -> El {
        let k = self.kit();
        let store = self.host.calendars();
        let Some(calendar) = self.editor.draft.calendar(store) else { return el() };
        let palette = store.account(calendar.account).map(|account| account.palette.event_colors()).unwrap_or_default();
        let own = self.event().color.as_deref();
        let may = self.permissions().change_own_settings;
        let mut swatches = vec![swatch::<H>(k, calendar_tint(calendar, k.dark), None, own.is_none(), may)];
        for (id, colors) in palette {
            let Some(tint) = swatch_tint(colors, k.dark) else { continue };
            swatches.push(swatch::<H>(k, tint, Some(id), own == Some(id), may));
        }
        row().key(format!("{KEY}-colors")).w_full().gap(space::XS).wrap().children(swatches)
    }

    /// Where it is, its video call and its notes.
    fn details(&self) -> El {
        let k = self.kit();
        let may = self.permissions().edit_details;
        let location = TextInput::new(&self.editor.fields.location)
            .width(None)
            .label("Location")
            .placeholder("Location")
            .disabled(!may)
            .on_edit(|host: &mut H| host.calendar_half_mut().editor.fields_mut().edit_mut(Field::Location))
            .on_change(|host: &mut H, _: &mut Tx| {
                let words = typed(host, Field::Location);
                change(host, |draft, _| draft.set_location(words));
            })
            .build(k)
            .key(format!("{KEY}-location"));
        let mut parts = vec![location];
        if self.editor.draft.can_have_call(self.host.calendars()) {
            let on = self.event().conference.is_some();
            let name = self.event().conference.as_ref().and_then(|call| call.solution_name.clone());
            let call = Switch::new(on)
                .label(name.unwrap_or_else(|| "Google Meet video call".to_owned()))
                .disabled(!may)
                .on_toggle(move |host: &mut H| {
                    change(host, |draft, host| draft.set_call(!on, &mut || host.random()));
                })
                .build(k)
                .key(format!("{KEY}-call"));
            parts.push(call);
        }
        let notes = TextArea::new(&self.editor.fields.notes)
            .width(None)
            .rows(NOTE_ROWS)
            .label("Notes")
            .placeholder("Notes")
            .read_only(!may)
            .on_edit(|host: &mut H| host.calendar_half_mut().editor.fields_mut().edit_mut(Field::Notes))
            .on_change(|host: &mut H, _: &mut Tx| {
                let words = typed(host, Field::Notes);
                change(host, |draft, _| draft.set_notes(words));
            })
            .build(k)
            .key(format!("{KEY}-notes"));
        parts.push(notes);
        section(k, "Details", "details", parts)
    }

    /// Whether it shows as busy, and who sees what it is.
    fn availability(&self, layer: &mut Vec<El>) -> El {
        let k = self.kit();
        let may = self.permissions().edit_details;
        let event = self.event();
        let busy = [SelectOption::new("busy", "Busy"), SelectOption::new("free", "Free")];
        let chosen = match event.availability {
            Availability::Busy => "busy",
            Availability::Free => "free",
        };
        let show_as = self.menu(Menu::ShowAs, &busy, chosen, |host: &mut H, id| {
            let availability = if id == "free" { Availability::Free } else { Availability::Busy };
            change(host, |draft, _| draft.set_availability(availability));
        });
        let mut seen: Vec<(&str, &str, Visibility)> = vec![
            ("default", "Calendar’s default", Visibility::Default),
            ("public", "Public", Visibility::Public),
            ("private", "Private", Visibility::Private),
        ];
        // Set elsewhere, it shows as it is, but isn't offered.
        if event.visibility == Visibility::Confidential {
            seen.push(("confidential", "Confidential", Visibility::Confidential));
        }
        let options: Vec<SelectOption> = seen.iter().map(|&(id, title, _)| SelectOption::new(id, title)).collect();
        let chosen =
            seen.iter().find(|(_, _, visibility)| *visibility == event.visibility).map_or("default", |seen| seen.0);
        let choices: Vec<(String, Visibility)> =
            seen.iter().map(|&(id, _, visibility)| (id.to_owned(), visibility)).collect();
        let visibility = self.menu(Menu::Visibility, &options, chosen, move |host: &mut H, id| {
            let Some(&(_, visibility)) = choices.iter().find(|(each, _)| each == id) else { return };
            change(host, |draft, _| draft.set_visibility(visibility));
        });
        let rows = vec![
            labelled(k, "Show as", show_as.disabled(!may).build(k, layer)),
            labelled(k, "Visibility", visibility.disabled(!may).build(k, layer)),
        ];
        section(k, "Availability", "availability", rows)
    }

    /// What an out-of-office or focus-time event does while it is on, or where a working-location
    /// event says the person works.
    fn kind_details(&self, layer: &mut Vec<El>) -> Option<El> {
        let k = self.kit();
        let may = self.permissions().edit_details;
        match &self.event().kind {
            Kind::OutOfOffice(details) | Kind::FocusTime(details) => {
                let declines = [
                    ("none", "Don’t decline", AutoDecline::None),
                    ("new", "Decline new invitations", AutoDecline::NewOnly),
                    ("all", "Decline new and existing ones", AutoDecline::All),
                ];
                let options = declines.map(|(id, title, _)| SelectOption::new(id, title));
                let chosen = declines.iter().find(|each| each.2 == details.auto_decline).map_or("none", |each| each.0);
                let menu = self.menu(Menu::AutoDecline, &options, chosen, move |host: &mut H, id| {
                    let Some(&(_, _, auto_decline)) = declines.iter().find(|each| each.0 == id) else { return };
                    change(host, |draft, _| draft.set_auto_decline(auto_decline));
                });
                let mut parts = vec![menu.disabled(!may).build(k, layer)];
                if details.auto_decline != AutoDecline::None {
                    parts.push(self.words(Field::Decline, "Message", may));
                }
                if matches!(self.event().kind, Kind::FocusTime(_)) {
                    let on = details.chat_status == Some(ChatStatus::DoNotDisturb);
                    let dnd = Switch::new(on)
                        .label("Do not disturb in Google Chat")
                        .disabled(!may)
                        .on_toggle(move |host: &mut H| change(host, |draft, _| draft.set_do_not_disturb(!on)))
                        .build(k)
                        .key(format!("{KEY}-do-not-disturb"));
                    parts.push(dnd);
                }
                Some(section(k, "While It’s On", "while-on", parts))
            }
            Kind::WorkingLocation(place) => {
                let places = [("home", "Home"), ("office", "Office"), ("elsewhere", "Somewhere else")];
                let options = places.map(|(id, title)| SelectOption::new(id, title));
                let chosen = match place {
                    WorkPlace::Home => "home",
                    WorkPlace::Office { .. } => "office",
                    WorkPlace::Elsewhere { .. } => "elsewhere",
                };
                let menu = self.menu(Menu::WorkPlace, &options, chosen, |host: &mut H, id| {
                    let label = Some(typed(host, Field::Place)).filter(|label| !label.trim().is_empty());
                    let place = match id {
                        "office" => WorkPlace::Office { label },
                        "elsewhere" => WorkPlace::Elsewhere { label },
                        _ => WorkPlace::Home,
                    };
                    change(host, |draft, _| draft.set_work_place(place));
                });
                let mut parts = vec![menu.disabled(!may).build(k, layer)];
                if *place != WorkPlace::Home {
                    parts.push(self.words(Field::Place, "Name of the place", may));
                }
                Some(section(k, "Where", "where", parts))
            }
            _ => None,
        }
    }

    /// A field of words for a kind of event: the message declined invitations are answered with,
    /// or the name of the place the person works.
    fn words(&self, field: Field, placeholder: &str, may: bool) -> El {
        let edit = match field {
            Field::Decline => &self.editor.fields.decline,
            _ => &self.editor.fields.place,
        };
        let name = if field == Field::Decline { "message" } else { "place" };
        TextInput::new(edit)
            .width(None)
            .label(placeholder)
            .placeholder(placeholder)
            .disabled(!may)
            .on_edit(move |host: &mut H| host.calendar_half_mut().editor.fields_mut().edit_mut(field))
            .on_change(move |host: &mut H, _: &mut Tx| {
                let words = typed(host, field);
                change(host, |draft, _| match field {
                    Field::Decline => draft.set_decline_message(words),
                    _ => draft.set_place_name(words),
                });
            })
            .build(self.kit())
            .key(format!("{KEY}-{name}"))
    }
}

/// What field `field` of the open editor holds: read before changing the draft, as the editor is
/// out of the host while it changes ([`edit`]).
fn typed<H: CalendarHost>(host: &H, field: Field) -> String {
    let editor = host.calendar_half().editor.editor();
    editor.map(|editor| editor.fields.edit(field).text.clone()).unwrap_or_default()
}

/// The name a kind is chosen by in its menu.
fn kind_name(choice: KindChoice) -> &'static str {
    match choice {
        KindChoice::Event => "event",
        KindChoice::OutOfOffice => "out-of-office",
        KindChoice::FocusTime => "focus-time",
        KindChoice::WorkingLocation => "working-location",
    }
}

/// The message an out-of-office or focus-time event answers the invitations it declines with.
pub(super) fn decline_message(event: &CalendarEvent) -> Option<&str> {
    match &event.kind {
        Kind::OutOfOffice(details) | Kind::FocusTime(details) => details.decline_message.as_deref(),
        _ => None,
    }
}

/// The name a working-location event gives the office, or other place, the person works at.
pub(super) fn place_label(event: &CalendarEvent) -> Option<&str> {
    match &event.kind {
        Kind::WorkingLocation(WorkPlace::Office { label } | WorkPlace::Elsewhere { label }) => label.as_deref(),
        _ => None,
    }
}

/// A titled group of fields, keyed `name` under the editor.
pub(super) fn section(k: &Kit, title: &str, name: &str, parts: Vec<El>) -> El {
    col()
        .key(format!("{KEY}-{name}"))
        .w_full()
        .gap(space::SM)
        .child(text(title).font(k.ty.small_medium).color(k.c.text_muted).role("heading").level(3))
        .children(parts)
}

/// `control`, named `name` in front of it.
pub(super) fn labelled(k: &Kit, name: &str, control: El) -> El {
    label_row(k, text(name).font(k.ty.ui), control).center_y()
}

/// [`labelled`], for a list of choices: the name level with the first of them, as rune-kit sets a
/// radio choice's words on a line of [`CHOICE_LINE`].
pub(super) fn labelled_choices(k: &Kit, name: &str, choices: El) -> El {
    label_row(k, text(name).font(k.ty.ui.lh(CHOICE_LINE)), choices).items_start()
}

fn label_row(k: &Kit, name: El, control: El) -> El {
    row()
        .w_full()
        .gap(space::SM)
        .child(name.color(k.c.text_base).w(LABEL_WIDTH).a11y_hidden())
        .child(col().grow(1.0).min_w(0.0).child(control))
}

/// A line of muted words beside `mark`: why the event can't be changed, that it repeats as its
/// series does, the zone it keeps.
pub(super) fn note(k: &Kit, mark: &'static rune::Icon, words: &str) -> El {
    row()
        .w_full()
        .gap(space::SM)
        .items_start()
        .child(icon(mark, MARK).color(k.c.text_muted).mt((k.ty.ui.line_height - MARK) / 2.0))
        .child(text(words).font(k.ty.ui).color(k.c.text_muted).wrap().grow(1.0).min_w(0.0))
}

/// One of the colours the event can take, `tint`, by its id in the palette (None for the
/// calendar's own); ringed when it is the event's. The person may choose it when `may`.
fn swatch<H: CalendarHost>(k: &Kit, tint: rune::Color, id: Option<&str>, chosen: bool, may: bool) -> El {
    let name = id.map_or_else(|| "Calendar color".to_owned(), |id| format!("Color {id}"));
    let key = format!("{KEY}-color-{}", id.unwrap_or("calendar"));
    let mut dot = el().size(SWATCH, SWATCH).radius(SWATCH / 2.0).fill(tint).role("radio").label(name).checked(chosen);
    if chosen {
        dot = dot.outline(2.0, 2.0, k.c.border_focus);
    }
    if !may {
        return dot.key(key);
    }
    let color = id.map(str::to_owned);
    k.interactive(dot).key(key).on_press(move |host: &mut H| {
        let color = color.clone();
        change(host, |draft, _| draft.set_color(color));
    })
}

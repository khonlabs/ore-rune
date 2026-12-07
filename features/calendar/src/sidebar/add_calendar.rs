//! Add Calendar: a sheet that puts a calendar on an account's list by the ID its service knows it
//! by: a colleague's address, or the ID in a calendar's settings on the web. A change to a calendar
//! is made here at once and reaches its service later; adding one waits for the service instead,
//! as only it knows whether there is such a calendar and whether the account may see it. So the
//! sheet asks ([`CalendarHost::add_calendar`]) and waits for the answer ([`answer`]): the calendar
//! joins the list and the sheet closes, or the sheet says why it didn't. Cancel stops waiting,
//! not the service: a calendar it adds after all still joins the list. [`step`] moves the sheet on.

use ore_calendar::calendar::CalendarId;
use ore_core::{Account, AccountId, ServerError};
use ore_ui::{Scheme, icons, space, widgets};
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, Callout, Dialog, Field, IconButton, IconButtonVariant, Kit, Loader, Select,
    SelectAppearance, SelectOption, State as Look, TextInput,
};

use crate::CalendarHost;

/// The sheet's key; its parts are keyed under it (`add-calendar-id`).
const KEY: &str = "add-calendar";
/// How wide the sheet is: room for a long calendar ID, as Google gives a calendar made there.
const WIDTH: f32 = 56.0 * space::GRID;

/// The sheet, and the ID typed in it.
#[derive(Debug, Default)]
pub struct AddCalendar {
    state: State,
    /// The ID field: the open sheet's, else empty.
    id: TextEdit,
}

/// Where the sheet stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Closed,
    /// Open on adding a calendar to `account`'s list.
    Open { account: AccountId, phase: Phase },
}

/// Where the open sheet stands.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Phase {
    /// The person types the ID; why the service didn't add the last one, when it didn't.
    Typing { refused: Option<String> },
    /// The menu of accounts is open.
    Choosing,
    /// The service was asked to add the calendar it knows by `remote`: the sheet waits.
    Adding { remote: String },
}

impl AddCalendar {
    pub fn is_open(&self) -> bool {
        self.state != State::Closed
    }

    /// Closes the sheet, as Cancel does.
    pub fn close(&mut self) {
        step(self, Event::Cancel);
    }

    /// The account whose list the open sheet adds to.
    pub fn account(&self) -> Option<AccountId> {
        match self.state {
            State::Open { account, .. } => Some(account),
            State::Closed => None,
        }
    }

    /// The ID the open sheet waits for its service to add.
    pub fn adding(&self) -> Option<&str> {
        match &self.state {
            State::Open { phase: Phase::Adding { remote }, .. } => Some(remote),
            _ => None,
        }
    }

    /// Why the service didn't add the last ID, while the sheet says so.
    pub fn refused(&self) -> Option<&str> {
        match &self.state {
            State::Open { phase: Phase::Typing { refused }, .. } => refused.as_deref(),
            _ => None,
        }
    }

    /// Whether the open sheet can ask for the ID typed: it isn't waiting, and something is typed.
    fn can_add(&self) -> bool {
        matches!(self.state, State::Open { phase: Phase::Typing { .. } | Phase::Choosing, .. })
            && !self.id.text.trim().is_empty()
    }

    fn phase(&self) -> Option<&Phase> {
        match &self.state {
            State::Open { phase, .. } => Some(phase),
            State::Closed => None,
        }
    }
}

/// What happens to the sheet.
#[derive(Debug)]
pub(crate) enum Event {
    /// Add Calendar: the sheet opens empty on `account`'s list.
    Open(AccountId),
    /// The person changed the ID.
    Typed,
    /// The account menu was pressed.
    ToggleAccounts,
    /// The account menu closed with nothing picked.
    CloseAccounts,
    /// Another account was picked.
    Pick(AccountId),
    /// Add, or Return in the field: the ID typed is asked for.
    Add,
    /// What `account`'s service came to on adding `remote`.
    Answered { account: AccountId, remote: String, result: Result<CalendarId, ServerError> },
    /// Cancel, Escape, or the person leaving the calendar.
    Cancel,
}

/// What a step asks of the host.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// Ask `account`'s service to add the calendar it knows by `remote`, and answer with
    /// [`Event::Answered`].
    Add {
        account: AccountId,
        remote: String,
    },
}

/// Moves the sheet on by `event`.
pub(crate) fn step(sheet: &mut AddCalendar, event: Event) -> Effect {
    let can_add = sheet.can_add();
    let typed = sheet.id.text.trim().to_owned();
    let state = &mut sheet.state;
    match (&mut *state, event) {
        (State::Closed, Event::Open(account)) => {
            sheet.id = TextEdit::default();
            *state = State::Open { account, phase: Phase::Typing { refused: None } };
        }
        (State::Open { .. }, Event::Cancel) => *state = State::Closed,
        (State::Open { account, phase }, Event::Answered { account: answered, remote, result }) => {
            if *account == answered && matches!(phase, Phase::Adding { remote: asked } if *asked == remote) {
                match result {
                    Ok(_) => *state = State::Closed,
                    Err(why) => *phase = Phase::Typing { refused: Some(why.to_string()) },
                }
            }
        }
        (State::Open { phase: Phase::Adding { .. }, .. }, _) => {}
        (State::Open { phase, .. }, Event::Typed) => *phase = Phase::Typing { refused: None },
        (State::Open { phase, .. }, Event::ToggleAccounts) => {
            *phase = match phase {
                Phase::Choosing => Phase::Typing { refused: None },
                _ => Phase::Choosing,
            };
        }
        (State::Open { phase, .. }, Event::CloseAccounts) => *phase = Phase::Typing { refused: None },
        (State::Open { account, phase }, Event::Pick(picked)) => {
            *account = picked;
            *phase = Phase::Typing { refused: None };
        }
        (State::Open { account, phase }, Event::Add) if can_add => {
            *phase = Phase::Adding { remote: typed.clone() };
            return Effect::Add { account: *account, remote: typed };
        }
        _ => {}
    }
    Effect::None
}

/// Moves the sheet on by `event`, and does what that asks.
pub(crate) fn act<H: CalendarHost>(host: &mut H, event: Event) {
    let effect = step(&mut host.calendar_half_mut().add_calendar, event);
    if let Effect::Add { account, remote } = effect {
        host.add_calendar(account, remote);
    }
}

/// The accounts a calendar can be added to: those whose calendars Ore keeps in step, in the
/// person's order.
fn accounts<H: CalendarHost>(host: &H) -> impl Iterator<Item = &Account> {
    host.accounts().iter().filter(|account| host.calendar_status(account.id).is_some())
}

/// Opens the sheet on the first account a calendar can be added to. False when there is none.
pub(crate) fn open<H: CalendarHost>(host: &mut H) -> bool {
    let Some(account) = accounts(host).next().map(|account| account.id) else { return false };
    act(host, Event::Open(account));
    true
}

/// Types `typed` in the open sheet's ID field where its caret is, as the person would.
pub(crate) fn type_id<H: CalendarHost>(host: &mut H, typed: &str) {
    let sheet = &mut host.calendar_half_mut().add_calendar;
    if !matches!(sheet.phase(), Some(Phase::Typing { .. } | Phase::Choosing)) {
        return;
    }
    sheet.id.insert(typed);
    act(host, Event::Typed);
}

/// Takes in what `account`'s service came to on adding `remote`.
pub(crate) fn answer<H: CalendarHost>(
    host: &mut H,
    account: AccountId,
    remote: String,
    result: Result<CalendarId, ServerError>,
) {
    act(host, Event::Answered { account, remote, result });
}

/// Closes the sheet when its account is gone.
pub(crate) fn follow<H: CalendarHost>(host: &mut H) {
    let sheet = &host.calendar_half().add_calendar;
    if sheet.account().is_some_and(|account| host.accounts().iter().all(|each| each.id != account)) {
        act(host, Event::Cancel);
    }
}

/// The button at the foot of the sidebar that opens the sheet: off while no account's calendars
/// are kept in step.
pub fn button<H: CalendarHost>(host: &H, scheme: &Scheme) -> El {
    IconButton::new(&icons::ADD_CALENDAR)
        .variant(IconButtonVariant::GhostMuted)
        .label("Add Calendar")
        .help("Add Calendar")
        .disabled(accounts(host).next().is_none())
        .on_press(|host: &mut H| {
            open(host);
        })
        .build(&scheme.kit)
        .key(format!("{KEY}-button"))
}

/// The sheet over the window in `layer`, while it is open on an account still here.
pub(crate) fn overlay<H: CalendarHost>(host: &H, k: &Kit, layer: &mut Vec<El>) {
    let sheet = &host.calendar_half().add_calendar;
    let (Some(account), Some(phase)) = (sheet.account(), sheet.phase()) else { return };
    let mut choices: Vec<&Account> = accounts(host).collect();
    if !choices.iter().any(|each| each.id == account) {
        let Some(own) = host.accounts().iter().find(|each| each.id == account) else { return };
        choices.insert(0, own);
    }
    // The account menu's options go over the sheet once it is laid.
    let mut over = Vec::new();
    let mut fields = Vec::new();
    if choices.len() > 1 {
        fields.push(account_menu::<H>(&choices, account, phase, k, &mut over));
    }
    fields.push(id_field::<H>(sheet, phase, k));
    if let Some(why) = sheet.refused() {
        let said = Callout::danger().title("The calendar wasn’t added").description(why.to_owned());
        fields.push(said.build(k).role("alert").key(format!("{KEY}-refused")));
    }
    Dialog::new(KEY, "Add Calendar")
        .description("Add a calendar someone shares with you to your list.")
        .width(WIDTH)
        .child(widgets::dialog_body(k, col().w_full().gap(space::MD).children(fields)))
        .footer(footer::<H>(sheet, phase, k))
        .fit()
        .open(true)
        .on_close(|host: &mut H| act(host, Event::Cancel))
        .build(k, layer);
    layer.extend(over);
}

/// Whose list the calendar joins, out of `choices`; its options laid over the window in `layer`.
fn account_menu<H: CalendarHost>(
    choices: &[&Account],
    account: AccountId,
    phase: &Phase,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let options: Vec<SelectOption> =
        choices.iter().map(|each| SelectOption::new(each.id.0.to_string(), each.email.clone())).collect();
    let mut menu = Select::options(format!("{KEY}-account"), &options)
        .current(Some(&account.0.to_string()))
        .label("Account")
        .appearance(SelectAppearance::Field)
        .fill()
        .open(*phase == Phase::Choosing)
        .on_toggle(|host: &mut H| act(host, Event::ToggleAccounts))
        .on_close(|host: &mut H| act(host, Event::CloseAccounts))
        .on_choose(|host: &mut H, id: &str, _: &mut Tx| match id.parse() {
            Ok(id) => act(host, Event::Pick(AccountId(id))),
            Err(_) => act(host, Event::CloseAccounts),
        });
    if matches!(phase, Phase::Adding { .. }) {
        menu = menu.disabled(true);
    }
    Field::new().label("Account").control(menu.build(k, layer)).build(k)
}

/// The ID, which Return asks for; it waits while the service is asked.
fn id_field<H: CalendarHost>(sheet: &AddCalendar, phase: &Phase, k: &Kit) -> El {
    let input = TextInput::new(&sheet.id)
        .label("Calendar ID")
        .placeholder("name@example.com")
        .width(None)
        .invalid(sheet.refused().is_some())
        .read_only(matches!(phase, Phase::Adding { .. }))
        .on_edit(|host: &mut H| &mut host.calendar_half_mut().add_calendar.id)
        .on_change(|host: &mut H, _: &mut Tx| act(host, Event::Typed))
        .on_submit(|host: &mut H, _: &mut Tx| act(host, Event::Add))
        .build(k)
        .key(format!("{KEY}-id"))
        .autofocus();
    let about = "A colleague’s email address, or the ID in a calendar’s settings on the web.";
    Field::new().label("Calendar ID").control(input).suffix(about).build(k)
}

/// What the sheet waits for, while it does; then Cancel and Add.
fn footer<H: CalendarHost>(sheet: &AddCalendar, phase: &Phase, k: &Kit) -> El {
    let waiting = matches!(phase, Phase::Adding { .. }).then(|| {
        row()
            .key(format!("{KEY}-adding"))
            .gap(space::SM)
            .center_y()
            .child(Loader::new().size(14.0).build(k))
            .child(text("Adding…").font(k.ty.ui).color(k.c.text_muted))
    });
    let mut add = Button::new("Add").variant(ButtonVariant::Submit).on_press(|host: &mut H| act(host, Event::Add));
    if !sheet.can_add() {
        add = add.state(Look::Disabled);
    }
    row()
        .w_full()
        .gap(space::SM)
        .center_y()
        .children(waiting)
        .child(el().grow(1.0))
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Neutral)
                .on_press(|host: &mut H| act(host, Event::Cancel))
                .build(k)
                .key(format!("{KEY}-cancel")),
        )
        .child(add.build(k).key(format!("{KEY}-add")).default_button())
}

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use ore_calendar::calendar::CalendarId;
use ore_core::sync::Status;
use ore_core::{Account, AccountId, Directory, Provider, ServerError};
use rune::{Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::tests::{ACCOUNT, Host, click, host, now, settle, shown, shows, window};
use crate::{Kind, calendar_added, follow};

/// A second account whose calendars Ore keeps in step, and a third whose it doesn't.
const PLOY: AccountId = AccountId(2);
const MAIL_ONLY: AccountId = AccountId(3);

fn key(name: &str) -> String {
    format!("{KEY}-{name}")
}

fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

/// Types `words` in the ID field, after what it holds.
fn type_id(rt: &mut Runtime<Host>, words: &str) {
    click(rt, &key("id"));
    press(rt, Key::Text(words.to_owned()));
}

/// Opens the sheet from the sidebar's button.
fn open_sheet(rt: &mut Runtime<Host>) {
    click(rt, &key("button"));
    assert!(shown(rt, &key("dialog")), "the sheet opens");
}

/// What the service came to on adding `remote` to `account`'s list.
fn answer(rt: &mut Runtime<Host>, account: AccountId, remote: &str, result: Result<CalendarId, ServerError>) {
    rt.update(|host, _| calendar_added(host, account, remote.to_owned(), result));
    settle(rt);
}

fn sheet(rt: &Runtime<Host>) -> &AddCalendar {
    &rt.state.half.add_calendar
}

/// The window with Ploy's account beside Nok's, its calendars kept in step too, and an account
/// whose calendars aren't.
fn three_accounts() -> Runtime<Host> {
    let mut host = host(Kind::Week);
    host.accounts.push(Account::new(PLOY, Provider::Gmail, "ploy@ore.example", "Ploy"));
    host.accounts.push(Account::new(MAIL_ONLY, Provider::Microsoft(Directory::Organization), "pim@ore.example", "Pim"));
    host.statuses.insert(PLOY, Status::Updated(Some(now())));
    window(host)
}

#[test]
fn the_button_opens_the_sheet_empty_on_the_account_and_waits_for_an_id() {
    let mut rt = window(host(Kind::Week));
    open_sheet(&mut rt);
    assert_eq!(sheet(&rt).account(), Some(ACCOUNT));
    assert!(rt.state.half.is_asking(), "the calendar's keys wait while it is open");
    assert!(shows(&rt, "Add Calendar") && shown(&rt, &key("id")));
    assert!(!shown(&rt, &key("account-trigger")), "one account to add to needs no menu");
    click(&mut rt, &key("add"));
    assert!(rt.state.added.is_empty(), "nothing typed, nothing asked");
    press(&mut rt, Key::Enter);
    assert!(rt.state.added.is_empty());
}

#[test]
fn add_asks_the_service_for_the_id_typed_and_closes_once_it_is_added() {
    let mut rt = window(host(Kind::Week));
    open_sheet(&mut rt);
    type_id(&mut rt, "  team@ore.example ");
    click(&mut rt, &key("add"));
    assert_eq!(rt.state.added, vec![(ACCOUNT, "team@ore.example".to_owned())], "asked for as trimmed");
    assert_eq!(sheet(&rt).adding(), Some("team@ore.example"));
    assert!(shown(&rt, &key("adding")) && shows(&rt, "Adding…"));
    press(&mut rt, Key::Text("x".to_owned()));
    assert_eq!(sheet(&rt).id.text, "  team@ore.example ", "the field waits with the sheet");
    click(&mut rt, &key("add"));
    assert_eq!(rt.state.added.len(), 1, "asked once");

    answer(&mut rt, ACCOUNT, "team@ore.example", Ok(CalendarId(9)));
    assert!(!sheet(&rt).is_open() && !shown(&rt, &key("dialog")));
    assert!(!rt.state.half.is_asking());
}

#[test]
fn return_in_the_field_adds_too() {
    let mut rt = window(host(Kind::Week));
    open_sheet(&mut rt);
    type_id(&mut rt, "team@ore.example");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.added, vec![(ACCOUNT, "team@ore.example".to_owned())]);
}

#[test]
fn a_refusal_is_said_until_the_id_changes_and_it_can_be_asked_again() {
    let mut rt = window(host(Kind::Week));
    open_sheet(&mut rt);
    type_id(&mut rt, "nobody@ore.example");
    press(&mut rt, Key::Enter);
    let why = "There’s no calendar with that ID, or it isn’t shared with you.";
    answer(&mut rt, ACCOUNT, "nobody@ore.example", Err(ServerError::Refused(why.to_owned())));
    assert!(sheet(&rt).is_open(), "the sheet stays to put the ID right");
    assert_eq!(sheet(&rt).refused(), Some(why));
    assert!(shown(&rt, &key("refused")) && shows(&rt, "The calendar wasn’t added"));
    assert!(!shown(&rt, &key("adding")));

    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.added.len(), 2, "the same ID can be asked for again");
    answer(&mut rt, ACCOUNT, "nobody@ore.example", Err(ServerError::Refused(why.to_owned())));
    press(&mut rt, Key::Backspace);
    assert_eq!(sheet(&rt).refused(), None, "typing puts the refusal away");
    assert!(!shown(&rt, &key("refused")));
}

#[test]
fn an_answer_for_another_calendar_or_account_isnt_the_sheets() {
    let mut rt = window(host(Kind::Week));
    open_sheet(&mut rt);
    type_id(&mut rt, "team@ore.example");
    press(&mut rt, Key::Enter);
    answer(&mut rt, ACCOUNT, "other@ore.example", Ok(CalendarId(9)));
    answer(&mut rt, PLOY, "team@ore.example", Ok(CalendarId(9)));
    assert_eq!(sheet(&rt).adding(), Some("team@ore.example"), "still waiting for its own");
}

#[test]
fn cancel_and_escape_stop_waiting_and_a_late_answer_changes_nothing() {
    let mut rt = window(host(Kind::Week));
    open_sheet(&mut rt);
    type_id(&mut rt, "team@ore.example");
    press(&mut rt, Key::Enter);
    click(&mut rt, &key("cancel"));
    assert!(!sheet(&rt).is_open() && !shown(&rt, &key("dialog")));
    answer(&mut rt, ACCOUNT, "team@ore.example", Err(ServerError::Refused("No.".to_owned())));
    assert!(!sheet(&rt).is_open(), "the answer finds the sheet closed");

    open_sheet(&mut rt);
    assert_eq!(sheet(&rt).id.text, "", "it opens empty again");
    press(&mut rt, Key::Escape);
    assert!(!sheet(&rt).is_open() && !shown(&rt, &key("dialog")));
}

#[test]
fn the_account_menu_offers_the_accounts_whose_calendars_are_kept_and_picks_whose_list() {
    let mut rt = three_accounts();
    open_sheet(&mut rt);
    click(&mut rt, &key("account-trigger"));
    assert!(shown(&rt, &key("account-option-1")) && shown(&rt, &key("account-option-2")));
    assert!(!shown(&rt, &key("account-option-3")), "a mail-only account has no list to add to");
    click(&mut rt, &key("account-option-2"));
    assert_eq!(sheet(&rt).account(), Some(PLOY));
    type_id(&mut rt, "team@ore.example");
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.added, vec![(PLOY, "team@ore.example".to_owned())]);
}

#[test]
fn escape_closes_the_account_menu_before_the_sheet() {
    let mut rt = three_accounts();
    open_sheet(&mut rt);
    click(&mut rt, &key("account-trigger"));
    press(&mut rt, Key::Escape);
    assert!(sheet(&rt).is_open() && !shown(&rt, &key("account-option-2")), "the sheet stays");
    assert_eq!(sheet(&rt).account(), Some(ACCOUNT));
}

#[test]
fn with_no_account_whose_calendars_are_kept_the_button_is_off() {
    let mut host = host(Kind::Week);
    host.statuses = BTreeMap::new();
    let mut rt = window(host);
    click(&mut rt, &key("button"));
    assert!(!sheet(&rt).is_open());
    let mut opened = true;
    rt.update(|host, _| opened = crate::add_calendar(host));
    assert!(!opened && !sheet(&rt).is_open());
}

#[test]
fn an_account_gone_takes_its_sheet_with_it_and_one_still_here_keeps_it() {
    let mut rt = three_accounts();
    open_sheet(&mut rt);
    rt.update(|host, _| {
        host.accounts.retain(|account| account.id != PLOY);
        follow(host);
    });
    settle(&mut rt);
    assert!(sheet(&rt).is_open(), "its own account is still here");

    rt.update(|host, _| {
        host.accounts.retain(|account| account.id != ACCOUNT);
        follow(host);
    });
    settle(&mut rt);
    assert!(!sheet(&rt).is_open() && !shown(&rt, &key("dialog")));
}

#[test]
fn an_id_typed_and_asked_for_from_outside_goes_as_from_the_sheet() {
    let mut rt = window(host(Kind::Week));
    rt.update(|host, _| {
        crate::type_calendar_id(host, "nobody");
        crate::add_typed_calendar(host);
    });
    assert!(rt.state.added.is_empty(), "nothing is typed in a closed sheet");
    rt.update(|host, _| {
        assert!(crate::add_calendar(host));
        crate::type_calendar_id(host, "team");
        crate::type_calendar_id(host, "@ore.example");
        crate::add_typed_calendar(host);
        crate::type_calendar_id(host, "x");
    });
    assert_eq!(rt.state.added, vec![(ACCOUNT, "team@ore.example".to_owned())]);
    assert_eq!(sheet(&rt).id.text, "team@ore.example", "the field waits while the service is asked");
}

#[test]
fn leaving_the_calendar_puts_the_sheet_away() {
    let mut rt = window(host(Kind::Week));
    open_sheet(&mut rt);
    rt.update(|host, _| host.half.dismiss());
    settle(&mut rt);
    assert!(!sheet(&rt).is_open() && !shown(&rt, &key("dialog")));
}

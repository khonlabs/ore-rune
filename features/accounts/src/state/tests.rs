use ore_core::fixture::{self, PERSONAL, WORK};
use ore_core::{MailStore, ServerError};

use super::*;

/// The sheet open on the form for adding an account of `kind`.
fn adding(kind: Kind) -> Sheet {
    let mut sheet = Sheet::default();
    assert_eq!(step(&mut sheet, Event::Add(kind)), Effect::None);
    sheet
}

fn form(sheet: &Sheet) -> &Form {
    sheet.form().expect("the sheet is open")
}

/// The person types `text` into `field`, in place of what it held.
fn typed(sheet: &mut Sheet, field: Field, text: &str) {
    sheet.field_mut(field).replace_text(text);
    step(sheet, Event::Edited);
}

/// Sign In, with the fields as they read against `store`.
fn submit(sheet: &mut Sheet, store: &MailStore) -> Effect {
    let read = form(sheet).read(store).map(Box::new);
    step(sheet, Event::Submitted(read))
}

/// An iCloud Mail account filled in, ready to try.
fn icloud_filled() -> Sheet {
    let mut sheet = adding(Kind::Icloud);
    typed(&mut sheet, Field::Email, "ploy@icloud.com");
    typed(&mut sheet, Field::Password, "abcd-efgh-ijkl-mnop");
    sheet
}

fn attempt(effect: Effect) -> Attempt {
    let Effect::SignIn(attempt) = effect else { panic!("a sign-in, not {effect:?}") };
    *attempt
}

#[test]
fn add_account_opens_on_the_form_for_its_kind_and_cancel_closes_it() {
    let mut sheet = adding(Kind::Imap);
    assert_eq!(*form(&sheet).purpose(), Purpose::Add(Kind::Imap));
    assert_eq!(*form(&sheet).phase(), Phase::Entering(None));
    assert_eq!(form(&sheet).security(Protocol::Imap), Security::Tls, "IMAP private from the first byte");
    assert_eq!(form(&sheet).security(Protocol::Smtp), Security::StartTls, "SMTP on the submission port");

    typed(&mut sheet, Field::Email, "ploy@ploy.example");
    assert_eq!(step(&mut sheet, Event::Add(Kind::Icloud)), Effect::None);
    assert_eq!(form(&sheet).field(Field::Email).text, "ploy@ploy.example", "a sheet open stays as it is");

    assert_eq!(step(&mut sheet, Event::Cancel), Effect::None);
    assert!(!sheet.is_open());
    assert_eq!(step(&mut sheet, Event::Add(Kind::Icloud)), Effect::None);
    assert_eq!(form(&sheet).field(Field::Email).text, "", "opened again, it starts afresh");
}

#[test]
fn it_can_be_tried_once_what_every_sign_in_needs_is_filled() {
    let mut sheet = adding(Kind::Icloud);
    assert!(!form(&sheet).can_submit());
    typed(&mut sheet, Field::Email, "ploy@icloud.com");
    typed(&mut sheet, Field::Password, " \n ");
    assert!(!form(&sheet).can_submit(), "an app-specific password is no spaces");
    typed(&mut sheet, Field::Password, "abcd");
    assert!(form(&sheet).can_submit());

    step(&mut sheet, Event::Pick(Kind::Imap));
    assert!(!form(&sheet).can_submit(), "another kind of account needs its servers");
    typed(&mut sheet, Field::Host(Protocol::Imap), "imap.ploy.example");
    assert!(!form(&sheet).can_submit());
    typed(&mut sheet, Field::Host(Protocol::Smtp), "smtp.ploy.example");
    assert!(form(&sheet).can_submit());
    typed(&mut sheet, Field::Email, "ploy");
    assert!(!form(&sheet).can_submit(), "an address has an @");
}

#[test]
fn trying_reads_what_was_entered_and_waits_for_the_sign_in() {
    let mut sheet = icloud_filled();
    typed(&mut sheet, Field::Name, " Ploy Siri ");
    typed(&mut sheet, Field::Password, "abcd efgh ijkl mnop");

    let attempt = attempt(submit(&mut sheet, &fixture::demo()));
    assert_eq!((attempt.trial.email.as_str(), attempt.trial.name.as_str()), ("ploy@icloud.com", "Ploy Siri"));
    assert_eq!(attempt.password.expose(), "abcdefghijklmnop", "as iCloud takes it");
    assert_eq!(attempt.renewing, None);
    assert_eq!(*form(&sheet).phase(), Phase::SigningIn);
    assert!(!form(&sheet).can_submit());

    for event in [Event::Edited, Event::Pick(Kind::Imap), Event::Secure(Protocol::Imap, Security::StartTls)] {
        assert_eq!(step(&mut sheet, event), Effect::None);
    }
    assert_eq!(*form(&sheet).phase(), Phase::SigningIn, "the form waits");
    assert_eq!(form(&sheet).kind(), Kind::Icloud);
    assert_eq!(form(&sheet).security(Protocol::Imap), Security::Tls);
    assert_eq!(submit(&mut sheet, &fixture::demo()), Effect::None, "one sign-in at a time");

    assert_eq!(step(&mut sheet, Event::SignedIn(Ok(()))), Effect::None);
    assert!(!sheet.is_open(), "taken: the sheet's work is done");
}

#[test]
fn a_field_to_put_right_says_so_until_the_person_changes_something() {
    let mut sheet = adding(Kind::Icloud);
    typed(&mut sheet, Field::Email, "nok@example.com");
    typed(&mut sheet, Field::Password, "abcd");
    assert_eq!(submit(&mut sheet, &fixture::demo()), Effect::None, "no server is asked");
    let why = form(&sheet).problem(Field::Email).expect("the address to put right");
    assert!(why.starts_with("Use your iCloud Mail address"), "{why}");
    assert_eq!(form(&sheet).problem(Field::Password), None);
    assert!(form(&sheet).can_submit(), "the person may try again as it is");

    typed(&mut sheet, Field::Name, "Nok");
    assert_eq!(*form(&sheet).phase(), Phase::Entering(None));

    let mut store = fixture::demo();
    typed(&mut sheet, Field::Email, "ploy@icloud.com");
    let account = form(&sheet).read(&store).unwrap().trial.account(AccountId(9), fixture::servers());
    store.add_account(account, Vec::new()).unwrap();
    submit(&mut sheet, &store);
    assert_eq!(form(&sheet).problem(Field::Email), Some("ploy@icloud.com is in Ore already."));
}

#[test]
fn servers_that_turn_it_down_say_why_and_the_person_tries_again() {
    let mut sheet = icloud_filled();
    attempt(submit(&mut sheet, &MailStore::new()));
    let why = "iCloud Mail turned down the app-specific password.";
    assert_eq!(step(&mut sheet, Event::SignedIn(Err(why.to_owned()))), Effect::None);
    assert_eq!(form(&sheet).servers_said(), Some(why));
    assert_eq!(form(&sheet).field(Field::Password).text, "abcd-efgh-ijkl-mnop", "what was entered stays");

    let again = attempt(submit(&mut sheet, &MailStore::new()));
    assert_eq!(again.trial.email, "ploy@icloud.com");
    assert_eq!(form(&sheet).servers_said(), None);
    step(&mut sheet, Event::SignedIn(Err(why.to_owned())));
    step(&mut sheet, Event::Secure(Protocol::Smtp, Security::Tls));
    assert_eq!(form(&sheet).servers_said(), None, "changing a server is changing what is tried");
}

#[test]
fn cancel_stops_waiting_for_the_sign_in_and_what_it_comes_to_changes_nothing() {
    let mut sheet = icloud_filled();
    attempt(submit(&mut sheet, &MailStore::new()));
    assert_eq!(step(&mut sheet, Event::Cancel), Effect::StopSigningIn);
    assert!(!sheet.is_open());

    step(&mut sheet, Event::Add(Kind::Icloud));
    assert_eq!(step(&mut sheet, Event::SignedIn(Err("Too late.".to_owned()))), Effect::None);
    assert_eq!(*form(&sheet).phase(), Phase::Entering(None), "an answer nothing waits for");
    step(&mut sheet, Event::SignedIn(Ok(())));
    assert!(sheet.is_open());
}

#[test]
fn picking_another_kind_keeps_what_was_typed() {
    let mut sheet = icloud_filled();
    typed(&mut sheet, Field::Name, "Ploy");
    step(&mut sheet, Event::Pick(Kind::Imap));
    assert_eq!(form(&sheet).kind(), Kind::Imap);
    for (field, text) in [(Field::Name, "Ploy"), (Field::Email, "ploy@icloud.com")] {
        assert_eq!(form(&sheet).field(field).text, text);
    }

    step(&mut sheet, Event::Secure(Protocol::Imap, Security::StartTls));
    assert_eq!(form(&sheet).security(Protocol::Imap), Security::StartTls);
    assert_eq!(form(&sheet).security(Protocol::Smtp), Security::StartTls);
}

#[test]
fn update_password_asks_only_for_the_password_of_an_account_that_signs_in_with_one() {
    let store = fixture::demo();
    let personal = store.account(PERSONAL).unwrap();
    let mut sheet = Sheet::default();
    step(&mut sheet, Event::Renew(store.account(WORK).unwrap()));
    assert!(!sheet.is_open(), "Gmail signs in another way");

    step(&mut sheet, Event::Renew(personal));
    assert_eq!(sheet.renewing(), Some(PERSONAL));
    assert_eq!(form(&sheet).kind(), Kind::Icloud);
    step(&mut sheet, Event::Pick(Kind::Imap));
    assert_eq!(form(&sheet).kind(), Kind::Icloud, "its kind is its own");

    assert!(!form(&sheet).can_submit());
    typed(&mut sheet, Field::Password, "wxyz-wxyz-wxyz-wxyz");
    assert!(form(&sheet).can_submit(), "the password is all it needs");
    let attempt = attempt(submit(&mut sheet, &store));
    assert_eq!(attempt.renewing, Some(PERSONAL));
    assert_eq!(attempt.trial, Trial::renewing(personal).unwrap(), "the servers it signs in to, as they took it");
    assert_eq!(attempt.password.expose(), "wxyz-wxyz-wxyz-wxyz");
}

#[test]
fn the_password_is_never_shown_in_a_debug_print() {
    let sheet = icloud_filled();
    let attempt = form(&sheet).read(&MailStore::new()).unwrap();
    for printed in [format!("{sheet:?}"), format!("{attempt:?}")] {
        assert!(!printed.contains("abcd"), "{printed}");
    }
}

#[test]
fn an_edit_that_arrives_once_the_sheet_closed_lands_nowhere() {
    let mut sheet = icloud_filled();
    step(&mut sheet, Event::Cancel);
    sheet.field_mut(Field::Email).replace_text("late@icloud.com");
    assert_eq!(sheet.field_mut(Field::Email).text, "", "nothing kept it");
    assert!(!sheet.is_open());
}

#[test]
fn what_a_sign_in_came_to_is_said_as_the_trial_words_it() {
    let mut sheet = icloud_filled();
    let attempt = attempt(submit(&mut sheet, &MailStore::new()));
    let not = ore_core::adding::NotSignedIn {
        protocol: Protocol::Imap,
        error: ServerError::Unavailable("No route to host.".to_owned()),
    };
    step(&mut sheet, Event::SignedIn(Err(attempt.trial.why_not(&not))));
    assert_eq!(form(&sheet).servers_said(), Some("Ore couldn’t sign in to imap.mail.me.com. No route to host."));
}

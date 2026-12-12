use ore_core::fixture::{self, PERSONAL, WORK};
use ore_core::{MailStore, ServerError};

use super::*;

/// The sheet open on the form for adding an account of `kind`.
fn adding(kind: Kind) -> Sheet {
    let mut sheet = Sheet::default();
    assert_eq!(step(&mut sheet, Event::Add(Offer::Password(kind))), Effect::None);
    sheet
}

/// The sheet open on adding a Gmail account.
fn adding_gmail() -> Sheet {
    let mut sheet = Sheet::default();
    step(&mut sheet, Event::Add(Offer::Web(Service::Google)));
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

/// What a sign-in with a password tries: its servers, the password, and the account it renews.
fn tried(effect: Effect) -> (Trial, Secret, Option<AccountId>) {
    match attempt(effect) {
        Attempt::Password { trial, password, renewing } => (*trial, password, renewing),
        web => panic!("a sign-in with a password, not {web:?}"),
    }
}

/// The browser was asked to open `page`, and did.
fn opened(page: &str) -> Event<'static> {
    Event::PageOpened { page: page.to_owned(), opened: Ok(()) }
}

#[test]
fn add_account_opens_on_the_form_for_its_kind_and_cancel_closes_it() {
    let mut sheet = adding(Kind::Imap);
    assert_eq!(*form(&sheet).purpose(), Purpose::Add(Offer::Password(Kind::Imap)));
    assert_eq!(*form(&sheet).phase(), Phase::Entering(None));
    assert_eq!(form(&sheet).security(Protocol::Imap), Security::Tls, "IMAP private from the first byte");
    assert_eq!(form(&sheet).security(Protocol::Smtp), Security::StartTls, "SMTP on the submission port");

    typed(&mut sheet, Field::Email, "ploy@ploy.example");
    assert_eq!(step(&mut sheet, Event::Add(Offer::default())), Effect::None);
    assert_eq!(form(&sheet).field(Field::Email).text, "ploy@ploy.example", "a sheet open stays as it is");

    assert_eq!(step(&mut sheet, Event::Cancel), Effect::None);
    assert!(!sheet.is_open());
    assert_eq!(step(&mut sheet, Event::Add(Offer::default())), Effect::None);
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

    step(&mut sheet, Event::Pick(Offer::Password(Kind::Imap)));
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

    let (trial, password, renewing) = tried(submit(&mut sheet, &fixture::demo()));
    assert_eq!((trial.email.as_str(), trial.name.as_str()), ("ploy@icloud.com", "Ploy Siri"));
    assert_eq!(password.expose(), "abcdefghijklmnop", "as iCloud takes it");
    assert_eq!(renewing, None);
    assert_eq!(*form(&sheet).phase(), Phase::SigningIn);
    assert!(!form(&sheet).can_submit());

    let imap = Offer::Password(Kind::Imap);
    for event in [Event::Edited, Event::Pick(imap), Event::Secure(Protocol::Imap, Security::StartTls), opened("x")] {
        assert_eq!(step(&mut sheet, event), Effect::None);
    }
    assert_eq!(*form(&sheet).phase(), Phase::SigningIn, "the form waits");
    assert_eq!(form(&sheet).kind(), Some(Kind::Icloud));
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
    let Ok(Attempt::Password { trial, .. }) = form(&sheet).read(&store) else { panic!("a sign-in with a password") };
    store.add_account(trial.account(AccountId(9), fixture::servers()), Vec::new()).unwrap();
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

    let (again, ..) = tried(submit(&mut sheet, &MailStore::new()));
    assert_eq!(again.email, "ploy@icloud.com");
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

    step(&mut sheet, Event::Add(Offer::default()));
    assert_eq!(step(&mut sheet, Event::SignedIn(Err("Too late.".to_owned()))), Effect::None);
    assert_eq!(*form(&sheet).phase(), Phase::Entering(None), "an answer nothing waits for");
    step(&mut sheet, Event::SignedIn(Ok(())));
    assert!(sheet.is_open());
}

#[test]
fn picking_another_kind_keeps_what_was_typed() {
    let mut sheet = icloud_filled();
    typed(&mut sheet, Field::Name, "Ploy");
    step(&mut sheet, Event::Pick(Offer::Password(Kind::Imap)));
    assert_eq!(form(&sheet).kind(), Some(Kind::Imap));
    for (field, text) in [(Field::Name, "Ploy"), (Field::Email, "ploy@icloud.com")] {
        assert_eq!(form(&sheet).field(field).text, text);
    }

    step(&mut sheet, Event::Secure(Protocol::Imap, Security::StartTls));
    assert_eq!(form(&sheet).security(Protocol::Imap), Security::StartTls);
    assert_eq!(form(&sheet).security(Protocol::Smtp), Security::StartTls);
}

#[test]
fn gmail_is_added_one_way_or_the_other_and_picking_it_again_keeps_the_way_chosen() {
    let mut sheet = adding_gmail();
    typed(&mut sheet, Field::Email, "ploy@gmail.com");
    step(&mut sheet, Event::Instead);
    assert_eq!(form(&sheet).offer(), Some(Offer::Password(Kind::Gmail)));
    step(&mut sheet, Event::Pick(Offer::Web(Service::Google)));
    assert_eq!(form(&sheet).kind(), Some(Kind::Gmail), "Gmail's segment, picked again");
    assert!(!form(&sheet).can_submit(), "no password yet");
    typed(&mut sheet, Field::Password, "abcd efgh ijkl mnop");
    let (trial, password, _) = tried(submit(&mut sheet, &MailStore::new()));
    assert_eq!(
        (trial.kind, trial.email.as_str(), password.expose()),
        (Kind::Gmail, "ploy@gmail.com", "abcdefghijklmnop")
    );

    let mut icloud = adding(Kind::Icloud);
    step(&mut icloud, Event::Instead);
    assert_eq!(form(&icloud).kind(), Some(Kind::Icloud), "iCloud Mail is added one way");
}

#[test]
fn update_password_asks_only_for_the_password_of_an_account_that_signs_in_with_one() {
    let store = fixture::demo();
    let personal = store.account(PERSONAL).unwrap();
    let mut sheet = Sheet::default();
    step(&mut sheet, Event::Renew(personal));
    assert_eq!(sheet.renewing(), Some(PERSONAL));
    assert_eq!(form(&sheet).kind(), Some(Kind::Icloud));
    step(&mut sheet, Event::Pick(Offer::Password(Kind::Imap)));
    assert_eq!(form(&sheet).kind(), Some(Kind::Icloud), "its kind is its own");

    assert!(!form(&sheet).can_submit());
    typed(&mut sheet, Field::Password, "wxyz-wxyz-wxyz-wxyz");
    assert!(form(&sheet).can_submit(), "the password is all it needs");
    let (trial, password, renewing) = tried(submit(&mut sheet, &store));
    assert_eq!(renewing, Some(PERSONAL));
    assert_eq!(trial, Trial::renewing(personal).unwrap(), "the servers it signs in to, as they took it");
    assert_eq!(password.expose(), "wxyz-wxyz-wxyz-wxyz");
}

#[test]
fn an_account_that_signs_in_on_its_services_page_signs_in_there_again() {
    let store = fixture::demo();
    let work = store.account(WORK).unwrap();
    let mut sheet = Sheet::default();
    step(&mut sheet, Event::Renew(work));
    assert_eq!(*form(&sheet).purpose(), Purpose::SignInAgain(Renewal::of(work).unwrap()));
    assert_eq!((sheet.renewing(), form(&sheet).kind()), (Some(WORK), None));
    assert_eq!(form(&sheet).service(), Some(Service::Google));
    assert!(form(&sheet).can_submit(), "it asks for nothing");

    let renew = attempt(submit(&mut sheet, &store));
    assert_eq!(renew, Attempt::Web(WebSignIn::Renew(Renewal::of(work).unwrap())));
    assert_eq!(*form(&sheet).phase(), Phase::InBrowser(Browser::Opening));

    let mut demo = Sheet::default();
    let account = Account::new(AccountId(7), ore_core::Provider::Demo, "demo@ore.example", "Demo");
    step(&mut demo, Event::Renew(&account));
    assert!(!demo.is_open(), "a demo account signs in with nothing");
}

#[test]
fn adding_gmail_sends_the_person_to_googles_page_and_waits_for_them() {
    let mut sheet = adding_gmail();
    assert_eq!((form(&sheet).kind(), form(&sheet).service()), (None, Some(Service::Google)));
    assert!(form(&sheet).can_submit(), "it asks for nothing");
    assert_eq!(attempt(submit(&mut sheet, &fixture::demo())), Attempt::Web(WebSignIn::Add(Service::Google)));
    assert_eq!(*form(&sheet).phase(), Phase::InBrowser(Browser::Opening));
    assert_eq!((form(&sheet).page(), form(&sheet).can_submit()), (None, false));

    step(&mut sheet, Event::Pick(Offer::Password(Kind::Icloud)));
    assert_eq!(form(&sheet).service(), Some(Service::Google), "the person signs in to Gmail meanwhile");
    assert_eq!(step(&mut sheet, opened("https://accounts.example/a")), Effect::None);
    assert_eq!(*form(&sheet).phase(), Phase::InBrowser(Browser::Opened("https://accounts.example/a".to_owned())));
    assert_eq!(form(&sheet).page(), Some("https://accounts.example/a"));
    step(&mut sheet, opened("https://accounts.example/b"));
    assert_eq!(form(&sheet).page(), Some("https://accounts.example/a"), "one page per sign-in");

    assert_eq!(step(&mut sheet, Event::SignedIn(Ok(()))), Effect::None);
    assert!(!sheet.is_open(), "signed in: the account goes in");
}

#[test]
fn a_page_the_browser_didnt_open_is_left_for_the_person_to_open() {
    let mut sheet = adding_gmail();
    attempt(submit(&mut sheet, &MailStore::new()));
    let page = "https://accounts.example/a".to_owned();
    step(&mut sheet, Event::PageOpened { page: page.clone(), opened: Err("No browser.".to_owned()) });
    assert_eq!(*form(&sheet).phase(), Phase::InBrowser(Browser::Unopened { page, why: "No browser.".to_owned() }));
    assert_eq!(form(&sheet).page(), Some("https://accounts.example/a"));
}

#[test]
fn a_sign_in_on_a_page_that_failed_says_why_and_cancel_stops_waiting_for_one() {
    let mut sheet = adding_gmail();
    attempt(submit(&mut sheet, &MailStore::new()));
    step(&mut sheet, opened("https://accounts.example/a"));
    step(&mut sheet, Event::SignedIn(Err("You didn’t allow Ore into your mail.".to_owned())));
    assert_eq!(form(&sheet).servers_said(), Some("You didn’t allow Ore into your mail."));
    assert_eq!((form(&sheet).page(), form(&sheet).can_submit()), (None, true), "the person may try again");

    attempt(submit(&mut sheet, &MailStore::new()));
    assert_eq!(step(&mut sheet, Event::Cancel), Effect::StopSigningIn);
    assert!(!sheet.is_open());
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
    let (trial, ..) = tried(submit(&mut sheet, &MailStore::new()));
    let not = ore_core::adding::NotSignedIn {
        protocol: Protocol::Imap,
        error: ServerError::Unavailable("No route to host.".to_owned()),
    };
    step(&mut sheet, Event::SignedIn(Err(trial.why_not(&not))));
    assert_eq!(form(&sheet).servers_said(), Some("Ore couldn’t sign in to imap.mail.me.com. No route to host."));
}

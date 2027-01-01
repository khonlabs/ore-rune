use ore_core::adding::Preset;
use ore_core::fixture::{self, PERSONAL, WORK};
use ore_core::{MailStore, ServerError};

use super::*;

/// The sheet open on the form for adding an account of `kind`.
fn adding(kind: Kind) -> Sheet {
    let mut sheet = Sheet::default();
    assert_eq!(step(&mut sheet, Event::Add(Offer::Password(kind))), Effect::None);
    sheet
}

/// The sheet open on adding an account signed in to `via` its service's page.
fn adding_on_page(via: Via) -> Sheet {
    let mut sheet = Sheet::default();
    step(&mut sheet, Event::Add(Offer::Web(via)));
    sheet
}

/// The client the person's file is of.
fn client() -> GoogleClient {
    GoogleClient { id: "1-a.apps.googleusercontent.com".to_owned(), secret: Secret::new("shh"), project: None }
}

/// What signing in failed with, as the sheet says it.
fn said(sheet: &Sheet) -> Option<&str> {
    form(sheet).servers_said().map(|failure| failure.why.as_str())
}

fn form(sheet: &Sheet) -> &Form {
    sheet.form().expect("the sheet is open")
}

/// The person types `text` into `field`, in place of what it held.
fn typed(sheet: &mut Sheet, field: Field, text: &str) {
    sheet.field_mut(field).unwrap().replace_text(text);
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

    let mut sheet = adding(Kind::Imap);
    typed(&mut sheet, Field::Email, "ploy@ploy.example");
    typed(&mut sheet, Field::Password, "correct horse");
    assert!(!form(&sheet).can_submit(), "servers Ore doesn't know are needed too");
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

    let other = Offer::Web(Via::OwnGoogle);
    for event in [
        Event::Edited,
        Event::Choose,
        Event::Turn(other),
        Event::EditServers,
        Event::Secure(Protocol::Imap, Security::StartTls),
        opened("x"),
    ] {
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
    assert_eq!(step(&mut sheet, Event::SignedIn(Err(why.to_owned().into()))), Effect::None);
    assert_eq!(said(&sheet), Some(why));
    assert_eq!(form(&sheet).field(Field::Password).text, "abcd-efgh-ijkl-mnop", "what was entered stays");

    let (again, ..) = tried(submit(&mut sheet, &MailStore::new()));
    assert_eq!(again.email, "ploy@icloud.com");
    assert_eq!(said(&sheet), None);
    step(&mut sheet, Event::SignedIn(Err(why.to_owned().into())));
    step(&mut sheet, Event::Secure(Protocol::Smtp, Security::Tls));
    assert_eq!(said(&sheet), None, "changing a server is changing what is tried");
}

#[test]
fn cancel_stops_waiting_for_the_sign_in_and_what_it_comes_to_changes_nothing() {
    let mut sheet = icloud_filled();
    attempt(submit(&mut sheet, &MailStore::new()));
    assert_eq!(step(&mut sheet, Event::Cancel), Effect::StopSigningIn);
    assert!(!sheet.is_open());

    step(&mut sheet, Event::Add(Offer::default()));
    assert_eq!(step(&mut sheet, Event::SignedIn(Err("Too late.".to_owned().into()))), Effect::None);
    assert_eq!(*form(&sheet).phase(), Phase::Entering(None), "an answer nothing waits for");
    step(&mut sheet, Event::SignedIn(Ok(())));
    assert!(sheet.is_open());
}

#[test]
fn add_account_starts_on_the_providers_and_back_returns_to_them() {
    let mut sheet = Sheet::default();
    assert_eq!(step(&mut sheet, Event::Choose), Effect::None);
    assert!(matches!(sheet, Sheet::Choosing));
    assert!(sheet.is_open() && sheet.form().is_none() && sheet.field_mut(Field::Email).is_none());

    step(&mut sheet, Event::Add(Offer::Password(Kind::Icloud)));
    typed(&mut sheet, Field::Email, "ploy@icloud.com");
    assert!(form(&sheet).goes_back());
    step(&mut sheet, Event::Choose);
    assert!(matches!(sheet, Sheet::Choosing));
    step(&mut sheet, Event::Add(Offer::Password(Kind::Gmail)));
    assert_eq!(form(&sheet).field(Field::Email).text, "", "another provider's address is another");

    step(&mut sheet, Event::Choose);
    assert_eq!(step(&mut sheet, Event::Cancel), Effect::None, "nothing to stop");
    assert!(!sheet.is_open());

    step(&mut sheet, Event::Renew(fixture::demo().account(PERSONAL).unwrap()));
    assert!(!form(&sheet).goes_back(), "an account Ore has is no provider to choose");
    step(&mut sheet, Event::Choose);
    assert_eq!(sheet.renewing(), Some(PERSONAL));
}

#[test]
fn a_provider_ore_knows_needs_no_servers_until_the_person_edits_them() {
    let mut sheet = adding(Kind::Preset(Preset::Naver));
    typed(&mut sheet, Field::Name, "Ploy");
    typed(&mut sheet, Field::Email, "ploy@naver.com");
    typed(&mut sheet, Field::Password, "ABCD EFGH IJKL");
    assert!(form(&sheet).can_submit());
    let Ok(Attempt::Password { trial, password, .. }) = form(&sheet).read(&MailStore::new()) else {
        panic!("a sign-in with a password")
    };
    assert_eq!((trial.imap.host(), trial.smtp.host()), ("imap.naver.com", "smtp.naver.com"));
    assert_eq!(password.expose(), "ABCDEFGHIJKL");

    step(&mut sheet, Event::EditServers);
    assert_eq!(form(&sheet).kind(), Some(Kind::Imap));
    for (field, text) in [
        (Field::Name, "Ploy"),
        (Field::Email, "ploy@naver.com"),
        (Field::Password, "ABCD EFGH IJKL"),
        (Field::Host(Protocol::Imap), "imap.naver.com"),
        (Field::Host(Protocol::Smtp), "smtp.naver.com"),
        (Field::Port(Protocol::Smtp), ""),
    ] {
        assert_eq!(form(&sheet).field(field).text, text, "{field:?}");
    }
    assert_eq!(form(&sheet).security(Protocol::Imap), Security::Tls);
    assert_eq!(form(&sheet).security(Protocol::Smtp), Security::StartTls, "as Naver has it");

    let mut icloud = icloud_filled();
    step(&mut icloud, Event::EditServers);
    assert_eq!(form(&icloud).kind(), Some(Kind::Icloud), "its servers are always the same");
}

#[test]
fn gmail_is_added_any_of_its_ways_and_what_was_typed_stays() {
    let mut sheet = adding(Kind::Gmail);
    typed(&mut sheet, Field::Email, "ploy@gmail.com");
    for way in [Offer::Web(Via::OwnGoogle), Offer::Web(Via::FounderGoogle)] {
        step(&mut sheet, Event::Turn(way));
        assert_eq!(form(&sheet).offer(), Some(way));
        assert!(!form(&sheet).can_submit(), "nothing given for it yet");
    }
    for other in [Offer::Web(Via::Microsoft), Offer::Password(Kind::Icloud)] {
        step(&mut sheet, Event::Turn(other));
        assert_eq!(form(&sheet).offer(), Some(Offer::Web(Via::FounderGoogle)), "no way to add Gmail");
    }

    step(&mut sheet, Event::Turn(Offer::Password(Kind::Gmail)));
    typed(&mut sheet, Field::Password, "abcd efgh ijkl mnop");
    let (trial, password, _) = tried(submit(&mut sheet, &MailStore::new()));
    assert_eq!(
        (trial.kind, trial.email.as_str(), password.expose()),
        (Kind::Gmail, "ploy@gmail.com", "abcdefghijklmnop")
    );

    let mut icloud = adding(Kind::Icloud);
    step(&mut icloud, Event::Turn(Offer::Web(Via::OwnGoogle)));
    assert_eq!(form(&icloud).kind(), Some(Kind::Icloud), "iCloud Mail is added one way");
}

#[test]
fn a_client_of_the_persons_own_signs_in_once_its_file_is_read() {
    let mut sheet = adding_on_page(Via::OwnGoogle);
    let (first, second) = (PathBuf::from("/first.json"), PathBuf::from("/second.json"));
    assert!(!form(&sheet).can_submit());
    assert_eq!(step(&mut sheet, Event::ChoseClient(first.clone())), Effect::ReadClient(first.clone()));
    assert!(!form(&sheet).can_submit(), "not until it is read");
    step(&mut sheet, Event::ClientRead { file: first.clone(), read: Err("Not a client’s.".to_owned()) });
    assert_eq!(*form(&sheet).client(), ClientFile::Unread("Not a client’s.".to_owned()));
    assert!(!form(&sheet).can_submit());

    step(&mut sheet, Event::ChoseClient(second.clone()));
    step(&mut sheet, Event::ClientRead { file: first, read: Ok(client()) });
    assert_eq!(*form(&sheet).client(), ClientFile::Reading(second.clone()), "an answer about another file");
    step(&mut sheet, Event::ClientRead { file: second, read: Ok(client()) });
    let access = Access::OwnGoogle(client());
    assert_eq!(attempt(submit(&mut sheet, &MailStore::new())), Attempt::Web(WebSignIn::Add(access)));
    assert_eq!(
        step(&mut sheet, Event::ChoseClient(PathBuf::from("/third.json"))),
        Effect::None,
        "one sign-in at a time"
    );
}

#[test]
fn the_founders_client_signs_in_with_the_code_as_it_was_given() {
    let mut sheet = adding_on_page(Via::FounderGoogle);
    typed(&mut sheet, Field::FounderCode, " \n");
    assert!(!form(&sheet).can_submit());
    typed(&mut sheet, Field::FounderCode, "open sesame\n");
    let access = Access::FounderGoogle(Secret::new("open sesame"));
    assert_eq!(attempt(submit(&mut sheet, &MailStore::new())), Attempt::Web(WebSignIn::Add(access)));
}

#[test]
fn reconnect_asks_only_for_the_password_of_an_account_that_signs_in_with_one() {
    let store = fixture::demo();
    let personal = store.account(PERSONAL).unwrap();
    let mut sheet = Sheet::default();
    step(&mut sheet, Event::Renew(personal));
    assert_eq!(sheet.renewing(), Some(PERSONAL));
    assert_eq!(form(&sheet).kind(), Some(Kind::Icloud));
    step(&mut sheet, Event::Add(Offer::OTHER));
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
fn a_google_account_signs_in_again_through_the_client_ore_kept_or_another() {
    let store = fixture::demo();
    let work = store.account(WORK).unwrap();
    let renewal = Renewal::of(work).unwrap();
    let mut sheet = Sheet::default();
    assert_eq!(step(&mut sheet, Event::Renew(work)), Effect::FindClient(WORK));
    assert_eq!((sheet.renewing(), form(&sheet).kind()), (Some(WORK), None));
    assert_eq!(form(&sheet).service(), Some(Service::Google));
    assert!(!form(&sheet).can_submit(), "Ore looks for its client first");

    step(&mut sheet, Event::ClientKept { account: PERSONAL, kept: false });
    step(&mut sheet, Event::ClientKept { account: WORK, kept: true });
    step(&mut sheet, Event::ClientKept { account: WORK, kept: false });
    let through = |through| Purpose::SignInAgain { renewal: renewal.clone(), through };
    assert_eq!(*form(&sheet).purpose(), through(Again::Before), "asked once, and answered");
    assert!(form(&sheet).can_submit(), "it asks for nothing");

    step(&mut sheet, Event::PickAgain(Some(Via::FounderGoogle)));
    assert_eq!(*form(&sheet).purpose(), through(Again::Given { via: Via::FounderGoogle, kept: true }));
    assert!(!form(&sheet).can_submit(), "it asks for the code");
    step(&mut sheet, Event::PickAgain(Some(Via::Microsoft)));
    step(&mut sheet, Event::PickAgain(None));
    let renew = attempt(submit(&mut sheet, &store));
    assert_eq!(renew, Attempt::Web(WebSignIn::Renew(renewal, None)));
    assert_eq!(*form(&sheet).phase(), Phase::InBrowser(Browser::Opening));
}

#[test]
fn a_google_account_whose_client_wasnt_kept_signs_in_again_through_one_the_person_gives() {
    let store = fixture::demo();
    let work = store.account(WORK).unwrap();
    let mut sheet = Sheet::default();
    step(&mut sheet, Event::Renew(work));
    step(&mut sheet, Event::ClientKept { account: WORK, kept: false });
    let own = Again::Given { via: Via::OwnGoogle, kept: false };
    assert_eq!(own.choices(Service::Google), [Some(Via::OwnGoogle), Some(Via::FounderGoogle)]);
    step(&mut sheet, Event::PickAgain(None));
    let renewal = Renewal::of(work).unwrap();
    assert_eq!(*form(&sheet).purpose(), Purpose::SignInAgain { renewal: renewal.clone(), through: own });

    step(&mut sheet, Event::ChoseClient(PathBuf::from("/a.json")));
    step(&mut sheet, Event::ClientRead { file: PathBuf::from("/a.json"), read: Ok(client()) });
    let renew = Attempt::Web(WebSignIn::Renew(renewal, Some(Access::OwnGoogle(client()))));
    assert_eq!(attempt(submit(&mut sheet, &store)), renew);
}

#[test]
fn an_account_with_one_client_at_its_service_signs_in_again_at_once_and_a_demo_one_never() {
    let outlook = Account::new(
        AccountId(7),
        ore_core::Provider::Microsoft(ore_core::Directory::Personal),
        "nok@outlook.com",
        "Nok",
    );
    let mut sheet = Sheet::default();
    assert_eq!(step(&mut sheet, Event::Renew(&outlook)), Effect::None, "nothing to look for");
    assert!(form(&sheet).can_submit());
    let renewal = Renewal::of(&outlook).unwrap();
    assert_eq!(attempt(submit(&mut sheet, &MailStore::new())), Attempt::Web(WebSignIn::Renew(renewal, None)));

    let mut demo = Sheet::default();
    let account = Account::new(AccountId(7), ore_core::Provider::Demo, "demo@ore.example", "Demo");
    step(&mut demo, Event::Renew(&account));
    assert!(!demo.is_open(), "a demo account signs in with nothing");
}

#[test]
fn a_sign_in_on_a_page_sends_the_person_there_and_waits_for_them() {
    let mut sheet = adding_on_page(Via::Microsoft);
    assert_eq!((form(&sheet).kind(), form(&sheet).service()), (None, Some(Service::Microsoft)));
    assert!(form(&sheet).can_submit(), "it asks for nothing");
    assert_eq!(attempt(submit(&mut sheet, &fixture::demo())), Attempt::Web(WebSignIn::Add(Access::Microsoft)));
    assert_eq!(*form(&sheet).phase(), Phase::InBrowser(Browser::Opening));
    assert_eq!((form(&sheet).page(), form(&sheet).can_submit()), (None, false));

    step(&mut sheet, Event::Choose);
    assert_eq!(form(&sheet).service(), Some(Service::Microsoft), "the person signs in to Outlook meanwhile");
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
    let mut sheet = adding_on_page(Via::Microsoft);
    attempt(submit(&mut sheet, &MailStore::new()));
    let page = "https://accounts.example/a".to_owned();
    step(&mut sheet, Event::PageOpened { page: page.clone(), opened: Err("No browser.".to_owned()) });
    assert_eq!(*form(&sheet).phase(), Phase::InBrowser(Browser::Unopened { page, why: "No browser.".to_owned() }));
    assert_eq!(form(&sheet).page(), Some("https://accounts.example/a"));
}

#[test]
fn a_sign_in_on_a_page_that_failed_says_why_and_cancel_stops_waiting_for_one() {
    let mut sheet = adding_on_page(Via::Microsoft);
    attempt(submit(&mut sheet, &MailStore::new()));
    step(&mut sheet, opened("https://accounts.example/a"));
    step(&mut sheet, Event::SignedIn(Err("You didn’t allow Ore into your mail.".to_owned().into())));
    assert_eq!(said(&sheet), Some("You didn’t allow Ore into your mail."));
    assert_eq!((form(&sheet).page(), form(&sheet).can_submit()), (None, true), "the person may try again");

    attempt(submit(&mut sheet, &MailStore::new()));
    assert_eq!(step(&mut sheet, Event::Cancel), Effect::StopSigningIn);
    assert!(!sheet.is_open());
}

#[test]
fn what_signs_in_is_never_shown_in_a_debug_print() {
    let mut founders = adding_on_page(Via::FounderGoogle);
    typed(&mut founders, Field::FounderCode, "abcd");
    for sheet in [icloud_filled(), founders] {
        let attempt = form(&sheet).read(&MailStore::new()).unwrap();
        for printed in [format!("{sheet:?}"), format!("{attempt:?}")] {
            assert!(!printed.contains("abcd"), "{printed}");
        }
    }
}

#[test]
fn an_edit_that_arrives_once_the_sheet_closed_lands_nowhere() {
    let mut sheet = icloud_filled();
    step(&mut sheet, Event::Cancel);
    assert!(sheet.field_mut(Field::Email).is_none(), "nothing keeps it");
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
    step(&mut sheet, Event::SignedIn(Err(trial.why_not(&not).into())));
    assert_eq!(said(&sheet), Some("Ore couldn’t sign in to imap.mail.me.com. No route to host."));
}

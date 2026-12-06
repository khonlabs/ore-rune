use ore_core::adding::Field;
use ore_core::fixture::{self, PERSONAL};
use ore_core::{Protocol, Security};
use ore_ui::Theme;
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

use super::*;

struct Host {
    theme: Theme,
    store: MailStore,
    sheet: Sheet,
    /// The sign-ins asked for, in turn.
    attempts: Vec<Attempt>,
    /// How many times waiting for one was stopped.
    stopped: usize,
}

impl AccountsHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn sheet(&self) -> &Sheet {
        &self.sheet
    }

    fn sheet_mut(&mut self) -> &mut Sheet {
        &mut self.sheet
    }

    fn sign_in(&mut self, attempt: Attempt) {
        self.attempts.push(attempt);
    }

    fn stop_signing_in(&mut self) {
        self.stopped += 1;
    }
}

/// The welcome filling the window, with the sheet over it.
fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(false);
    let mut layer = Vec::new();
    overlay(host, scheme, &mut layer);
    rune_kit::root(welcome::<Host>(scheme), layer)
}

fn window(store: MailStore) -> Runtime<Host> {
    let host = Host { theme: Theme::ore(), store, sheet: Sheet::default(), attempts: Vec::new(), stopped: 0 };
    let mut rt = Runtime::new(host, view, (900.0, 700.0), Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    rt
}

fn settle(rt: &mut Runtime<Host>) {
    rt.frame(1.0 / 60.0);
    rt.frame(1.0);
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    assert!(rt.find(key).is_some(), "no {key} to click");
    rt.click(key);
    settle(rt);
}

/// Clicks into `field` and types `text` there.
fn type_into(rt: &mut Runtime<Host>, field: Field, text: &str) {
    click(rt, &sheet::key(field));
    rt.key(KeyEvent { key: Key::Text(text.to_owned()), mods: Mods::default() });
    settle(rt);
}

fn press(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

fn texts(rt: &Runtime<Host>) -> Vec<String> {
    rt.elements().into_iter().filter(|element| !element.exiting).filter_map(|element| element.text).collect()
}

fn shows(rt: &Runtime<Host>, part: &str) -> bool {
    texts(rt).iter().any(|text| text.contains(part))
}

fn shown(rt: &Runtime<Host>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

/// Presses the segment named `name`.
fn pick(rt: &mut Runtime<Host>, name: &str) {
    let segment =
        rt.elements().into_iter().find(|e| !e.exiting && e.role == "radio" && e.label.as_deref() == Some(name));
    let [x, y, w, h] = segment.unwrap_or_else(|| panic!("a segment named {name}")).rect;
    let (x, y) = (x + w / 2.0, y + h / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// Whether the field keyed `key` edits a secret: masked, and kept from copies and the undo history.
fn secure(rt: &Runtime<Host>, key: &str) -> bool {
    let elements = rt.elements();
    let field = elements.iter().find(|element| element.key.as_deref() == Some(key));
    let path = &field.unwrap_or_else(|| panic!("no {key}")).path;
    elements.iter().any(|element| element.path.starts_with(path.as_str()) && rt.element_is_secure(&element.path))
}

fn form(rt: &Runtime<Host>) -> &Form {
    rt.state.sheet.form().expect("the sheet is open")
}

#[test]
fn the_welcome_offers_each_kind_of_account_and_opens_its_form() {
    let mut rt = window(MailStore::new());
    assert!(shows(&rt, "Welcome to Ore") && shows(&rt, "Add an account to get started."));
    assert!(shows(&rt, "iCloud Mail") && shows(&rt, "Other Mail Server"));
    assert!(!shown(&rt, "account-sheet"));

    click(&mut rt, "welcome-add-imap");
    assert_eq!(*form(&rt).purpose(), Purpose::Add(Kind::Imap));
    assert!(shows(&rt, "Add Account") && shows(&rt, "Incoming Mail (IMAP)") && shows(&rt, "Outgoing Mail (SMTP)"));
    assert!(shown(&rt, "account-sheet-imap-host") && shown(&rt, "account-sheet-smtp-username"));
    assert!(!shown(&rt, "account-sheet-app-specific-passwords"));

    pick(&mut rt, "iCloud Mail");
    assert_eq!(form(&rt).kind(), Kind::Icloud);
    assert!(!shown(&rt, "account-sheet-imap-host"), "iCloud's servers are known");
    assert!(shows(&rt, "App-Specific Password") && shown(&rt, "account-sheet-app-specific-passwords"));

    click(&mut rt, "account-sheet-cancel");
    assert!(!rt.state.sheet.is_open() && !shown(&rt, "account-sheet"));
}

#[test]
fn sign_in_waits_until_the_form_has_what_it_needs_then_hands_the_host_what_to_try() {
    let mut rt = window(fixture::demo());
    click(&mut rt, "welcome-add-icloud");
    type_into(&mut rt, Field::Name, "Ploy Siri");
    type_into(&mut rt, Field::Email, "ploy@icloud.com");
    click(&mut rt, "account-sheet-submit");
    assert!(rt.state.attempts.is_empty(), "Sign In waits for the password");

    type_into(&mut rt, Field::Password, "abcd efgh ijkl mnop");
    assert!(secure(&rt, "account-sheet-password") && !secure(&rt, "account-sheet-email"), "a password field");
    assert!(!shows(&rt, "abcd"), "the password shows as dots");

    click(&mut rt, "account-sheet-submit");
    let [attempt] = rt.state.attempts.as_slice() else { panic!("one sign-in, not {:?}", rt.state.attempts) };
    assert_eq!((attempt.trial.email.as_str(), attempt.trial.name.as_str()), ("ploy@icloud.com", "Ploy Siri"));
    assert_eq!(attempt.password.expose(), "abcdefghijklmnop");
    assert!(shown(&rt, "account-sheet-signing-in") && shows(&rt, "Signing in…"));
    click(&mut rt, "account-sheet-submit");
    assert_eq!(rt.state.attempts.len(), 1, "one sign-in at a time");

    rt.update(|host, _| signed_in(host, Ok(())));
    settle(&mut rt);
    assert!(!rt.state.sheet.is_open() && !shown(&rt, "account-sheet"));
}

#[test]
fn return_in_a_field_tries_and_a_field_to_put_right_says_why_under_it() {
    let mut rt = window(fixture::demo());
    click(&mut rt, "welcome-add-icloud");
    type_into(&mut rt, Field::Email, "nok@example.com");
    type_into(&mut rt, Field::Password, "abcd");
    press(&mut rt, Key::Enter);

    assert!(rt.state.attempts.is_empty(), "no server is asked");
    assert!(shows(&rt, "Use your iCloud Mail address (name@icloud.com)"));
    assert!(form(&rt).problem(Field::Email).is_some(), "the field to put right is marked");

    type_into(&mut rt, Field::Email, "x");
    assert!(!shows(&rt, "Use your iCloud Mail address"), "a change and it goes");
}

#[test]
fn what_the_servers_said_shows_and_cancel_stops_waiting() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-imap");
    type_into(&mut rt, Field::Email, "ploy@ploy.example");
    type_into(&mut rt, Field::Password, "correct horse");
    type_into(&mut rt, Field::Host(Protocol::Imap), "imap.ploy.example");
    type_into(&mut rt, Field::Host(Protocol::Smtp), "smtp.ploy.example");
    pick(&mut rt, "TLS");
    let smtp_tls = rt.elements().into_iter().filter(|e| e.role == "radio" && e.label.as_deref() == Some("TLS")).count();
    assert_eq!(smtp_tls, 2, "a choice for each server");
    assert_eq!(form(&rt).security(Protocol::Imap), Security::Tls);

    click(&mut rt, "account-sheet-submit");
    let attempt = rt.state.attempts.last().expect("a sign-in").clone();
    assert_eq!(attempt.trial.imap.host(), "imap.ploy.example");
    assert_eq!(attempt.password.expose(), "correct horse", "taken as typed");
    let why = "imap.ploy.example turned down the IMAP username or password.";
    rt.update(|host, _| signed_in(host, Err(why.to_owned())));
    settle(&mut rt);
    assert!(shown(&rt, "account-sheet-servers-said") && shows(&rt, why));

    click(&mut rt, "account-sheet-submit");
    assert_eq!(rt.state.attempts.len(), 2, "tried again as it is");
    click(&mut rt, "account-sheet-cancel");
    assert_eq!(rt.state.stopped, 1);
    assert!(!rt.state.sheet.is_open());
}

#[test]
fn password_required_asks_for_the_accounts_password_and_saves_it() {
    let mut rt = window(fixture::demo());
    rt.update(|host, _| renew(host, PERSONAL));
    settle(&mut rt);
    assert!(shows(&rt, "Password Required") && shows(&rt, "Enter a new app-specific password for nok@example.com"));
    assert!(!shown(&rt, "account-sheet-kind") && !shown(&rt, "account-sheet-email"), "only the password");
    assert!(shows(&rt, "Save"));

    rt.key(KeyEvent { key: Key::Text("wxyz-wxyz-wxyz-wxyz".to_owned()), mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(form(&rt).field(Field::Password).text, "wxyz-wxyz-wxyz-wxyz", "the password field has focus");
    click(&mut rt, "account-sheet-submit");
    assert_eq!(rt.state.attempts.last().map(|attempt| attempt.renewing), Some(Some(PERSONAL)));
}

#[test]
fn the_sheet_closes_when_the_account_it_renews_is_removed() {
    let mut rt = window(fixture::demo());
    rt.update(|host, _| renew(host, PERSONAL));
    settle(&mut rt);
    rt.update(|host, _| {
        host.store.remove_account(PERSONAL).unwrap();
        refresh(host);
    });
    settle(&mut rt);
    assert!(!rt.state.sheet.is_open() && !shown(&rt, "account-sheet"));
}

#[test]
fn escape_closes_the_sheet() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-icloud");
    press(&mut rt, Key::Escape);
    assert!(!rt.state.sheet.is_open());
}

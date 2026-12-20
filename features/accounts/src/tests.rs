use ore_core::adding::{Field, Kind, Renewal, Trial, WebSignIn};
use ore_core::fixture::{self, PERSONAL, WORK};
use ore_core::{Protocol, Secret, Security};
use ore_ui::{Contrast, PaneStyle, Theme};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

use super::*;

struct Host {
    theme: Theme,
    store: MailStore,
    sheet: Sheet,
    /// Whether people can sign in on Google's page.
    /// The services whose pages Ore can sign in on.
    on_web: Vec<Service>,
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

    fn signs_in_on(&self, service: Service) -> bool {
        self.on_web.contains(&service)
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
    let scheme = host.theme.scheme(false, Contrast::Standard, PaneStyle::Separate);
    let mut layer = Vec::new();
    overlay(host, scheme, &mut layer);
    rune_kit::root(welcome(host, scheme, None), layer)
}

fn window(store: MailStore) -> Runtime<Host> {
    window_of(store, (900.0, 700.0))
}

/// A window `size` points across and down, on `store`.
fn window_of(store: MailStore, size: (f32, f32)) -> Runtime<Host> {
    let on_web = vec![Service::Google, Service::Microsoft];
    let host = Host { theme: Theme::ore(), store, sheet: Sheet::default(), on_web, attempts: Vec::new(), stopped: 0 };
    let mut rt = Runtime::new(host, view, size, Env { system_dark: false, scale: 1.0 });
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

/// What the last sign-in with a password asked for tries: its servers, the password, and the
/// account it renews.
fn tried(rt: &Runtime<Host>) -> (&Trial, &Secret, Option<AccountId>) {
    match rt.state.attempts.last() {
        Some(Attempt::Password { trial, password, renewing }) => (trial, password, *renewing),
        other => panic!("a sign-in with a password, not {other:?}"),
    }
}

#[test]
fn the_welcome_offers_each_kind_of_account_and_opens_its_form() {
    let mut rt = window(MailStore::new());
    assert!(shows(&rt, "Welcome to Ore") && shows(&rt, "Add an account to begin."));
    assert!(shows(&rt, "iCloud Mail") && shows(&rt, "Gmail") && shows(&rt, "Other Mail Server"));
    assert!(shown(&rt, "welcome-mark") && shown(&rt, "welcome-foot"));
    assert!(!shown(&rt, "account-sheet"));

    click(&mut rt, "welcome-add-imap");
    assert_eq!(*form(&rt).purpose(), Purpose::Add(Offer::Password(Kind::Imap)));
    assert!(shows(&rt, "Add Account") && shows(&rt, "Incoming Mail (IMAP)") && shows(&rt, "Outgoing Mail (SMTP)"));
    assert!(shown(&rt, "account-sheet-imap-host") && shown(&rt, "account-sheet-smtp-username"));
    assert!(!shown(&rt, "account-sheet-app-specific-passwords"));

    pick(&mut rt, "iCloud Mail");
    assert_eq!(form(&rt).kind(), Some(Kind::Icloud));
    assert!(!shown(&rt, "account-sheet-imap-host"), "iCloud's servers are known");
    assert!(shows(&rt, "App-Specific Password") && shown(&rt, "account-sheet-app-specific-passwords"));

    click(&mut rt, "account-sheet-cancel");
    assert!(!rt.state.sheet.is_open() && !shown(&rt, "account-sheet"));
}

/// Whether the element keyed `key` lies within the one keyed `within`.
fn inside(rt: &Runtime<Host>, key: &str, within: &str) -> bool {
    let elements = rt.elements();
    let path = |key: &str| elements.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| &e.path);
    let (Some(path), Some(within)) = (path(key), path(within)) else { return false };
    path != within && path.starts_with(within.as_str())
}

/// The accessible label of the element keyed `key`.
fn label(rt: &Runtime<Host>, key: &str) -> Option<String> {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).and_then(|e| e.label)
}

#[test]
fn the_welcome_puts_gmail_first_and_lists_every_other_kind_of_account_below_it() {
    let mut rt = window(MailStore::new());
    assert!(shows(&rt, "Continue with Gmail") && shows(&rt, "on Google’s own page"));
    assert!(!inside(&rt, "welcome-add-gmail", "welcome-others"), "Gmail stands apart, as the one emphasised");
    for row in ["welcome-add-icloud", "welcome-add-outlook", "welcome-add-imap"] {
        assert!(inside(&rt, row, "welcome-others"), "{row} is a row in the list");
    }
    assert_eq!(label(&rt, "welcome-add-outlook").as_deref(), Some("Outlook, Outlook.com and Microsoft 365"));

    click(&mut rt, "welcome-add-gmail");
    assert_eq!(*form(&rt).purpose(), Purpose::Add(Offer::Web(Service::Google)));
    let segments: Vec<String> =
        rt.elements().into_iter().filter(|e| !e.exiting && e.role == "radio").filter_map(|e| e.label).collect();
    assert_eq!(segments.first().map(String::as_str), Some("Gmail"), "first in Add Account too");
}

#[test]
fn where_ore_cant_sign_in_on_googles_page_gmail_comes_first_with_an_app_password() {
    let mut rt = window(MailStore::new());
    rt.update(|host, _| host.on_web.clear());
    settle(&mut rt);
    assert!(shows(&rt, "Continue with Gmail") && shows(&rt, "app password from your Google Account"));
    assert!(!shown(&rt, "welcome-add-outlook"));

    rt.update(|host, _| add(host, Offer::default()));
    settle(&mut rt);
    assert_eq!(*form(&rt).purpose(), Purpose::Add(Offer::Password(Kind::Gmail)), "never a page Ore can't open");
    click(&mut rt, "account-sheet-cancel");
    rt.update(|host, _| add(host, Offer::Web(Service::Microsoft)));
    settle(&mut rt);
    assert!(!rt.state.sheet.is_open(), "Outlook has no other way in");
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
    assert_eq!(rt.state.attempts.len(), 1);
    let (trial, password, _) = tried(&rt);
    assert_eq!((trial.email.as_str(), trial.name.as_str()), ("ploy@icloud.com", "Ploy Siri"));
    assert_eq!(password.expose(), "abcdefghijklmnop");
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
fn another_servers_form_scrolls_in_ores_smallest_window_its_buttons_in_view() {
    let mut rt = window_of(MailStore::new(), (720.0, 480.0));
    click(&mut rt, "welcome-add-imap");
    let drawn = |rt: &Runtime<Host>, key: &str| rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0;
    let buttons = drawn(&rt, "account-sheet-submit");
    let last = sheet::key(Field::Username(Protocol::Smtp));
    assert!(buttons[1] + buttons[3] <= 480.0, "Sign In is in the window");
    assert!(drawn(&rt, &last)[1] > buttons[1], "the form runs on past the buttons");

    let (x, y) = rt.find("account-sheet-guide").expect("the guide is drawn");
    rt.wheel(x, y, -1000.0);
    settle(&mut rt);
    let field = drawn(&rt, &last);
    assert!(field[1] + field[3] <= buttons[1], "scrolled to its end, the last field shows above the buttons");
    assert_eq!(drawn(&rt, "account-sheet-submit"), buttons, "the buttons stay where they were");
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
    let (trial, password, _) = tried(&rt);
    assert_eq!(trial.imap.host(), "imap.ploy.example");
    assert_eq!(password.expose(), "correct horse", "taken as typed");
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
    assert!(shows(&rt, "Password Required") && shows(&rt, "nok@example.com"), "names the account");
    assert!(shows(&rt, "Enter a new app-specific password.") && shown(&rt, "account-sheet-app-specific-passwords"));
    assert!(!shown(&rt, "account-sheet-kind") && !shown(&rt, "account-sheet-email"), "only the password");
    assert!(shows(&rt, "Save"));

    rt.key(KeyEvent { key: Key::Text("wxyz-wxyz-wxyz-wxyz".to_owned()), mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(form(&rt).field(Field::Password).text, "wxyz-wxyz-wxyz-wxyz", "the password field has focus");
    click(&mut rt, "account-sheet-submit");
    assert_eq!(tried(&rt).2, Some(PERSONAL));
}

#[test]
fn gmail_signs_in_on_googles_page_and_the_sheet_waits_for_the_person() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-gmail");
    assert!(shows(&rt, "Sign in on Google’s own page") && shows(&rt, "Sign In with Google…"));
    assert!(!shown(&rt, "account-sheet-email") && !shown(&rt, "account-sheet-password"), "it asks for nothing");

    click(&mut rt, "account-sheet-submit");
    assert_eq!(rt.state.attempts, [Attempt::Web(WebSignIn::Add(Service::Google))]);
    assert!(shows(&rt, "Opening Google’s page…") && !shown(&rt, "account-sheet-open-page"));

    rt.update(|host, _| page_opened(host, "https://accounts.example/sign-in".to_owned(), Ok(())));
    settle(&mut rt);
    assert!(shows(&rt, "Waiting for you to sign in…") && shows(&rt, "Open Google’s Page Again"));
    pick(&mut rt, "iCloud Mail");
    assert_eq!(form(&rt).service(), Some(Service::Google), "the other kinds wait with the sign-in");

    rt.update(|host, _| signed_in(host, Err("You didn’t allow Ore into your mail.".to_owned())));
    settle(&mut rt);
    assert!(shows(&rt, "You didn’t allow Ore into your mail.") && !shown(&rt, "account-sheet-open-page"));
    click(&mut rt, "account-sheet-submit");
    click(&mut rt, "account-sheet-cancel");
    assert_eq!((rt.state.attempts.len(), rt.state.stopped), (2, 1));
}

#[test]
fn a_page_the_browser_didnt_open_is_offered_to_the_person() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-gmail");
    click(&mut rt, "account-sheet-submit");
    let page = "https://accounts.example/sign-in".to_owned();
    rt.update(|host, _| page_opened(host, page, Err("No browser is set up.".to_owned())));
    settle(&mut rt);
    assert!(shown(&rt, "account-sheet-unopened") && shows(&rt, "Your browser didn’t open Google’s page: No browser"));
    assert!(shows(&rt, "Open Google’s Page") && shown(&rt, "account-sheet-open-page"));
}

#[test]
fn outlook_signs_in_on_microsofts_page() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-outlook");
    assert!(shows(&rt, "Sign in on Microsoft’s own page") && shows(&rt, "Sign In with Microsoft…"));
    click(&mut rt, "account-sheet-submit");
    assert_eq!(rt.state.attempts, [Attempt::Web(WebSignIn::Add(Service::Microsoft))]);
}

#[test]
fn gmail_is_added_with_an_app_password_instead_and_back() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-gmail");
    assert!(shows(&rt, "Use an App Password Instead"));
    click(&mut rt, "account-sheet-instead");
    assert_eq!(*form(&rt).purpose(), Purpose::Add(Offer::Password(Kind::Gmail)));
    assert!(shows(&rt, "App Password") && shown(&rt, "account-sheet-app-passwords"));
    assert!(
        shows(&rt, "Sign In with Google Instead") && !shown(&rt, "account-sheet-imap-host"),
        "its servers are known"
    );
    pick(&mut rt, "Gmail");
    assert_eq!(form(&rt).kind(), Some(Kind::Gmail), "its segment keeps the way chosen");

    type_into(&mut rt, Field::Email, "ploy@gmail.com");
    click(&mut rt, "account-sheet-instead");
    assert_eq!(form(&rt).service(), Some(Service::Google));
    click(&mut rt, "account-sheet-instead");
    assert_eq!(form(&rt).field(Field::Email).text, "ploy@gmail.com", "what was typed is kept");
    type_into(&mut rt, Field::Password, "abcd efgh ijkl mnop");
    click(&mut rt, "account-sheet-submit");
    let (trial, password, renewing) = tried(&rt);
    assert_eq!(
        (trial.kind, trial.imap.host(), password.expose(), renewing),
        (Kind::Gmail, "imap.gmail.com", "abcdefghijklmnop", None)
    );
    assert!(!shown(&rt, "account-sheet-instead"), "the other way waits with the sign-in");
}

#[test]
fn a_service_is_offered_only_where_ore_can_sign_in_to_it_and_gmail_otherwise_with_an_app_password() {
    let mut rt = window(MailStore::new());
    rt.update(|host, _| host.on_web.retain(|&service| service == Service::Microsoft));
    settle(&mut rt);
    click(&mut rt, "welcome-add-gmail");
    assert_eq!(form(&rt).kind(), Some(Kind::Gmail));
    assert!(!shown(&rt, "account-sheet-instead"), "no page to sign in on instead");
    click(&mut rt, "account-sheet-cancel");
    assert!(shown(&rt, "welcome-add-outlook"));
    rt.update(|host, _| host.on_web.clear());
    settle(&mut rt);
    assert!(!shown(&rt, "welcome-add-outlook") && !shows(&rt, "Outlook"));
    click(&mut rt, "welcome-add-icloud");
    let segments = rt.elements().into_iter().filter(|e| !e.exiting && e.role == "radio").count();
    assert_eq!(segments, Kind::ALL.len());
}

#[test]
fn sign_in_required_sends_the_person_back_to_their_services_page() {
    let store = fixture::demo();
    let work = store.account(WORK).cloned().unwrap();
    let mut rt = window(store);
    rt.update(|host, _| renew(host, WORK));
    settle(&mut rt);
    assert!(shows(&rt, "Sign In Required") && shows(&rt, &work.email), "names the account");
    assert!(shows(&rt, "Google no longer lets Ore reach it"));
    assert!(!shown(&rt, "account-sheet-kind") && !shown(&rt, "account-sheet-password"));
    click(&mut rt, "account-sheet-submit");
    assert_eq!(rt.state.attempts, [Attempt::Web(WebSignIn::Renew(Renewal::of(&work).unwrap()))]);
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

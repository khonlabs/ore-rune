use ore_core::adding::{Access, Field, Kind, Preset, Remedy, Renewal, Trial, WebSignIn};
use ore_core::fixture::{self, PERSONAL, WORK};
use ore_core::{Protocol, Secret, Security};
use ore_ui::{Contrast, PaneStyle, Theme};
use rune::{Cx, Env, Key, KeyEvent, Mods, Runtime};

use super::*;

struct Host {
    theme: Theme,
    store: MailStore,
    sheet: Sheet,
    /// The clients Ore can sign in through on a service's page.
    on_web: Vec<Via>,
    /// The sign-ins asked for, in turn.
    attempts: Vec<Attempt>,
    /// The accounts whose client before was looked for, in turn.
    sought: Vec<AccountId>,
    /// The files of clients to read, in turn.
    files: Vec<PathBuf>,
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

    fn signs_in_via(&self, via: Via) -> bool {
        self.on_web.contains(&via)
    }

    fn sign_in(&mut self, attempt: Attempt) {
        self.attempts.push(attempt);
    }

    fn find_client(&mut self, account: AccountId) {
        self.sought.push(account);
    }

    fn read_client(&mut self, file: PathBuf) {
        self.files.push(file);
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
    let host = Host {
        theme: Theme::ore(),
        store,
        sheet: Sheet::default(),
        on_web: vec![Via::Microsoft, Via::OwnGoogle, Via::FounderGoogle],
        attempts: Vec::new(),
        sought: Vec::new(),
        files: Vec::new(),
        stopped: 0,
    };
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

/// The ways to add Gmail shown, in turn.
fn ways_shown(rt: &Runtime<Host>) -> Vec<String> {
    rt.elements().into_iter().filter(|e| !e.exiting && e.role == "radio").filter_map(|e| e.label).collect()
}

#[test]
fn the_welcome_goes_on_to_the_form_of_a_kind_or_to_every_provider() {
    let mut rt = window(MailStore::new());
    assert!(shows(&rt, "Welcome to Ore") && shows(&rt, "Add an account to begin."));
    assert!(shows(&rt, "iCloud Mail") && shows(&rt, "Gmail") && shows(&rt, "Another Provider"));
    assert!(shown(&rt, "welcome-mark") && shown(&rt, "welcome-foot"));
    assert!(!shown(&rt, "account-sheet"));

    click(&mut rt, "welcome-add-icloud");
    assert_eq!(*form(&rt).purpose(), Purpose::Add(Offer::Password(Kind::Icloud)));
    assert!(shows(&rt, "Add Account") && shows(&rt, "App-Specific Password"));
    assert!(
        shown(&rt, "account-sheet-password-help") && !shown(&rt, "account-sheet-imap-host"),
        "its servers are known"
    );
    click(&mut rt, "account-sheet-cancel");
    assert!(!rt.state.sheet.is_open() && !shown(&rt, "account-sheet"));

    click(&mut rt, "welcome-add-other");
    assert!(matches!(rt.state.sheet, Sheet::Choosing));
}

#[test]
fn add_account_shows_every_provider_and_back_returns_to_them() {
    let mut rt = window(MailStore::new());
    rt.update(|host, _| choose(host));
    settle(&mut rt);
    assert!(shows(&rt, "Add Account") && !shown(&rt, "account-sheet-submit"), "nothing to sign in to yet");
    for offer in Offer::LEADING.into_iter().chain(Offer::presets()).chain([Offer::OTHER]) {
        assert!(shown(&rt, &picker::key(offer)) && shows(&rt, offer.name()), "{}", offer.name());
    }
    let gmx = Offer::Password(Kind::Preset(Preset::Gmx));
    let described = label(&rt, &picker::key(gmx));
    assert_eq!(described.as_deref(), Some("GMX, Addresses at gmx.com, gmx.net and GMX’s other domains"));

    click(&mut rt, &picker::key(Offer::OTHER));
    assert_eq!(*form(&rt).purpose(), Purpose::Add(Offer::OTHER));
    assert!(shows(&rt, "Incoming Mail (IMAP)") && shows(&rt, "Outgoing Mail (SMTP)"));
    assert!(shown(&rt, "account-sheet-imap-host") && shown(&rt, "account-sheet-smtp-username"));
    assert!(!shown(&rt, "account-sheet-password-help"), "Ore knows nothing of where its password comes from");

    click(&mut rt, "account-sheet-back");
    assert!(shown(&rt, &picker::key(gmx)) && !shown(&rt, "account-sheet-back"));
    press(&mut rt, Key::Escape);
    assert!(!rt.state.sheet.is_open() && !shown(&rt, "account-sheet"));
}

#[test]
fn a_provider_is_chosen_from_the_keyboard() {
    let mut rt = window(MailStore::new());
    rt.update(|host, _| choose(host));
    settle(&mut rt);
    let focused = |rt: &Runtime<Host>| rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    let gmail = picker::key(Offer::default());
    for _ in 0..3 {
        if focused(&rt).as_ref() == Some(&gmail) {
            break;
        }
        press(&mut rt, Key::Tab);
    }
    press(&mut rt, Key::Enter);
    assert_eq!(*form(&rt).purpose(), Purpose::Add(Offer::default()), "Gmail stands first");
}

#[test]
fn a_provider_ore_knows_asks_for_an_address_and_a_password_and_shows_its_servers() {
    let mut rt = window(MailStore::new());
    rt.update(|host, _| choose(host));
    settle(&mut rt);
    click(&mut rt, &picker::key(Offer::Password(Kind::Preset(Preset::Gmx))));
    assert!(shown(&rt, "account-sheet-password") && shown(&rt, "account-sheet-password-help"));
    assert!(shows(&rt, "imap.gmx.com and mail.gmx.com") && !shown(&rt, "account-sheet-imap-host"));
    type_into(&mut rt, Field::Email, "ploy@gmx.de");
    assert!(shows(&rt, "imap.gmx.net and mail.gmx.net"), "where it keeps that address");
    type_into(&mut rt, Field::Password, "correct horse");
    click(&mut rt, "account-sheet-submit");
    let (trial, password, _) = tried(&rt);
    assert_eq!((trial.imap.host(), password.expose()), ("imap.gmx.net", "correct horse"));
    assert!(!shown(&rt, "account-sheet-back"), "it waits with the sign-in");

    rt.update(|host, _| signed_in(host, Err("GMX turned it down.".to_owned().into())));
    settle(&mut rt);
    click(&mut rt, "account-sheet-edit-servers");
    assert_eq!(form(&rt).field(Field::Host(Protocol::Imap)).text, "imap.gmx.net");
    assert!(shown(&rt, "account-sheet-smtp-host") && !shown(&rt, "account-sheet-servers-said"));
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
    assert!(shows(&rt, "Continue with Gmail") && shows(&rt, "With an app password, or on Google’s own page."));
    assert!(!inside(&rt, "welcome-add-gmail", "welcome-others"), "Gmail stands apart, as the one emphasised");
    for row in ["welcome-add-icloud", "welcome-add-outlook", "welcome-add-other"] {
        assert!(inside(&rt, row, "welcome-others"), "{row} is a row in the list");
    }
    assert_eq!(label(&rt, "welcome-add-outlook").as_deref(), Some("Outlook, Outlook.com and Microsoft 365"));

    click(&mut rt, "welcome-add-gmail");
    assert_eq!(*form(&rt).purpose(), Purpose::Add(Offer::Password(Kind::Gmail)));
    assert_eq!(ways_shown(&rt), ["App Password", "Google Sign‑In"]);
}

#[test]
fn what_this_copy_of_ore_cant_sign_in_through_is_never_offered() {
    let mut rt = window(MailStore::new());
    rt.update(|host, _| host.on_web = vec![Via::OwnGoogle]);
    settle(&mut rt);
    assert!(shows(&rt, "Continue with Gmail"));
    assert!(!shown(&rt, "welcome-add-outlook"));
    rt.update(|host, _| add(host, Offer::Web(Via::Microsoft)));
    settle(&mut rt);
    assert!(!rt.state.sheet.is_open(), "never a page Ore can't open");

    click(&mut rt, "welcome-add-other");
    assert!(shown(&rt, &picker::key(Offer::default())) && !shown(&rt, &picker::key(Offer::Web(Via::Microsoft))));

    click(&mut rt, &picker::key(Offer::default()));
    pick(&mut rt, "Google Sign‑In");
    assert!(shown(&rt, "account-sheet-client-file"));
    assert!(!shown(&rt, "account-sheet-invited"), "the founder's client didn't come with this copy");
    rt.update(|host, _| host.on_web.clear());
    settle(&mut rt);
    assert!(!shown(&rt, "account-sheet-way"), "one way is no choice");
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
    assert!(shows(&rt, "Signing In…") && !shown(&rt, "account-sheet-back"));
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
    rt.update(|host, _| add(host, Offer::OTHER));
    settle(&mut rt);
    let drawn = |rt: &Runtime<Host>, key: &str| rt.presented(key).unwrap_or_else(|| panic!("no {key}")).0;
    let buttons = drawn(&rt, "account-sheet-submit");
    let last = sheet::key(Field::Username(Protocol::Smtp));
    assert!(buttons[1] + buttons[3] <= 480.0, "Sign In is in the window");
    assert!(drawn(&rt, &last)[1] > buttons[1], "the form runs on past the buttons");

    let (x, y) = rt.find("account-sheet-heading").expect("the heading is drawn");
    rt.wheel(x, y, -1000.0);
    settle(&mut rt);
    let field = drawn(&rt, &last);
    assert!(field[1] + field[3] <= buttons[1], "scrolled to its end, the last field shows above the buttons");
    assert_eq!(drawn(&rt, "account-sheet-submit"), buttons, "the buttons stay where they were");
}

#[test]
fn what_the_servers_said_shows_and_cancel_stops_waiting() {
    let mut rt = window(MailStore::new());
    rt.update(|host, _| add(host, Offer::OTHER));
    settle(&mut rt);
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
    rt.update(|host, _| signed_in(host, Err(why.to_owned().into())));
    settle(&mut rt);
    assert!(shown(&rt, "account-sheet-servers-said") && shows(&rt, why));

    click(&mut rt, "account-sheet-submit");
    assert_eq!(rt.state.attempts.len(), 2, "tried again as it is");
    click(&mut rt, "account-sheet-cancel");
    assert_eq!(rt.state.stopped, 1);
    assert!(!rt.state.sheet.is_open());
}

#[test]
fn reconnect_asks_for_the_accounts_password_alone() {
    let mut rt = window(fixture::demo());
    rt.update(|host, _| renew(host, PERSONAL));
    settle(&mut rt);
    assert!(shows(&rt, "Reconnect Account") && shows(&rt, "nok@example.com"), "names the account");
    assert!(shows(&rt, "Enter a new app-specific password") && shown(&rt, "account-sheet-password-help"));
    assert!(!shown(&rt, "account-sheet-back") && !shown(&rt, "account-sheet-email"), "only the password");

    rt.key(KeyEvent { key: Key::Text("wxyz-wxyz-wxyz-wxyz".to_owned()), mods: Mods::default() });
    settle(&mut rt);
    assert_eq!(form(&rt).field(Field::Password).text, "wxyz-wxyz-wxyz-wxyz", "the password field has focus");
    click(&mut rt, "account-sheet-submit");
    assert_eq!(tried(&rt).2, Some(PERSONAL));
}

/// The client a file the person chose is of.
fn client() -> GoogleClient {
    let id = "1-a.apps.googleusercontent.com".to_owned();
    GoogleClient { id, secret: Secret::new("shh"), project: Some("my-mail".to_owned()) }
}

/// The person gave the file at `path` in the system's dialog, and Ore read `read` in it.
fn give(rt: &mut Runtime<Host>, path: &str, read: Result<GoogleClient, String>) {
    let file = PathBuf::from(path);
    rt.update(|host, _| act(host, Event::ChoseClient(file.clone())));
    settle(rt);
    assert_eq!(rt.state.files.last(), Some(&file), "the host reads it");
    rt.update(|host, _| client_read(host, file, read));
    settle(rt);
}

#[test]
fn outlook_signs_in_on_microsofts_page_and_the_sheet_waits_for_the_person() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-outlook");
    assert!(shows(&rt, "You sign in on Microsoft’s own page") && shows(&rt, "Continue with Microsoft"));
    assert!(!shown(&rt, "account-sheet-email") && !shown(&rt, "account-sheet-password"), "it asks for nothing");
    assert!(!shown(&rt, "account-sheet-way"), "there is one way");

    click(&mut rt, "account-sheet-submit");
    assert_eq!(rt.state.attempts, [Attempt::Web(WebSignIn::Add(Access::Microsoft))]);
    assert!(shows(&rt, "Opening Microsoft’s page…") && !shown(&rt, "account-sheet-open-page"));

    rt.update(|host, _| page_opened(host, "https://accounts.example/sign-in".to_owned(), Ok(())));
    settle(&mut rt);
    assert!(shows(&rt, "Finish signing in, in your browser.") && shows(&rt, "Open Again"));
    assert!(!shown(&rt, "account-sheet-back"), "the other providers wait with the sign-in");

    rt.update(|host, _| signed_in(host, Err("You didn’t allow Ore into your mail.".to_owned().into())));
    settle(&mut rt);
    assert!(shows(&rt, "You didn’t allow Ore into your mail.") && !shown(&rt, "account-sheet-open-page"));
    click(&mut rt, "account-sheet-submit");
    click(&mut rt, "account-sheet-cancel");
    assert_eq!((rt.state.attempts.len(), rt.state.stopped), (2, 1));
}

#[test]
fn a_page_the_browser_didnt_open_is_offered_to_the_person() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-outlook");
    click(&mut rt, "account-sheet-submit");
    let page = "https://accounts.example/sign-in".to_owned();
    rt.update(|host, _| page_opened(host, page, Err("No browser is set up.".to_owned())));
    settle(&mut rt);
    assert!(shown(&rt, "account-sheet-unopened"));
    assert!(shows(&rt, "Your browser didn’t open Microsoft’s page: No browser"));
    assert!(shows(&rt, "Open the Page") && shown(&rt, "account-sheet-open-page"));
}

#[test]
fn gmail_is_added_with_an_app_password_first_and_what_was_typed_outlasts_a_look_at_the_other_way() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-gmail");
    assert!(shown(&rt, "account-sheet-password") && shown(&rt, "account-sheet-password-help"));
    assert!(!shown(&rt, "account-sheet-imap-host"), "its servers are known");
    type_into(&mut rt, Field::Email, "ploy@gmail.com");
    pick(&mut rt, "Google Sign‑In");
    assert_eq!(*form(&rt).purpose(), Purpose::Add(Offer::Web(Via::OwnGoogle)));
    pick(&mut rt, "App Password");
    assert_eq!(form(&rt).field(Field::Email).text, "ploy@gmail.com", "what was typed is kept");

    type_into(&mut rt, Field::Password, "abcd efgh ijkl mnop");
    click(&mut rt, "account-sheet-submit");
    let (trial, password, renewing) = tried(&rt);
    assert_eq!(
        (trial.kind, trial.imap.host(), password.expose(), renewing),
        (Kind::Gmail, "imap.gmail.com", "abcdefghijklmnop", None)
    );
    pick(&mut rt, "Google Sign‑In");
    assert_eq!(form(&rt).kind(), Some(Kind::Gmail), "the other way waits with the sign-in");
}

#[test]
fn gmail_signs_in_through_a_client_of_the_persons_own_once_its_file_is_read() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-gmail");
    pick(&mut rt, "Google Sign‑In");
    assert!(shown(&rt, "account-sheet-make-client") && shows(&rt, "Choose File…"));
    assert!(!shown(&rt, "account-sheet-email") && !shown(&rt, "account-sheet-password"), "Google says who it is");
    click(&mut rt, "account-sheet-submit");
    assert!(rt.state.attempts.is_empty(), "it waits for the file");

    give(&mut rt, "/home/ploy/notes.json", Err("This isn’t the file of an OAuth client.".to_owned()));
    assert!(shows(&rt, "This isn’t the file of an OAuth client."));
    click(&mut rt, "account-sheet-submit");
    assert!(rt.state.attempts.is_empty());

    give(&mut rt, "/home/ploy/client_secret.json", Ok(client()));
    assert!(shows(&rt, "my-mail") && shows(&rt, "1-a.apps.googleusercontent.com"), "whose it is");
    assert!(!shows(&rt, "shh") && !shows(&rt, "This isn’t the file"));
    click(&mut rt, "account-sheet-submit");
    assert_eq!(rt.state.attempts, [Attempt::Web(WebSignIn::Add(Access::OwnGoogle(client())))]);

    let remedy =
        Remedy { does: "Turn On the Gmail API…".to_owned(), page: "https://console.example/gmail".to_owned() };
    let off = Failure { why: "The Gmail API is off in your project.".to_owned(), remedy: Some(remedy) };
    rt.update(|host, _| signed_in(host, Err(off)));
    settle(&mut rt);
    assert!(shows(&rt, "The Gmail API is off") && shown(&rt, "account-sheet-remedy"), "with where to put it right");
    assert!(shows(&rt, "my-mail"), "the file chosen stays");
}

#[test]
fn a_file_read_late_is_taken_by_the_form_it_was_chosen_on_alone() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-gmail");
    pick(&mut rt, "Google Sign‑In");
    let (first, second) = (PathBuf::from("/first.json"), PathBuf::from("/second.json"));
    rt.update(|host, _| act(host, Event::ChoseClient(first.clone())));
    rt.update(|host, _| act(host, Event::ChoseClient(second.clone())));
    rt.update(|host, _| client_read(host, first.clone(), Ok(client())));
    assert_eq!(*form(&rt).client(), ClientFile::Reading(second.clone()), "another was chosen since");

    // Read while the person went on with the founder's.
    click(&mut rt, "account-sheet-invited");
    type_into(&mut rt, Field::FounderCode, "open sesame");
    click(&mut rt, "account-sheet-submit");
    rt.update(|host, _| client_read(host, second, Ok(client())));
    assert_eq!(*form(&rt).client(), ClientFile::Read(client()));

    click(&mut rt, "account-sheet-cancel");
    click(&mut rt, "welcome-add-gmail");
    rt.update(|host, _| client_read(host, first, Ok(client())));
    assert_eq!(*form(&rt).client(), ClientFile::None, "the sheet it was for has closed");
}

#[test]
fn a_link_under_googles_sign_in_asks_for_an_invite_code_and_signs_in_with_it_alone() {
    let mut rt = window(MailStore::new());
    click(&mut rt, "welcome-add-gmail");
    assert!(!shown(&rt, "account-sheet-invited"), "only where the page is signed in on");
    pick(&mut rt, "Google Sign‑In");
    assert!(
        shows(&rt, "Have an invite code?") && !shown(&rt, "account-sheet-invite-code"),
        "asked for once it is pressed"
    );
    click(&mut rt, "account-sheet-invited");
    assert!(shown(&rt, "account-sheet-invite-code") && !shown(&rt, "account-sheet-email"));
    assert!(!shown(&rt, "account-sheet-client-file") && !shown(&rt, "account-sheet-invited"));
    click(&mut rt, "account-sheet-own-client");
    assert!(shown(&rt, "account-sheet-client-file"), "and back");
    click(&mut rt, "account-sheet-invited");
    click(&mut rt, "account-sheet-submit");
    assert!(rt.state.attempts.is_empty(), "it waits for the code");

    type_into(&mut rt, Field::FounderCode, " open sesame ");
    assert!(secure(&rt, "account-sheet-invite-code") && !shows(&rt, "sesame"), "the code shows as dots");
    press(&mut rt, Key::Enter);
    let access = Access::FounderGoogle(Secret::new("open sesame"));
    assert_eq!(rt.state.attempts, [Attempt::Web(WebSignIn::Add(access))]);
}

#[test]
fn a_google_account_signs_in_again_through_the_client_before_or_another() {
    let store = fixture::demo();
    let work = store.account(WORK).cloned().unwrap();
    let renewal = Renewal::of(&work).unwrap();
    let mut rt = window(store);
    rt.update(|host, _| renew(host, WORK));
    settle(&mut rt);
    assert!(shows(&rt, "Reconnect Account") && shows(&rt, &work.email), "names the account");
    assert!(shows(&rt, "Google no longer lets Ore in"));
    assert_eq!(rt.state.sought, [WORK], "Ore looks for the client before");
    click(&mut rt, "account-sheet-submit");
    assert!(rt.state.attempts.is_empty(), "until it knows");

    rt.update(|host, _| client_kept(host, WORK, true));
    settle(&mut rt);
    assert!(!shown(&rt, "account-sheet-password") && !shown(&rt, "account-sheet-as-before"), "it asks for nothing");
    click(&mut rt, "account-sheet-invited");
    assert!(shown(&rt, "account-sheet-invite-code"));
    click(&mut rt, "account-sheet-as-before");
    assert!(!shown(&rt, "account-sheet-invite-code"));
    click(&mut rt, "account-sheet-submit");
    assert_eq!(rt.state.attempts, [Attempt::Web(WebSignIn::Renew(renewal, None))]);
}

#[test]
fn a_google_account_whose_client_ore_never_kept_signs_in_again_through_one_the_person_gives() {
    let store = fixture::demo();
    let renewal = Renewal::of(store.account(WORK).unwrap()).unwrap();
    let mut rt = window(store);
    rt.update(|host, _| renew(host, WORK));
    rt.update(|host, _| client_kept(host, PERSONAL, true));
    assert!(matches!(form(&rt).purpose(), Purpose::SignInAgain { through: Again::Looking, .. }), "another's");
    rt.update(|host, _| client_kept(host, WORK, false));
    settle(&mut rt);
    assert!(!shown(&rt, "account-sheet-as-before") && shows(&rt, "Ore can’t sign in to Google as it did before"));
    assert!(shown(&rt, "account-sheet-client-file"));
    click(&mut rt, "account-sheet-invited");
    type_into(&mut rt, Field::FounderCode, "open sesame");
    click(&mut rt, "account-sheet-submit");
    let access = Access::FounderGoogle(Secret::new("open sesame"));
    assert_eq!(rt.state.attempts, [Attempt::Web(WebSignIn::Renew(renewal, Some(access)))]);
}

#[test]
fn an_outlook_account_signs_in_again_as_it_did_with_nothing_to_pick() {
    let mut store = fixture::demo();
    let provider = ore_core::Provider::Microsoft(ore_core::Directory::Personal);
    let outlook = ore_core::adding::signed_in(AccountId(90), provider, "nok@outlook.com", None);
    let renewal = Renewal::of(&outlook).unwrap();
    store.add_account(outlook, Vec::new()).unwrap();
    let mut rt = window(store);
    rt.update(|host, _| renew(host, AccountId(90)));
    settle(&mut rt);
    assert!(rt.state.sought.is_empty() && !shown(&rt, "account-sheet-way"));
    click(&mut rt, "account-sheet-submit");
    assert_eq!(rt.state.attempts, [Attempt::Web(WebSignIn::Renew(renewal, None))]);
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

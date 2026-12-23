use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ore_core::adding::{Kind, Offer, Renewal};
use ore_core::{AccountId, Directory, MailStore, Organization, Provider, Secret, fixture};
use ore_feature_accounts::Purpose;
use ore_keychain::Keychain;
use ore_net::{FetchError, Request, Response};
use ore_oauth::SignedIn;
use rune::Runtime;

use super::super::tests::{Watched, click, said, shown};
use super::*;
use crate::app::fake_web::FakeWeb;
use crate::app::{App, Mail, Outside, Source};
use crate::testing::{settle, window};

/// The page Google's sign-in waits on, as the test plays it.
const PAGE: &str = "https://accounts.example/sign-in";

/// How the person comes back from the page; none once the sign-in was stopped.
type Back = Option<Result<SignedIn, String>>;

/// Google's page as the test has the person use it: ready at once, and the person comes back
/// from it once the test says how, unless the sign-in is stopped first.
struct Google {
    back: Mutex<Receiver<Back>>,
    /// What a stop says: that the person won't come back.
    stopped: Sender<Back>,
    /// What each sign-in was for.
    asked: Mutex<Vec<WebSignIn>>,
}

impl Google {
    /// Google's page, and how the test has the person come back from it.
    fn new() -> (Arc<Self>, Sender<Back>) {
        let (back, wait) = mpsc::channel();
        let google = Self { back: Mutex::new(wait), stopped: back.clone(), asked: Mutex::default() };
        (Arc::new(google), back)
    }

    fn asked(&self) -> Vec<WebSignIn> {
        self.asked.lock().expect("never poisoned").clone()
    }
}

impl OnWeb for Google {
    fn offers(&self, _: Service) -> bool {
        true
    }

    fn sign_in(&self, web: &WebSignIn, ready: &mut dyn FnMut(Page)) -> Result<SignedIn, String> {
        self.asked.lock().expect("never poisoned").push(web.clone());
        let stopped = self.stopped.clone();
        ready(Page {
            address: PAGE.to_owned(),
            stop: Arc::new(move || {
                stopped.send(None).ok();
            }),
        });
        match self.back.lock().expect("one sign-in at a time").recv() {
            Ok(Some(came)) => came,
            Ok(None) | Err(_) => Err("Stopped.".to_owned()),
        }
    }
}

/// No web API at all: a test reaches none.
struct Offline;

impl Http for Offline {
    fn send(&self, _: &Request) -> Result<Response, FetchError> {
        Err(FetchError::Unreachable("a test reaches no web API".to_owned()))
    }
}

/// Signed in on a service's page as `email`, named `name` there.
fn as_person(email: &str, name: Option<&str>) -> Back {
    let refresh = Secret::new(format!("refresh-for-{email}"));
    Some(Ok(SignedIn { email: email.to_owned(), name: name.map(str::to_owned), tenant: None, refresh }))
}

/// Ore on `store` in a window, signing in on pages through `on_web` and keeping what signs its
/// accounts in in `keychain`.
fn ore(store: MailStore, on_web: Arc<dyn OnWeb>, keychain: Arc<Watched>) -> (Runtime<App>, Receiver<()>) {
    let outside = Outside { on_web, keychain, ..Outside::memory(Arc::new(FakeWeb::default()), None) };
    let (mut rt, woken) = window(App::start(Source::Memory, store, Mail::Open, outside));
    settle(&mut rt, &woken);
    (rt, woken)
}

/// Draws the window until the sheet points to the page its sign-in waits on, the browser asked
/// to open it.
fn until_page(rt: &mut Runtime<App>, woken: &Receiver<()>) {
    for _ in 0..200 {
        rt.frame(1.0 / 60.0);
        if rt.state.account_sheet.form().and_then(|form| form.page()).is_some() {
            return;
        }
        woken.recv_timeout(Duration::from_millis(50)).ok();
    }
    panic!("the sheet never pointed to the page");
}

/// From the welcome, signs in to Gmail, until the browser opened Google's page.
fn sign_in_to_gmail(rt: &mut Runtime<App>, woken: &Receiver<()>) {
    click(rt, "welcome-add-gmail");
    click(rt, "account-sheet-submit");
    until_page(rt, woken);
}

#[test]
fn a_gmail_account_signed_in_on_googles_page_is_added_with_what_signs_it_in_kept() {
    let keychain = Arc::new(Watched::default());
    let (google, back) = Google::new();
    let (mut rt, woken) = ore(MailStore::new(), google.clone(), keychain.clone());
    sign_in_to_gmail(&mut rt, &woken);
    assert_eq!(rt.take_url_requests(), [PAGE], "the person's browser opens the page");
    assert!(shown(&rt, "account-sheet-open-page"), "and the sheet opens it again");
    assert_eq!(google.asked(), [WebSignIn::Add(Service::Google)]);

    back.send(as_person("ploy@gmail.com", Some("Ploy Siri"))).unwrap();
    settle(&mut rt, &woken);
    let [account] = rt.state.store.accounts() else { panic!("one account: {:?}", rt.state.store.accounts()) };
    assert_eq!((account.email.as_str(), account.display_name.as_str()), ("ploy@gmail.com", "Ploy Siri"));
    assert_eq!((&account.provider, account.organization), (&Provider::Gmail, Organization::Labels));
    assert_eq!(keychain.read(account.id).unwrap(), Some(Secret::new("refresh-for-ploy@gmail.com")));
    assert!(!rt.state.account_sheet.is_open() && !shown(&rt, "welcome"));
}

#[test]
fn an_outlook_account_is_kept_in_the_directory_its_sign_in_named() {
    for (tenant, directory) in [
        (Some("9188040d-6c67-4c5b-b112-36a304b66dad"), Directory::Personal),
        (Some("72f988bf-86f1-41af-91ab-2d7cd011db47"), Directory::Organization),
    ] {
        let (microsoft, back) = Google::new();
        let (mut rt, woken) = ore(MailStore::new(), microsoft, Arc::new(Watched::default()));
        click(&mut rt, "welcome-add-outlook");
        click(&mut rt, "account-sheet-submit");
        until_page(&mut rt, &woken);
        let signed = SignedIn {
            email: "nok@chaiyo.example".to_owned(),
            name: None,
            tenant: tenant.map(str::to_owned),
            refresh: Secret::new("refresh"),
        };
        back.send(Some(Ok(signed))).unwrap();
        settle(&mut rt, &woken);
        let [account] = rt.state.store.accounts() else { panic!("one account: {:?}", rt.state.store.accounts()) };
        assert_eq!((&account.provider, account.organization), (&Provider::Microsoft(directory), Organization::Folders));
    }
}

#[test]
fn an_account_ore_has_already_isnt_added_again_and_what_was_kept_for_it_is_forgotten() {
    let keychain = Arc::new(Watched::default());
    let (google, back) = Google::new();
    let (mut rt, woken) = ore(fixture::demo(), google, keychain.clone());
    rt.update(|app, _| ore_feature_accounts::add(app, ore_core::adding::Offer::Web(Service::Google)));
    rt.frame(1.0 / 60.0);
    click(&mut rt, "account-sheet-submit");
    until_page(&mut rt, &woken);

    back.send(as_person("Nok@ore.example", None)).unwrap();
    settle(&mut rt, &woken);
    assert_eq!(said(&rt).as_deref(), Some("Nok@ore.example is in Ore already."));
    assert_eq!(rt.state.store.accounts().len(), fixture::demo().accounts().len());
    rt.state.keys.close();
    let [kept] = keychain.written()[..] else { panic!("kept once: {:?}", keychain.written()) };
    assert_ne!(kept, fixture::WORK, "the account Ore has keeps its own");
    assert_eq!(keychain.read(kept).unwrap(), None);
}

#[test]
fn a_sign_in_google_turned_down_is_said_on_the_sheet_and_nothing_is_kept() {
    let keychain = Arc::new(Watched::default());
    let (google, back) = Google::new();
    let (mut rt, woken) = ore(MailStore::new(), google, keychain.clone());
    sign_in_to_gmail(&mut rt, &woken);
    back.send(Some(Err("You didn’t let Ore into your mail.".to_owned()))).unwrap();
    settle(&mut rt, &woken);
    assert_eq!(said(&rt).as_deref(), Some("You didn’t let Ore into your mail."));
    assert!(rt.state.store.accounts().is_empty() && keychain.written().is_empty());
    assert!(!shown(&rt, "account-sheet-open-page"), "the page is done with");
}

#[test]
fn cancel_stops_waiting_for_the_person_on_googles_page() {
    let keychain = Arc::new(Watched::default());
    let (google, _back) = Google::new();
    let (mut rt, woken) = ore(MailStore::new(), google, keychain.clone());
    sign_in_to_gmail(&mut rt, &woken);
    click(&mut rt, "account-sheet-cancel");
    assert!(!rt.state.account_sheet.is_open(), "the sheet closes at once");

    // Settles only once the sign-in stopped waiting, and ended.
    settle(&mut rt, &woken);
    assert!(rt.state.store.accounts().is_empty() && keychain.written().is_empty());
    assert!(shown(&rt, "welcome"));
}

#[test]
fn sign_in_required_signs_the_account_in_again_with_its_own_sign_in_only() {
    let keychain = Arc::new(Watched::default());
    let (google, back) = Google::new();
    let (mut rt, woken) = ore(fixture::demo(), google.clone(), keychain.clone());
    let again = |rt: &mut Runtime<App>| {
        rt.update(|app, _| ore_feature_accounts::renew(app, fixture::WORK));
        rt.frame(1.0 / 60.0);
        click(rt, "account-sheet-submit");
        until_page(rt, &woken);
    };

    again(&mut rt);
    let work = Renewal::of(fixture::demo().account(fixture::WORK).unwrap()).unwrap();
    assert_eq!(google.asked(), [WebSignIn::Renew(work)], "for the account's own");
    back.send(as_person("ploy@gmail.com", None)).unwrap();
    settle(&mut rt, &woken);
    let why = "You signed in to Google as ploy@gmail.com. Sign in as nok@ore.example to keep its mail in step.";
    assert_eq!(said(&rt).as_deref(), Some(why));
    assert!(keychain.written().is_empty(), "another account's sign-in isn't this one's");

    click(&mut rt, "account-sheet-cancel");
    again(&mut rt);
    back.send(as_person("nok@ore.example", None)).unwrap();
    settle(&mut rt, &woken);
    assert_eq!(keychain.read(fixture::WORK).unwrap(), Some(Secret::new("refresh-for-nok@ore.example")));
    assert!(!rt.state.account_sheet.is_open());
}

#[test]
fn a_run_that_reaches_no_service_offers_gmail_and_says_so_on_signing_in() {
    let (mut rt, woken) = ore(MailStore::new(), Arc::new(Nowhere), Arc::new(Watched::default()));
    click(&mut rt, "welcome-add-gmail");
    click(&mut rt, "account-sheet-submit");
    settle(&mut rt, &woken);
    let why = "This run of Ore doesn’t reach Google: its accounts last as long as it does.";
    assert_eq!(said(&rt).as_deref(), Some(why));
    assert!(rt.take_url_requests().is_empty(), "no page to open");
}

#[test]
fn a_copy_given_no_client_at_a_service_doesnt_offer_its_page_and_offers_gmail_with_an_app_password() {
    let browser = Browser::new(Clients::default(), Arc::new(Offline), Arc::new(Waits::default()));
    assert!(!browser.offers(Service::Google) && !browser.offers(Service::Microsoft));
    let refused = browser.sign_in(&WebSignIn::Add(Service::Microsoft), &mut |_| panic!("no page"));
    assert_eq!(refused, Err("This copy of Ore wasn’t given a way to sign in to Microsoft.".to_owned()));

    let (mut rt, _) = ore(MailStore::new(), Arc::new(browser), Arc::new(Watched::default()));
    rt.frame(1.0 / 60.0);
    assert!(!shown(&rt, "welcome-add-outlook"));
    assert!(shown(&rt, "welcome-add-icloud") && shown(&rt, "welcome-add-gmail"));
    click(&mut rt, "welcome-add-gmail");
    let adding = rt.state.account_sheet.form().map(|form| form.purpose().clone());
    assert_eq!(adding, Some(Purpose::Add(Offer::Password(Kind::Gmail))), "Gmail, with an app password");
}

#[test]
fn an_account_added_is_chosen_on_its_services_page_and_one_renewed_is_offered_there() {
    let clients = Clients {
        google: Some(ore_sync::google::client("ore".to_owned(), None)),
        microsoft: Some(ore_sync::graph::client("ore".to_owned())),
    };
    let browser = Browser::new(clients, Arc::new(Offline), Arc::new(Waits::default()));
    let page = |web: &WebSignIn| {
        let mut address = String::new();
        let stopped = browser.sign_in(web, &mut |page| {
            address = page.address;
            (page.stop)();
        });
        assert_eq!(stopped, Err("The sign-in was cancelled.".to_owned()));
        address
    };
    for service in [Service::Google, Service::Microsoft] {
        let added = page(&WebSignIn::Add(service));
        assert!(added.contains("&prompt=select_account") && !added.contains("login_hint"), "{added}");
        let renewal = Renewal { service, account: AccountId(9), email: "nok@ore.example".to_owned() };
        let renewed = page(&WebSignIn::Renew(renewal));
        assert!(renewed.contains("&login_hint=nok%40ore.example") && !renewed.contains("prompt"), "{renewed}");
    }
}

/// Microsoft as a sign-in meets it: a token server that trades any code, and Graph answering who
/// signed in with the next of its answers.
struct Microsoft {
    /// What `/me` answers, in order: its status and what it says.
    me: Mutex<Vec<(u16, &'static str)>>,
    /// How many codes were traded.
    traded: AtomicUsize,
}

/// Who signed in, as `/me` says it.
const NOK: (u16, &str) =
    (200, r#"{"displayName":"Nok","mail":"nok@chaiyo.example","userPrincipalName":"nok@chaiyo.onmicrosoft.com"}"#);
/// Graph out of service for now.
const BUSY: (u16, &str) = (503, r#"{"error":{"code":"ServiceUnavailable","message":"UnknownError"}}"#);

impl Microsoft {
    fn answering(me: impl IntoIterator<Item = (u16, &'static str)>) -> Arc<Self> {
        Arc::new(Self { me: Mutex::new(me.into_iter().collect()), traded: AtomicUsize::new(0) })
    }

    /// How many answers `/me` has left to give.
    fn left(&self) -> usize {
        self.me.lock().unwrap().len()
    }
}

impl Http for Microsoft {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        let (status, said) = if request.url == ore_sync::graph::client(String::new()).token {
            self.traded.fetch_add(1, Ordering::SeqCst);
            (200, r#"{"access_token":"access","refresh_token":"refresh"}"#)
        } else {
            assert!(request.url.starts_with("https://graph.microsoft.com/v1.0/me?"), "{}", request.url);
            self.me.lock().unwrap().remove(0)
        };
        Ok(Response { status, content_type: Some("application/json".to_owned()), retry_after: None, body: said.into() })
    }
}

/// A timer that waits for nothing, and says how long each wait was.
#[derive(Default)]
struct Waits(Mutex<Vec<Duration>>);

impl Timer for Waits {
    fn elapsed(&self) -> Duration {
        self.0.lock().unwrap().iter().sum()
    }

    fn wait(&self, how_long: Duration) {
        self.0.lock().unwrap().push(how_long);
    }
}

/// What a sign-in to `service` with `/me` answering from `microsoft` came to, asking who let Ore in,
/// and how long it waited.
fn told(service: Service, microsoft: &Microsoft) -> (Result<SignedIn, String>, Vec<Duration>) {
    let waits = Waits::default();
    let named = |email: &str| Identity { email: Some(email.to_owned()), name: None };
    let granted = Granted {
        refresh: Secret::new("refresh"),
        access: Secret::new("access"),
        identity: named("nok@chaiyo.onmicrosoft.com"),
        tenant: Some("72f988bf-86f1-41af-91ab-2d7cd011db47".to_owned()),
    };
    (signed_in(service, microsoft, &waits, granted), waits.0.into_inner().unwrap())
}

#[test]
fn who_signed_in_is_googles_id_token_or_graphs_word_on_a_microsoft_account() {
    let google = told(Service::Google, &Microsoft::answering([])).0.unwrap();
    assert_eq!(google.email, "nok@chaiyo.onmicrosoft.com", "Google isn't asked again");
    let microsoft = told(Service::Microsoft, &Microsoft::answering([NOK])).0.unwrap();
    assert_eq!((microsoft.email.as_str(), microsoft.name.as_deref()), ("nok@chaiyo.example", Some("Nok")));
    assert_eq!(microsoft.refresh, Secret::new("refresh"));
    assert_eq!(microsoft.tenant.as_deref(), Some("72f988bf-86f1-41af-91ab-2d7cd011db47"), "Graph doesn't say it");
}

/// The person's browser, sent back to Ore from `page` with a code.
fn come_back(page: &str) {
    let given = |name: &str| page.split(['?', '&']).find_map(|pair| pair.strip_prefix(name)).unwrap();
    let ore = given("redirect_uri=http%3A%2F%2F").replace("%3A", ":");
    let mut stream = TcpStream::connect(ore).unwrap();
    write!(stream, "GET /?code=0.Ab&state={} HTTP/1.1\r\n\r\n", given("state=")).unwrap();
    stream.read_to_end(&mut Vec::new()).unwrap();
}

#[test]
fn a_sign_in_done_on_the_page_outlives_a_moment_without_the_service() {
    let microsoft = Microsoft::answering([BUSY, (429, ""), NOK]);
    let waits = Arc::new(Waits::default());
    let clients = Clients { google: None, microsoft: Some(ore_sync::graph::client("ore".to_owned())) };
    let browser = Browser::new(clients, microsoft.clone(), waits.clone());
    let mut person = None;
    let signed = browser.sign_in(&WebSignIn::Add(Service::Microsoft), &mut |page| {
        person = Some(thread::spawn(move || come_back(&page.address)));
    });
    person.expect("the page was ready").join().unwrap();
    assert_eq!(signed.unwrap().email, "nok@chaiyo.example");
    assert_eq!(microsoft.traded.load(Ordering::SeqCst), 1, "the person signed in once");
    assert_eq!(waits.0.lock().unwrap()[..], ASKED_AGAIN_AFTER[..2]);
}

#[test]
fn who_signed_in_is_asked_again_a_few_times_and_only_while_that_may_help() {
    let microsoft = Microsoft::answering([BUSY; 6]);
    let (signed, waits) = told(Service::Microsoft, &microsoft);
    assert_eq!(signed, Err("Outlook isn’t answering right now (503).".to_owned()));
    assert_eq!((waits, microsoft.left()), (ASKED_AGAIN_AFTER.to_vec(), 1));

    let denied = (403, r#"{"error":{"code":"ErrorAccessDenied","message":"Access is denied."}}"#);
    let microsoft = Microsoft::answering([denied, NOK]);
    let (signed, waits) = told(Service::Microsoft, &microsoft);
    assert!(signed.is_err() && waits.is_empty(), "{signed:?}");
    assert_eq!(microsoft.left(), 1, "asked once");
}

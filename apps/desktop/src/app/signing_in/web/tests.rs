use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use ore_core::adding::{Offer, Renewal};
use ore_core::{AccountId, MailStore, Organization, fixture};
use ore_feature_accounts::{self as accounts, ClientFile};
use ore_keychain::MemoryKeychain;
use ore_net::{FetchError, Request, Response};
use ore_seal::Sealed;
use rune::Runtime;

use super::super::tests::{Watched, click, said, shown, type_into};
use super::*;
use crate::app::fake_web::FakeWeb;
use crate::app::{App, Mail, Outside, Source};
use crate::testing::{settle, shows, tap_choice, window};

/// The page Google's sign-in waits on, as the test plays it.
const PAGE: &str = "https://accounts.example/sign-in";

/// How the person comes back from the page; none once the sign-in was stopped.
type Back = Option<Result<Entered, Failure>>;

/// The code to the founder's client.
const CODE: &str = "open sesame";

/// The file Google gives for the client `id`.
fn file(id: &str) -> String {
    format!(r#"{{"installed":{{"client_id":"{id}","client_secret":"shh","project_id":"mail"}}}}"#)
}

/// The client `id`, as its file says it.
fn registered(id: &str) -> GoogleClient {
    google::read_client(file(id).as_bytes()).unwrap()
}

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
    fn offers(&self, _: Via) -> bool {
        true
    }

    fn sign_in(&self, web: &WebSignIn, ready: &mut dyn FnMut(Page)) -> Result<Entered, Failure> {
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
            Ok(None) | Err(_) => Err("Stopped.".to_owned().into()),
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

/// Signed in on Google's page as `email`, named `name` there.
fn as_person(email: &str, name: Option<&str>) -> Back {
    let keep = Secret::new(format!("kept-for-{email}"));
    Some(Ok(Entered { provider: Provider::Gmail, email: email.to_owned(), name: name.map(str::to_owned), keep }))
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

/// Adds a Gmail account on Google's page, through the founder's client, until the browser opened it.
fn sign_in_to_gmail(rt: &mut Runtime<App>, woken: &Receiver<()>) {
    rt.update(|app, _| accounts::add(app, Offer::Web(Via::FounderGoogle)));
    rt.frame(1.0 / 60.0);
    type_into(rt, "account-sheet-invite-code", CODE);
    click(rt, "account-sheet-submit");
    until_page(rt, woken);
}

#[test]
fn the_persons_own_client_is_read_from_the_file_they_choose_and_signs_in() {
    let folder = tempfile::tempdir().unwrap();
    let (notes, chosen) = (folder.path().join("notes.json"), folder.path().join("client_secret.json"));
    std::fs::write(&notes, "[]").unwrap();
    std::fs::write(&chosen, file("1-own")).unwrap();
    let (google, _back) = Google::new();
    let (mut rt, woken) = ore(MailStore::new(), google.clone(), Arc::new(Watched::default()));
    click(&mut rt, "welcome-add-gmail");
    tap_choice(&mut rt, "Google Sign‑In");
    for (file, says) in [
        (folder.path().join("gone.json"), "Ore couldn’t read the file: "),
        (notes, "This isn’t an OAuth client’s JSON file"),
        (chosen, "1-own"),
    ] {
        click(&mut rt, "account-sheet-client-file");
        rt.resolve_file_dialog(Some(file)).unwrap();
        settle(&mut rt, &woken);
        assert!(shows(&rt, says), "{says}");
    }

    click(&mut rt, "account-sheet-submit");
    until_page(&mut rt, &woken);
    assert_eq!(google.asked(), [WebSignIn::Add(Access::OwnGoogle(registered("1-own")))]);
}

#[test]
fn a_gmail_account_signed_in_on_googles_page_is_added_with_what_signs_it_in_kept() {
    let keychain = Arc::new(Watched::default());
    let (google, back) = Google::new();
    let (mut rt, woken) = ore(MailStore::new(), google.clone(), keychain.clone());
    sign_in_to_gmail(&mut rt, &woken);
    assert_eq!(rt.take_url_requests(), [PAGE], "the person's browser opens the page");
    assert!(shown(&rt, "account-sheet-open-page"), "and the sheet opens it again");
    assert_eq!(google.asked(), [WebSignIn::Add(Access::FounderGoogle(Secret::new(CODE)))]);

    back.send(as_person("ploy@gmail.com", Some("Ploy Siri"))).unwrap();
    settle(&mut rt, &woken);
    let [account] = rt.state.store.accounts() else { panic!("one account: {:?}", rt.state.store.accounts()) };
    assert_eq!((account.email.as_str(), account.display_name.as_str()), ("ploy@gmail.com", "Ploy Siri"));
    assert_eq!((&account.provider, account.organization), (&Provider::Gmail, Organization::Labels));
    assert_eq!(keychain.read(account.id).unwrap(), Some(Secret::new("kept-for-ploy@gmail.com")));
    assert!(!rt.state.account_sheet.is_open() && !shown(&rt, "welcome"));
}

#[test]
fn an_account_ore_has_already_isnt_added_again_and_what_was_kept_for_it_is_forgotten() {
    let keychain = Arc::new(Watched::default());
    let (google, back) = Google::new();
    let (mut rt, woken) = ore(fixture::demo(), google, keychain.clone());
    sign_in_to_gmail(&mut rt, &woken);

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
    back.send(Some(Err("You didn’t let Ore into your mail.".to_owned().into()))).unwrap();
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
fn reconnect_signs_the_account_in_again_with_its_own_sign_in_only() {
    let keychain = Arc::new(Watched::default());
    keychain.write(fixture::WORK, &google::keep(&registered("1-own"), &Secret::new("ended"))).unwrap();
    let (google, back) = Google::new();
    let (mut rt, woken) = ore(fixture::demo(), google.clone(), keychain.clone());
    let again = |rt: &mut Runtime<App>| {
        rt.update(|app, _| accounts::renew(app, fixture::WORK));
        settle(rt, &woken);
        click(rt, "account-sheet-submit");
        until_page(rt, &woken);
    };

    again(&mut rt);
    let work = Renewal::of(fixture::demo().account(fixture::WORK).unwrap()).unwrap();
    assert_eq!(google.asked(), [WebSignIn::Renew(work, None)], "through the client kept with it");
    back.send(as_person("ploy@gmail.com", None)).unwrap();
    settle(&mut rt, &woken);
    let why = "You signed in to Google as ploy@gmail.com. Sign in as nok@ore.example to keep its mail in step.";
    assert_eq!(said(&rt).as_deref(), Some(why));
    assert_eq!(keychain.written(), [fixture::WORK], "another account's sign-in isn't this one's");

    click(&mut rt, "account-sheet-cancel");
    again(&mut rt);
    back.send(as_person("nok@ore.example", None)).unwrap();
    settle(&mut rt, &woken);
    assert_eq!(keychain.read(fixture::WORK).unwrap(), Some(Secret::new("kept-for-nok@ore.example")));
    assert!(!rt.state.account_sheet.is_open());
}

#[test]
fn an_account_whose_client_ore_doesnt_keep_signs_in_again_through_one_the_person_gives() {
    // What a sign-in kept before each account had a client of its own.
    let keychain = Arc::new(Watched::default());
    keychain.write(fixture::WORK, &Secret::new("1//refresh")).unwrap();
    let (google, _back) = Google::new();
    let (mut rt, woken) = ore(fixture::demo(), google.clone(), keychain);
    rt.update(|app, _| accounts::renew(app, fixture::WORK));
    settle(&mut rt, &woken);
    click(&mut rt, "account-sheet-invited");
    type_into(&mut rt, "account-sheet-invite-code", CODE);
    click(&mut rt, "account-sheet-submit");
    until_page(&mut rt, &woken);
    let work = Renewal::of(fixture::demo().account(fixture::WORK).unwrap()).unwrap();
    assert_eq!(google.asked(), [WebSignIn::Renew(work, Some(Access::FounderGoogle(Secret::new(CODE))))]);
}

#[test]
fn a_file_read_for_a_sheet_closed_meanwhile_is_let_go() {
    let (google, _back) = Google::new();
    let (mut rt, woken) = ore(MailStore::new(), google, Arc::new(Watched::default()));
    click(&mut rt, "welcome-add-gmail");
    tap_choice(&mut rt, "Google Sign‑In");
    click(&mut rt, "account-sheet-client-file");
    rt.resolve_file_dialog(Some("/gone.json".into())).unwrap();
    click(&mut rt, "account-sheet-cancel");
    click(&mut rt, "welcome-add-gmail");
    settle(&mut rt, &woken);
    let client = rt.state.account_sheet.form().map(|form| form.client().clone());
    assert_eq!(client, Some(ClientFile::None));
}

#[test]
fn a_run_that_reaches_no_service_offers_gmail_and_says_so_on_signing_in() {
    let (mut rt, woken) = ore(MailStore::new(), Arc::new(Nowhere), Arc::new(Watched::default()));
    rt.update(|app, _| accounts::add(app, Offer::Web(Via::FounderGoogle)));
    rt.frame(1.0 / 60.0);
    type_into(&mut rt, "account-sheet-invite-code", CODE);
    click(&mut rt, "account-sheet-submit");
    settle(&mut rt, &woken);
    let why = "This run of Ore doesn’t reach Google: its accounts last as long as it does.";
    assert_eq!(said(&rt).as_deref(), Some(why));
    assert!(rt.take_url_requests().is_empty(), "no page to open");
}

/// The services' pages as a copy that came with `clients` opens them, accounts kept in `keychain`.
fn browser(clients: Clients, keychain: Arc<dyn Keychain>) -> Browser {
    Browser::new(clients, keychain, Arc::new(Offline), Arc::new(Waits::default()))
}

/// The page `browser` opens for `web`, its sign-in stopped there; or why it opens none.
fn page(browser: &Browser, web: &WebSignIn) -> Result<String, String> {
    let mut address = None;
    let ended = browser.sign_in(web, &mut |page| {
        address = Some(page.address);
        (page.stop)();
    });
    let why = ended.unwrap_err().why;
    address.inspect(|_| assert_eq!(why, "The sign-in was cancelled.")).ok_or(why)
}

#[test]
fn a_copy_that_came_with_no_client_offers_gmail_through_the_persons_own_alone() {
    let browser = browser(Clients::default(), Arc::new(MemoryKeychain::new()));
    let offered = [Via::Microsoft, Via::OwnGoogle, Via::FounderGoogle].map(|via| browser.offers(via));
    assert_eq!(offered, [false, true, false]);
    let refused = page(&browser, &WebSignIn::Add(Access::Microsoft));
    assert_eq!(refused, Err("This copy of Ore wasn’t given a way to sign in to Microsoft.".to_owned()));
    let refused = page(&browser, &WebSignIn::Add(Access::FounderGoogle(Secret::new(CODE))));
    assert_eq!(refused, Err("This copy of Ore came without its founder’s Google client.".to_owned()));

    let (mut rt, _) = ore(MailStore::new(), Arc::new(browser), Arc::new(Watched::default()));
    assert!(!shown(&rt, "welcome-add-outlook"));
    click(&mut rt, "welcome-add-gmail");
    tap_choice(&mut rt, "Google Sign‑In");
    assert!(shown(&rt, "account-sheet-client-file") && !shown(&rt, "account-sheet-invited"));
}

#[test]
fn an_account_added_is_chosen_on_its_services_page_and_one_renewed_is_offered_there() {
    let keychain = Arc::new(MemoryKeychain::new());
    keychain.write(AccountId(9), &google::keep(&registered("1-kept"), &Secret::new("refresh"))).unwrap();
    let microsoft = Some(ore_sync::graph::client("ore".to_owned()));
    let browser = browser(Clients { microsoft, founder: None }, keychain);
    for (access, id) in [(Access::Microsoft, "ore"), (Access::OwnGoogle(registered("1-own")), "1-own")] {
        let service = access.via().service();
        let added = page(&browser, &WebSignIn::Add(access)).unwrap();
        assert!(added.contains("&prompt=select_account") && !added.contains("login_hint"), "{added}");
        assert!(added.contains(&format!("client_id={id}&")), "{added}");
        let renewal = Renewal { service, account: AccountId(9), email: "nok@ore.example".to_owned() };
        let renewed = page(&browser, &WebSignIn::Renew(renewal, None)).unwrap();
        assert!(renewed.contains("&login_hint=nok%40ore.example") && !renewed.contains("prompt"), "{renewed}");
        let before = if service == Service::Google { "1-kept" } else { "ore" };
        assert!(renewed.contains(&format!("client_id={before}&")), "{renewed}");
    }
}

#[test]
fn an_account_signs_in_again_through_the_client_given_or_says_it_has_none() {
    let browser = browser(Clients::default(), Arc::new(MemoryKeychain::new()));
    let renewal = Renewal { service: Service::Google, account: AccountId(9), email: "nok@ore.example".to_owned() };
    let why = "Ore no longer has the client this account signed in through. Choose another.";
    assert_eq!(page(&browser, &WebSignIn::Renew(renewal.clone(), None)), Err(why.to_owned()));
    let given = page(&browser, &WebSignIn::Renew(renewal, Some(Access::OwnGoogle(registered("1-own")))));
    assert!(given.unwrap().contains("client_id=1-own&"));
}

#[test]
fn only_the_founders_code_opens_their_client() {
    let founder = Some(Sealed::new(&file("1-founder"), &Secret::new(CODE)));
    let browser = browser(Clients { microsoft: None, founder }, Arc::new(MemoryKeychain::new()));
    assert!(browser.offers(Via::FounderGoogle));
    let opened = |code: &str| page(&browser, &WebSignIn::Add(Access::FounderGoogle(Secret::new(code))));
    assert!(opened(CODE).unwrap().contains("client_id=1-founder&"));
    let refused = opened("open sesam");
    assert_eq!(refused, Err("That isn’t a code Ore knows. Check it with whoever gave it to you.".to_owned()));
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

/// Ore's client at Microsoft.
fn microsoft() -> Through {
    Through::Microsoft(ore_sync::graph::client("ore".to_owned()))
}

/// What a sign-in `through` a client comes to, asking who let Ore in, and whether into their mail, of
/// `http`; and how long it waited.
fn told(through: &Through, http: &dyn Http) -> (Result<Entered, Failure>, Vec<Duration>) {
    let waits = Waits::default();
    let granted = Granted {
        refresh: Secret::new("refresh"),
        access: Secret::new("access"),
        identity: Identity { email: Some("nok@chaiyo.onmicrosoft.com".to_owned()), name: None },
        tenant: Some("72f988bf-86f1-41af-91ab-2d7cd011db47".to_owned()),
    };
    (entered(through, http, &waits, granted), waits.0.into_inner().unwrap())
}

/// Gmail, which answers whatever it is asked with a status and what it says.
struct Gmail(u16, &'static str);

impl Http for Gmail {
    fn send(&self, request: &Request) -> Result<Response, FetchError> {
        assert!(request.url.starts_with("https://gmail.googleapis.com/gmail/v1/users/me/profile"), "{}", request.url);
        let body = self.1.into();
        Ok(Response { status: self.0, content_type: Some("application/json".to_owned()), retry_after: None, body })
    }
}

#[test]
fn who_signed_in_is_googles_id_token_or_graphs_word_on_a_microsoft_account() {
    let through = Through::Google(registered("1-own"));
    let google = told(&through, &Gmail(200, r#"{"historyId":"7"}"#)).0.unwrap();
    let keep = google::keep(&registered("1-own"), &Secret::new("refresh"));
    let email = "nok@chaiyo.onmicrosoft.com".to_owned();
    assert_eq!(google, Entered { provider: Provider::Gmail, email, name: None, keep }, "kept with its client");

    let graph = Microsoft::answering([NOK]);
    let entered = told(&microsoft(), &*graph).0.unwrap();
    assert_eq!((entered.email.as_str(), entered.name.as_deref()), ("nok@chaiyo.example", Some("Nok")));
    assert_eq!(entered.keep, Secret::new("refresh"));
    assert_eq!(entered.provider, Provider::Microsoft(Directory::Organization), "the directory its tenant is");
}

#[test]
fn a_client_gmail_shuts_out_adds_no_account_and_says_where_to_put_it_right() {
    let through = Through::Google(registered("123-own"));
    let off = Gmail(403, r#"{"error":{"message":"Off.","errors":[{"reason":"accessNotConfigured"}]}}"#);
    let Failure { why, remedy } = told(&through, &off).0.unwrap_err();
    assert!(why.contains("the Gmail API is off"), "{why}");
    let page = "https://console.cloud.google.com/apis/library/gmail.googleapis.com?project=123";
    assert_eq!(remedy.map(|remedy| remedy.page).as_deref(), Some(page), "in the client's own project");

    let barred = Gmail(403, r#"{"error":{"message":"No.","errors":[{"reason":"domainPolicy"}]}}"#);
    let Failure { why, remedy } = told(&through, &barred).0.unwrap_err();
    assert!(why.starts_with("The administrator of nok@chaiyo.onmicrosoft.com") && why.contains("123-own"), "{why}");
    assert_eq!(remedy, None, "theirs to put right");

    assert!(told(&through, &Offline).0.is_ok(), "an account Gmail can't say of for now is added");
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
    let clients = Clients { microsoft: Some(ore_sync::graph::client("ore".to_owned())), founder: None };
    let keychain = Arc::new(MemoryKeychain::new());
    let browser = Browser::new(clients, keychain, microsoft.clone(), waits.clone());
    let mut person = None;
    let signed = browser.sign_in(&WebSignIn::Add(Access::Microsoft), &mut |page| {
        person = Some(thread::spawn(move || come_back(&page.address)));
    });
    person.expect("the page was ready").join().unwrap();
    assert_eq!(signed.unwrap().email, "nok@chaiyo.example");
    assert_eq!(microsoft.traded.load(Ordering::SeqCst), 1, "the person signed in once");
    assert_eq!(waits.0.lock().unwrap()[..], ASKED_AGAIN_AFTER[..2]);
}

#[test]
fn who_signed_in_is_asked_again_a_few_times_and_only_while_that_may_help() {
    let graph = Microsoft::answering([BUSY; 6]);
    let (signed, waits) = told(&microsoft(), &*graph);
    assert_eq!(signed, Err("Outlook isn’t answering right now (503).".to_owned().into()));
    assert_eq!((waits, graph.left()), (ASKED_AGAIN_AFTER.to_vec(), 1));

    let denied = (403, r#"{"error":{"code":"ErrorAccessDenied","message":"Access is denied."}}"#);
    let graph = Microsoft::answering([denied, NOK]);
    let (signed, waits) = told(&microsoft(), &*graph);
    assert!(signed.is_err() && waits.is_empty(), "{signed:?}");
    assert_eq!(graph.left(), 1, "asked once");
}

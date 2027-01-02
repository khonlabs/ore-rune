//! The assistant as Settings sets it up: its key in the credential store, its models listed, and how
//! the person writes learned from the mail they sent.

use ore_core::fixture::{PERSONAL, WORK};
use rune::Runtime;
use rune::prefs::Prefs;

use super::*;
use crate::app::Outside;
use crate::app::fake_web::FakeWeb;

/// A credential store that keeps a key only once it is unlocked: until the guard on `locked` goes,
/// keeping waits, as it does for a person asked to unlock their keychain.
struct Unlocking {
    keys: MemoryKeychain,
    locked: Mutex<()>,
}

impl Vault for Unlocking {
    fn secret(&self, name: &str) -> Result<Option<Secret>, ore_keychain::Error> {
        self.keys.secret(name)
    }

    fn keep(&self, name: &str, secret: &Secret) -> Result<(), ore_keychain::Error> {
        let _unlocked = self.locked.lock().unwrap();
        self.keys.keep(name, secret)
    }

    fn forget(&self, name: &str) -> Result<(), ore_keychain::Error> {
        self.keys.forget(name)
    }
}

/// The headers each request listing models at `server` went with.
fn listed_at(provider: &Scripted, server: &str) -> Vec<Vec<(&'static str, String)>> {
    let listing = |sent: &Request| sent.url.starts_with(server) && sent.url.ends_with("/models");
    provider.sent().into_iter().filter(listing).map(|sent| sent.headers).collect()
}

#[test]
fn a_key_the_store_no_longer_has_is_asked_for_again() {
    let provider = Scripted::answering(openai);
    let (mut app, _) = reading(Scope::AllInboxes);
    app.assistant = Assistant::new(openai_setup(true), provider, Arc::new(MemoryKeychain::new()), app.wake.clone());
    let (mut rt, woken) = window(app);
    click(&mut rt, &woken, "reader-summarize");
    assert!(shows(&rt, &Failure::NoKey.to_string()));
    assert!(!rt.state.assistant.setup().has_key(Provider::OpenAi), "Settings asks for a key again");
    click(&mut rt, &woken, "reader-summary-settings");
    assert_eq!(rt.state.settings.page(), Some(Page::Ai));
}

#[test]
fn a_key_saved_in_settings_lists_the_models_and_the_one_chosen_readies_the_assistant() {
    let provider = Scripted::answering(openai);
    let (mut app, _) = reading(Scope::AllInboxes);
    let vault = Arc::new(Unlocking { keys: MemoryKeychain::new(), locked: Mutex::new(()) });
    app.assistant = Assistant::new(Setup::default(), provider.clone(), vault.clone(), app.wake.clone());
    let (mut rt, woken) = window(app);
    rt.update(|app, _| {
        assert!(app.change_ai(Change::Provider(Some(Provider::OpenAi))));
        app.set_up_assistant();
    });
    settle(&mut rt, &woken);
    assert_eq!(rt.state.assistant.setup().offer(), Offer::Unready);

    click(&mut rt, &woken, "settings-ai-key");
    rt.key(KeyEvent { key: Key::Text("sk-test".to_owned()), mods: Mods::default() });
    // The store keeps the key a while after the press, as a busy one does: the models are listed
    // in the same look that takes the key in, with nothing left for a later one.
    let locked = vault.locked.lock().unwrap();
    rt.click("settings-ai-key-save");
    drop(locked);
    settle(&mut rt, &woken);
    assert!(rt.state.assistant.setup().has_key(Provider::OpenAi));
    assert!(vault.keys.secret("openai").unwrap().is_some(), "kept in the store, not the preferences");
    assert!(rt.find("settings-ai-model-trigger").is_some(), "the models listed with the key");
    assert!(provider.sent().iter().any(|sent| sent.url.ends_with("/models")));

    rt.update(|app, _| assert!(app.change_ai(Change::Model(Provider::OpenAi, "gpt-new".to_owned()))));
    assert_eq!(rt.state.assistant.setup().offer(), Offer::Ready);
}

#[test]
fn a_key_found_gone_as_the_models_are_listed_is_asked_for_again() {
    let provider = Scripted::answering(openai);
    let (mut app, _) = reading(Scope::AllInboxes);
    app.assistant =
        Assistant::new(openai_setup(true), provider.clone(), Arc::new(MemoryKeychain::new()), app.wake.clone());
    app.set_up_assistant();
    let (mut rt, woken) = window(app);
    settle(&mut rt, &woken);
    assert!(!rt.state.assistant.setup().has_key(Provider::OpenAi));
    assert!(on_screen(&rt, "settings-ai-key") && !on_screen(&rt, "settings-ai-key-remove"));
    assert!(shows(&rt, "Add your API key to choose from the models it offers."));
    assert!(!shows(&rt, "There’s no API key"), "asked for once, in the key's own row");
    assert!(provider.sent().is_empty(), "nothing goes without it");
}

/// The compatible servers the tests below go between.
const ROUTER: &str = "https://openrouter.ai";
const OTHER: &str = "https://openrouter.example";

/// Ore on the preferences at `prefs`, asking `provider` with the keys `vault` keeps.
fn on_prefs(prefs: &std::path::Path, provider: &Arc<Scripted>, vault: &Arc<MemoryKeychain>) -> App {
    let outside = Outside {
        prefs: Prefs::at(prefs),
        http: provider.clone(),
        ai_keys: vault.clone(),
        ..Outside::memory(Arc::new(FakeWeb::default()), None)
    };
    let folder = prefs.parent().expect("the preferences are in a folder");
    App::on_file(folder.join("Mail.sqlite"), outside)
}

fn at(server: &str) -> Change {
    Change::Endpoint(format!("{server}/api/v1"))
}

#[test]
fn a_servers_key_goes_to_that_server_alone_in_this_run_and_the_next() {
    let folder = tempfile::tempdir().unwrap();
    let prefs = folder.path().join("prefs.json");
    let (provider, vault) = (Scripted::answering(openai), Arc::new(MemoryKeychain::new()));
    let (mut rt, woken) = window(on_prefs(&prefs, &provider, &vault));
    rt.update(|app, _| {
        app.change_ai(Change::Provider(Some(Provider::Compatible)));
        app.change_ai(at(ROUTER));
        app.assistant.keep(Provider::Compatible, Secret::new("sk-router"));
    });
    settle(&mut rt, &woken);
    assert!(rt.state.assistant.setup().has_key(Provider::Compatible));
    rt.update(|app, _| app.set_up_assistant());
    settle(&mut rt, &woken);
    assert_eq!(listed_at(&provider, ROUTER), [[("Authorization", "Bearer sk-router".to_owned())]]);

    rt.update(|app, _| assert!(app.change_ai(at(OTHER))));
    rt.update(|app, _| app.settings.close());
    rt.update(|app, _| app.set_up_assistant());
    settle(&mut rt, &woken);
    assert_eq!(listed_at(&provider, OTHER), [[]], "the other is asked without one");
    assert!(on_screen(&rt, "settings-ai-key"), "and may be given its own");
    assert!(vault.secret("compatible").unwrap().is_some(), "the one kept is left as it was");
    rt.update(|app, tx| app.close(tx));

    let mut next = on_prefs(&prefs, &provider, &vault);
    assert!(!next.assistant.setup().has_key(Provider::Compatible));
    next.change_ai(at(ROUTER));
    assert!(next.assistant.setup().has_key(Provider::Compatible), "back at its server, it is there");
}

#[test]
fn a_key_an_earlier_ore_kept_is_for_the_address_it_was_kept_with() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("prefs.json");
    let mut prefs = Prefs::at(&path);
    prefs.set("ai.provider", "compatible").unwrap();
    prefs.set("ai.endpoint", "https://openrouter.ai/api/v1").unwrap();
    prefs.set("ai.compatible.key", &true).unwrap();
    drop(prefs);
    let (provider, vault) = (Scripted::answering(openai), vault_with(Provider::Compatible, "sk-router"));
    let (mut rt, woken) = window(on_prefs(&path, &provider, &vault));
    settle(&mut rt, &woken);
    assert!(rt.state.assistant.setup().has_key(Provider::Compatible), "it goes on working");
    rt.update(|app, _| assert!(app.change_ai(at(OTHER))));
    rt.update(|app, tx| app.close(tx));

    let next = on_prefs(&path, &provider, &vault);
    assert!(!next.assistant.setup().has_key(Provider::Compatible), "and never becomes another server's");
}

#[test]
fn what_settings_has_written_is_there_when_ore_was_quit_over_it() {
    let folder = tempfile::tempdir().unwrap();
    let prefs = folder.path().join("prefs.json");
    let (provider, vault) = (Scripted::answering(openai), Arc::new(MemoryKeychain::new()));
    let (mut rt, woken) = window(on_prefs(&prefs, &provider, &vault));
    rt.update(|app, _| {
        app.change_ai(Change::Provider(Some(Provider::Compatible)));
        app.set_up_assistant();
    });
    settle(&mut rt, &woken);
    click(&mut rt, &woken, "settings-ai-endpoint");
    rt.key(KeyEvent { key: Key::Text("http://localhost:11434/v1".to_owned()), mods: Mods::default() });
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.assistant.setup().endpoint, "", "still being written");
    rt.update(|app, tx| app.close(tx));
    assert_eq!(on_prefs(&prefs, &provider, &vault).assistant.setup().endpoint, "http://localhost:11434/v1");
}

/// Scrolls Settings' page until `key` shows whole, as the person would, then clicks it.
fn click_in_settings(rt: &mut Runtime<App>, woken: &std::sync::mpsc::Receiver<()>, key: &str) {
    let rect = |rt: &Runtime<App>, found: &dyn Fn(&str) -> bool| {
        let element = rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref().is_some_and(found));
        element.unwrap_or_else(|| panic!("{key} shows in Settings")).rect
    };
    for _ in 0..24 {
        let [px, top, pw, ph] = rect(rt, &|found| found.starts_with("settings-page-"));
        let [_, y, _, h] = rect(rt, &|found| found == key);
        if y >= top && y + h <= top + ph {
            break;
        }
        rt.wheel(px + pw / 2.0, top + ph / 2.0, if y < top { 60.0 } else { -60.0 });
        settle(rt, woken);
    }
    click(rt, woken, key);
}

#[test]
fn a_style_is_learned_from_the_mail_an_account_sent_and_kept_as_its_own() {
    let provider = Scripted::answering(openai);
    let (mut rt, woken) = reading_with(provider.clone());
    rt.update(|app, _| app.set_up_assistant());
    settle(&mut rt, &woken);
    assert!(shows(&rt, "Too little mail sent from this account"), "the personal account sent one message");
    click_in_settings(&mut rt, &woken, &format!("settings-ai-style-{}-learn", PERSONAL.0));
    // The page lists the provider's models as it opens: no mail goes with that.
    let asked = |provider: &Scripted| -> Vec<Request> {
        provider.sent().into_iter().filter(|sent| !sent.url.ends_with("/models")).collect()
    };
    assert!(asked(&provider).is_empty(), "nothing goes for it");

    click_in_settings(&mut rt, &woken, &format!("settings-ai-style-{}-learn", WORK.0));
    let [sent] = asked(&provider).try_into().unwrap();
    let asked = String::from_utf8_lossy(&sent.body).into_owned();
    assert!(asked.contains("<emails>\\n"), "the mail sent went, fenced: {asked}");
    assert!(asked.contains("The sync engine now resumes"), "read off the disk, whole: {asked}");
    assert!(asked.contains("Rune migration plan") || asked.contains("moving Ore to Rune"), "{asked}");
    assert!(!asked.contains("Chiang Mai"), "another account's mail stays out: {asked}");

    let work = rt.state.store.account(WORK).unwrap().email.clone();
    let personal = rt.state.store.account(PERSONAL).unwrap().email.clone();
    let setup = rt.state.assistant.setup();
    assert_eq!(setup.style(&work), "- They met on Friday.\n- Nok sends the deck.");
    assert_eq!(setup.style(&personal), "");
    assert!(on_screen(&rt, &format!("settings-ai-style-{}-guide", WORK.0)), "the guide opens to read");
    assert!(shows(&rt, "The assistant writes this way from this account."));
}

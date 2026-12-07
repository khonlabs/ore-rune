use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

use ore_feature_settings::{Asking, Handler, Page};
use rune::{Runtime, UrlSchemeError};

use super::{Claim, DemoLinks, EmailLinks};
use crate::App;
use crate::testing::{click, demo, settle, window};

/// The demo in a window, asking `links` which app opens email links.
fn linked(links: Arc<dyn EmailLinks>) -> (Runtime<App>, mpsc::Receiver<()>) {
    let mut app = demo();
    app.offer_mail_app(links);
    window(app)
}

/// Ore leaves the front and comes back, as `App::focus` hears it.
fn leave_and_return(rt: &mut Runtime<App>) {
    rt.update(|app, tx| app.focus(false, tx));
    rt.update(|app, tx| app.focus(true, tx));
}

fn handler(rt: &Runtime<App>) -> Option<Handler> {
    rt.state.mail_app.as_ref().and_then(|mail_app| mail_app.record().handler().cloned())
}

fn words(rt: &Runtime<App>) -> Option<String> {
    let detail = rt.elements().into_iter().find(|e| e.key.as_deref() == Some("settings-mail-app-detail"));
    detail.and_then(|e| e.text)
}

/// A system that counts its lookups and refuses Ore, saying `why`.
struct Refusing {
    lookups: AtomicUsize,
    why: UrlSchemeError,
}

impl EmailLinks for Refusing {
    fn opened_by(&self) -> Handler {
        self.lookups.fetch_add(1, Ordering::SeqCst);
        Handler::Nothing
    }

    fn claim(&self) -> Claim {
        Box::pin(std::future::ready(Err(self.why.clone())))
    }
}

fn refusing(why: UrlSchemeError) -> Arc<Refusing> {
    Arc::new(Refusing { lookups: AtomicUsize::new(0), why })
}

#[test]
fn nothing_is_asked_of_the_system_until_general_shows_the_row() {
    let links = refusing(UrlSchemeError::Failed("no".into()));
    let (mut rt, woken) = linked(links.clone());
    settle(&mut rt, &woken);
    assert_eq!(links.lookups.load(Ordering::SeqCst), 0);
    assert_eq!(handler(&rt), None);

    click(&mut rt, &woken, "settings-button");
    assert_eq!(rt.state.settings.page(), Some(Page::General));
    assert_eq!(links.lookups.load(Ordering::SeqCst), 1);
    assert_eq!(words(&rt).as_deref(), Some("No app is set to open email links."));
}

#[test]
fn the_row_names_the_app_and_making_ore_the_default_reads_back_the_change() {
    let (mut rt, woken) = linked(Arc::new(DemoLinks::default()));
    click(&mut rt, &woken, "settings-button");
    assert_eq!(handler(&rt), Some(Handler::Other("Mail".into())));
    assert_eq!(words(&rt).as_deref(), Some("Email links open in Mail."));

    click(&mut rt, &woken, "settings-mail-app-make-default");
    assert_eq!(handler(&rt), Some(Handler::Ore), "looked up again once the system answered");
    assert_eq!(words(&rt).as_deref(), Some("Email links open in Ore."));
    assert!(rt.find("settings-mail-app-done").is_some());
    assert!(rt.find("settings-mail-app-make-default").is_none());
}

#[test]
fn it_is_looked_up_again_each_time_general_shows_and_each_time_ore_comes_back() {
    let links = refusing(UrlSchemeError::Failed("no".into()));
    let (mut rt, woken) = linked(links.clone());
    click(&mut rt, &woken, "settings-button");
    assert_eq!(links.lookups.load(Ordering::SeqCst), 1);
    settle(&mut rt, &woken);
    assert_eq!(links.lookups.load(Ordering::SeqCst), 1, "once while it stays in sight");

    leave_and_return(&mut rt);
    settle(&mut rt, &woken);
    assert_eq!(links.lookups.load(Ordering::SeqCst), 2, "the person may have picked another app meanwhile");

    rt.state.settings.show(Page::Shortcuts);
    settle(&mut rt, &woken);
    rt.state.settings.show(Page::General);
    settle(&mut rt, &woken);
    assert_eq!(links.lookups.load(Ordering::SeqCst), 3);

    rt.state.settings.close();
    leave_and_return(&mut rt);
    settle(&mut rt, &woken);
    assert_eq!(links.lookups.load(Ordering::SeqCst), 3, "out of sight, nothing is asked");
}

#[test]
fn a_refusal_is_told_in_the_row_and_a_copy_that_cannot_ask_offers_no_button() {
    let why = "The operation couldn’t be completed.".to_owned();
    let (mut rt, woken) = linked(refusing(UrlSchemeError::Failed(why.clone())));
    click(&mut rt, &woken, "settings-button");
    click(&mut rt, &woken, "settings-mail-app-make-default");
    let asking = rt.state.mail_app.as_ref().map(|mail_app| mail_app.record().asking().clone());
    assert_eq!(asking, Some(Asking::Failed(why.clone())));
    assert_eq!(words(&rt), Some(format!("Couldn’t make Ore the default mail app: {why}")));

    let why = "needs macOS 12 or later".to_owned();
    let (mut rt, woken) = linked(refusing(UrlSchemeError::Unsupported(why.clone())));
    click(&mut rt, &woken, "settings-button");
    click(&mut rt, &woken, "settings-mail-app-make-default");
    assert_eq!(words(&rt), Some(format!("Ore can’t make itself the default here: {why}.")));
    assert!(rt.find("settings-mail-app-make-default").is_none());
}

#[test]
fn general_leaves_the_row_out_where_the_system_does_not_say() {
    let (mut rt, woken) = window(demo());
    click(&mut rt, &woken, "settings-button");
    assert!(rt.find("settings-appearance").is_some());
    assert!(rt.find("settings-mail-app-detail").is_none());
}

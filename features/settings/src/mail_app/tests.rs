use rune::{Runtime, UrlSchemeError};

use super::*;
use crate::tests::{Host, element, opened, settle, shown};

fn mail(name: &str) -> Handler {
    Handler::Other(name.to_owned())
}

/// A record that has looked up `handler`, as the row coming into sight does.
fn found(handler: Handler) -> MailApp {
    let mut mail_app = MailApp::default();
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::LookUp);
    assert_eq!(mail_app.step(Event::Found(handler)), Effect::None);
    mail_app
}

#[test]
fn the_app_is_looked_up_when_the_row_comes_into_sight_and_once_while_it_stays() {
    let mut mail_app = MailApp::default();
    assert_eq!(mail_app.step(Event::Seen(false)), Effect::None, "out of sight, nothing is asked");
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::LookUp);
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::None, "one lookup at a time");
    assert_eq!(mail_app.handler(), None);

    assert_eq!(mail_app.step(Event::Found(mail("Mail"))), Effect::None);
    assert_eq!(mail_app.handler(), Some(&mail("Mail")));
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::None, "the answer holds while nothing changes");
}

#[test]
fn it_is_looked_up_again_once_back_in_sight_or_back_at_the_front_showing_the_last_answer_meanwhile() {
    let mut mail_app = found(mail("Mail"));
    assert_eq!(mail_app.step(Event::Seen(false)), Effect::None);
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::LookUp);
    assert_eq!(mail_app.handler(), Some(&mail("Mail")), "until the next answer comes");
    assert_eq!(mail_app.step(Event::Found(mail("Spark"))), Effect::None);

    assert_eq!(mail_app.step(Event::Returned), Effect::None);
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::LookUp, "the person may have picked another app meanwhile");
    assert_eq!(mail_app.handler(), Some(&mail("Spark")));
}

#[test]
fn an_answer_that_comes_after_the_row_left_sight_is_shown_but_looked_up_again() {
    let mut mail_app = MailApp::default();
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::LookUp);
    assert_eq!(mail_app.step(Event::Seen(false)), Effect::None);
    assert_eq!(mail_app.step(Event::Found(Handler::Nothing)), Effect::None);
    assert_eq!(mail_app.handler(), Some(&Handler::Nothing));
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::LookUp, "it may be out of date by now");
}

#[test]
fn asking_waits_for_the_system_and_then_reads_back_what_changed() {
    let mut mail_app = found(mail("Mail"));
    assert_eq!(mail_app.step(Event::Ask), Effect::Claim);
    assert_eq!(mail_app.asking(), &Asking::Waiting);
    assert_eq!(mail_app.step(Event::Ask), Effect::None, "once at a time");

    assert_eq!(mail_app.step(Event::Answered(Ok(()))), Effect::None);
    assert_eq!(mail_app.asking(), &Asking::Idle);
    assert_eq!(mail_app.handler(), Some(&mail("Mail")), "not assumed: the system has the answer");
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::LookUp);
    assert_eq!(mail_app.step(Event::Found(Handler::Ore)), Effect::None);
    assert_eq!(mail_app.step(Event::Ask), Effect::None, "Ore opens them already");
}

#[test]
fn a_refusal_says_why_and_can_be_asked_again() {
    let mut mail_app = found(Handler::Nothing);
    assert_eq!(mail_app.step(Event::Ask), Effect::Claim);
    let why = "The operation couldn’t be completed.".to_owned();
    assert_eq!(mail_app.step(Event::Answered(Err(UrlSchemeError::Failed(why.clone())))), Effect::None);
    assert_eq!(mail_app.asking(), &Asking::Failed(why));
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::LookUp, "what changed is read back after a refusal too");
    assert_eq!(mail_app.step(Event::Ask), Effect::Claim);
}

#[test]
fn a_refusal_is_told_until_the_system_names_another_app() {
    let mut mail_app = found(mail("Mail"));
    assert_eq!(mail_app.step(Event::Ask), Effect::Claim);
    let why = "Declined.".to_owned();
    assert_eq!(mail_app.step(Event::Answered(Err(UrlSchemeError::Failed(why.clone())))), Effect::None);
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::LookUp);
    assert_eq!(mail_app.step(Event::Found(mail("Mail"))), Effect::None);
    assert_eq!(mail_app.asking(), &Asking::Failed(why), "read back as it was: still told");

    // The person makes Ore the default in Mail's settings, and comes back.
    assert_eq!(mail_app.step(Event::Returned), Effect::None);
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::LookUp);
    assert_eq!(mail_app.step(Event::Found(Handler::Ore)), Effect::None);
    assert_eq!(mail_app.asking(), &Asking::Idle, "old news once the system's answer changed");
}

#[test]
fn a_copy_that_cannot_ask_says_why_and_asks_no_more() {
    let mut mail_app = found(mail("Mail"));
    assert_eq!(mail_app.step(Event::Ask), Effect::Claim);
    let why = "needs macOS 12 or later".to_owned();
    assert_eq!(mail_app.step(Event::Answered(Err(UrlSchemeError::Unsupported(why.clone())))), Effect::None);
    assert_eq!(mail_app.asking(), &Asking::Unable(why));
    assert_eq!(mail_app.step(Event::Ask), Effect::None);
}

#[test]
fn an_answer_nothing_asked_for_changes_nothing() {
    let mut mail_app = found(mail("Mail"));
    let before = mail_app.clone();
    assert_eq!(mail_app.step(Event::Answered(Ok(()))), Effect::None);
    assert_eq!(mail_app, before);
}

fn words(rt: &Runtime<Host>) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some("settings-mail-app-detail")).and_then(|e| e.text)
}

/// General, open, with the row showing `mail_app`.
fn general(mail_app: MailApp) -> Runtime<Host> {
    let mut rt = opened();
    rt.state.mail_app = Some(mail_app);
    rt.invalidate();
    settle(&mut rt);
    rt
}

#[test]
fn general_has_no_row_where_the_system_does_not_say() {
    let rt = opened();
    assert!(shown(&rt, "settings-appearance"));
    assert!(!shown(&rt, "settings-mail-app-detail"));
}

#[test]
fn the_row_names_the_app_that_opens_email_links_and_makes_it_ore_on_request() {
    let rt = general(MailApp::default());
    assert_eq!(words(&rt).as_deref(), Some("Looking up which app opens email links…"));
    assert!(!shown(&rt, "settings-mail-app-make-default"), "nothing to offer until the answer comes");

    let mut rt = general(found(mail("Mail")));
    assert_eq!(words(&rt).as_deref(), Some("Email links open in Mail."));
    rt.click("settings-mail-app-make-default");
    settle(&mut rt);
    assert_eq!(rt.state.claims, 1);
    assert_eq!(words(&rt).as_deref(), Some("Waiting for the system to make Ore the default…"));
    rt.click("settings-mail-app-make-default");
    settle(&mut rt);
    assert_eq!(rt.state.claims, 1, "the button is off while the system decides");

    let mail_app = rt.state.mail_app.as_mut().unwrap();
    assert_eq!(mail_app.step(Event::Answered(Ok(()))), Effect::None);
    assert_eq!(mail_app.step(Event::Seen(true)), Effect::LookUp);
    assert_eq!(mail_app.step(Event::Found(Handler::Ore)), Effect::None);
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(words(&rt).as_deref(), Some("Email links open in Ore."));
    assert!(shown(&rt, "settings-mail-app-done"));
    assert!(!shown(&rt, "settings-mail-app-make-default"));
}

#[test]
fn the_row_says_when_no_app_opens_them_and_why_ore_could_not_become_it() {
    let rt = general(found(Handler::Nothing));
    assert_eq!(words(&rt).as_deref(), Some("No app is set to open email links."));
    assert!(shown(&rt, "settings-mail-app-make-default"));

    let mut refused = found(Handler::Nothing);
    assert_eq!(refused.step(Event::Ask), Effect::Claim);
    assert_eq!(refused.step(Event::Answered(Err(UrlSchemeError::Failed("Declined.".into())))), Effect::None);
    let rt = general(refused);
    assert_eq!(words(&rt).as_deref(), Some("Couldn’t make Ore the default mail app: Declined."));
    assert!(shown(&rt, "settings-mail-app-make-default"), "it can be asked again");

    let mut unable = found(Handler::Nothing);
    assert_eq!(unable.step(Event::Ask), Effect::Claim);
    let why = "the app isn't running from an .app bundle with a bundle identifier";
    assert_eq!(unable.step(Event::Answered(Err(UrlSchemeError::Unsupported(why.into())))), Effect::None);
    let rt = general(unable.clone());
    assert_eq!(words(&rt), Some(format!("Ore can’t make itself the default here: {why}.")));
    assert!(!shown(&rt, "settings-mail-app-make-default"));

    // Made the default elsewhere: the copy still can't ask, but nothing is left to ask for.
    assert_eq!(unable.step(Event::Returned), Effect::None);
    assert_eq!(unable.step(Event::Seen(true)), Effect::LookUp);
    assert_eq!(unable.step(Event::Found(Handler::Ore)), Effect::None);
    let rt = general(unable);
    assert_eq!(words(&rt).as_deref(), Some("Email links open in Ore."));
    assert!(shown(&rt, "settings-mail-app-done"));
}

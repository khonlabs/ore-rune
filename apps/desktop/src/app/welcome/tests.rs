use std::sync::{Arc, mpsc};
use std::time::Duration;

use ore_core::MailStore;

use crate::app::fake_web::FakeWeb;

use super::*;

#[test]
fn the_mark_is_drawn_once_the_icon_the_bundle_carries_has_decoded() {
    let mut mark = Mark::default();
    assert!(mark.image().is_none() && mark.is_settled() && !mark.settle(), "nothing asked for yet");

    let (wake, woken) = mpsc::channel();
    // Once the test is over, nobody listens.
    mark.load(Arc::new(move || wake.send(()).unwrap_or(())));
    let Mark::Decoding(image) = &mark else { panic!("decoding, not {mark:?}") };
    assert_eq!(image.wait(), Ok([256, 256]), "the bundle's icon, 256 pixels a side");
    // The image threads wake the window after the mark is ready, so the wake is waited for.
    woken.recv_timeout(Duration::from_secs(10)).expect("the window is woken to draw it");

    assert!(mark.settle(), "decoded just now");
    assert!(mark.image().is_some() && mark.is_settled());
    assert!(!mark.settle(), "once");
    mark.load(Arc::new(|| {}));
    assert!(matches!(mark, Mark::Decoded(_)), "decoded once a run");
}

#[test]
fn the_window_welcomes_the_person_only_while_their_open_mail_holds_no_account() {
    let mut app = App::demo(Arc::new(FakeWeb::default()), None);
    assert!(!app.store.accounts().is_empty() && !app.welcomes(), "the demo's accounts");

    app.store = MailStore::new();
    assert!(app.welcomes());

    app.mail = Mail::Opening(Vec::new());
    assert!(!app.welcomes(), "the mail opening holds its place");
}

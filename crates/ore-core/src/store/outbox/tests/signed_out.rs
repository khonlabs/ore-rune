//! An account whose server turns its messages back for want of a sign-in.

use super::*;
use crate::outbox::Failure;

fn refused() -> Failure {
    Failure::SignIn("Wrong password.".to_owned())
}

#[test]
fn a_server_that_lets_ore_in_no_more_is_asked_once_for_all_that_waits_for_it() {
    let mut store = filing();
    let later = |store: &mut MailStore, account, name: &str, at: Timestamp| {
        let mut draft = Draft::start(DraftId::new(name), &Prefill::default(), store.account(account).unwrap());
        draft.to = "ploy@ore.example".to_owned();
        store.schedule(draft, stamp(), at).unwrap()
    };
    let tried = sending_from(&mut store, HOME);
    store.not_delivered(tried, Failure::Later("Server busy.".to_owned()), at(6));
    let asked = sending_from(&mut store, HOME);
    let in_line = later(&mut store, HOME, "D-20", at(7));
    let next_week = later(&mut store, HOME, "D-21", at(7 * 24 * 3600));
    let elsewhere = sending_from(&mut store, WORK);
    let elsewhere_was = phase(&store, elsewhere);
    store.take_changes();

    assert!(store.not_delivered(asked, refused(), at(9)));
    for id in [tried, asked, in_line] {
        let waits = phase(&store, id);
        assert_eq!(waits.due(), Some(at(9 + 3600)), "each would be turned back in its turn");
        assert!(matches!(waits, Phase::Retrying { error, earlier: Earlier::Unsent, .. } if error == "Wrong password."));
    }
    assert_eq!(store.queued(in_line).unwrap().stamp.date, at(9), "dated as its time came");
    assert_eq!(phase(&store, next_week), Phase::Scheduled { at: at(7 * 24 * 3600) }, "its time is yet to come");
    assert_eq!(phase(&store, elsewhere), elsewhere_was, "another account's server is another matter");
    assert_eq!(store.take_changes().queued().count(), 3, "kept as they now wait");
    assert!(store.ask_due(at(10)).is_empty());

    store.hurry_outbox(HOME, at(60));
    assert_eq!(store.ask_due(at(60)), [tried], "signed in again, they go in their turn");
    store.delivered(tried, &unnamed("abc@home.example"), at(61));
    assert_eq!(store.ask_due(at(61)), [asked]);
}

use jiff::SignedDuration;
use ore_core::chat::ConversationView;
use ore_core::{Document, MessageId, Scope, Timestamp, fixture};
use ore_ui::format;
use rune::Runtime;

use crate::tests::{Host, reading, settle, texts};

/// The work inbox's first message open, the person's answer to it scheduled for a day on, and when
/// that is.
fn scheduled() -> (Runtime<Host>, MessageId, Timestamp) {
    let mut store = fixture::demo();
    let scope = Scope::Mailbox(fixture::WORK_INBOX);
    let open = store.messages_in(scope)[0];
    let at = format::now() + SignedDuration::from_hours(24);
    let answer = fixture::scheduled(store.message(open).unwrap(), at);
    let answer = store.ingest(answer).unwrap();
    (reading(store, scope, open, Document::default()), answer, at)
}

fn shown(rt: &Runtime<Host>, key: &str) -> bool {
    rt.elements().iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

fn says(rt: &Runtime<Host>, said: &str) -> bool {
    texts(rt).iter().any(|text| text == said)
}

const UNSENT: &str = "This message hasn’t been sent yet. To change or cancel it, open it in Gmail.";

#[test]
fn a_scheduled_message_says_when_it_goes_closed_and_that_it_hasnt_gone_opened_up() {
    let (mut rt, answer, at) = scheduled();
    let goes = format!("Scheduled for {}", format::coming(at, format::now()));
    assert!(says(&rt, &goes), "in place of its date: {:?}", texts(&rt));
    assert!(!says(&rt, &format::long_date(at)));
    assert!(!says(&rt, UNSENT), "closed, it is one line");

    rt.click(&format!("reader-message-{}-turn", answer.0));
    settle(&mut rt);
    assert!(says(&rt, &goes) && says(&rt, UNSENT));
}

#[test]
fn only_the_scheduled_message_of_a_conversation_says_so() {
    let (rt, answer, _) = scheduled();
    let open = rt.state.selection.open().unwrap();
    assert!(shown(&rt, &format!("reader-message-{}-scheduled", answer.0)));
    for other in rt.state.store.conversation(open).into_iter().filter(|&id| id != answer) {
        assert!(!shown(&rt, &format!("reader-message-{}-scheduled", other.0)), "{other:?} was sent");
        assert!(!shown(&rt, &format!("reader-scheduled-{}", other.0)));
    }
}

#[test]
fn its_bubble_says_when_it_goes_under_the_day_it_does() {
    let (mut rt, answer, at) = scheduled();
    rt.update(|host, _| host.conversation_view = ConversationView::Chat);
    settle(&mut rt);
    assert!(says(&rt, &format!("Scheduled for {}", format::time_of_day(at))), "{:?}", texts(&rt));
    assert!(!says(&rt, UNSENT), "brief, it says no more");

    rt.click(&format!("reader-bubble-{}-turn", answer.0));
    settle(&mut rt);
    assert!(says(&rt, UNSENT));
}

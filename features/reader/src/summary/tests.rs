use ore_ai::{AskId, Block, Failure, Offer, Text};
use ore_core::chat::ConversationView;
use ore_core::document::{Block as Paragraph, Text as Words};
use ore_core::{Document, MessageId, Scope, fixture};
use rune::{PointerPress, Runtime};

use super::*;
use crate::tests::{Host, reading, settle, texts};
use crate::{menu, shown};

const A: MessageId = MessageId(1);
const B: MessageId = MessageId(2);
const FIRST: AskId = AskId(1);
const WHOLE: Summed = Summed::Conversation;

/// The whole conversation summed up as `text` says.
fn summed_up(text: &str) -> Summary {
    Summary::Shown { of: WHOLE, text: Text::parse(text) }
}

#[test]
fn a_summary_waits_for_its_bodies_then_asks_once() {
    let mut state = Summary::Idle;
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: true }), (Effect::None, false));
    assert_eq!(step(&mut state, Event::Asked { open: A, of: WHOLE }), (Effect::None, true));
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: false }), (Effect::None, false));
    let asks = Effect::Ask { open: A, of: WHOLE };
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: true }), (asks, false));
    assert_eq!(step(&mut state, Event::Sent(FIRST)), (Effect::None, true));
    assert_eq!(state, Summary::Asking { ask: FIRST, of: WHOLE });
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: true }), (Effect::None, false), "once");
}

#[test]
fn the_answer_awaited_is_shown_and_any_other_let_go() {
    let mut state = Summary::Asking { ask: FIRST, of: WHOLE };
    assert_eq!(step(&mut state, Event::Came(AskId(9), Ok("Stale".to_owned()))), (Effect::None, false));
    assert_eq!(step(&mut state, Event::Came(FIRST, Ok("- One\n- Two".to_owned()))), (Effect::None, true));
    assert_eq!(state, Summary::Shown { of: WHOLE, text: Text::parse("- One\n- Two") });
    let mut blank = Summary::Asking { ask: FIRST, of: WHOLE };
    step(&mut blank, Event::Came(FIRST, Ok("  ".to_owned())));
    assert_eq!(blank, Summary::Failed { of: WHOLE, why: Failure::Empty });
}

#[test]
fn a_summary_is_dropped_when_another_message_opens_or_the_person_closes_it() {
    for open in [Some(B), None] {
        let mut state = Summary::Gathering { open: A, of: WHOLE };
        assert_eq!(step(&mut state, Event::Looked { open, settled: true }), (Effect::None, true));
        assert_eq!(state, Summary::Idle);
    }
    let mut state = Summary::Asking { ask: FIRST, of: WHOLE };
    assert_eq!(step(&mut state, Event::Closed), (Effect::None, true));
    assert_eq!(step(&mut state, Event::Came(FIRST, Ok("Late".to_owned()))), (Effect::None, false));
    assert_eq!(state, Summary::Idle);
}

/// The demo's conversation about the Reader's design, its newest message open, the assistant as
/// `offer` says. Only the open message's body has come.
fn design(offer: Offer) -> (Runtime<Host>, MessageId, Vec<MessageId>) {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let conversation = store.conversation(open);
    let mut rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), open, said("Round two is up."));
    rt.state.assistant = crate::tests::offering(offer);
    rt.invalidate();
    settle(&mut rt);
    (rt, open, conversation)
}

fn said(fresh: &str) -> Document {
    Document::new(vec![Paragraph::Paragraph(Words::plain(fresh))], Vec::new())
}

fn poll_now(rt: &mut Runtime<Host>) -> bool {
    let mut changed = false;
    rt.update(|host, _| changed = poll(host));
    settle(rt);
    changed
}

fn shows(rt: &Runtime<Host>, key: &str) -> bool {
    rt.elements().into_iter().any(|element| !element.exiting && element.key.as_deref() == Some(key))
}

#[test]
fn no_provider_no_button() {
    let (rt, _, _) = design(Offer::Off);
    assert!(!shows(&rt, "reader-summarize"));
}

#[test]
fn an_assistant_not_yet_set_up_sends_the_person_to_settings() {
    let (mut rt, _, _) = design(Offer::Unready);
    rt.click("reader-summarize");
    settle(&mut rt);
    assert_eq!(rt.state.set_up, 1);
    assert!(rt.state.summaries.is_empty());
    assert!(!shows(&rt, "reader-summary"));
}

#[test]
fn summarize_gathers_every_body_then_asks_with_the_conversation_written_out() {
    let (mut rt, _, conversation) = design(Offer::Ready);
    rt.click("reader-summarize");
    settle(&mut rt);
    assert!(rt.state.summaries.is_empty(), "the bodies are on their way");
    assert!(shows(&rt, "reader-summary-waiting"));
    assert_eq!(shown(&rt.state), conversation, "so the app reads them all");

    rt.update(|host, _| {
        for &message in &conversation {
            host.bodies.entry(message).or_insert_with(|| Some(said("Here is the first draft.")));
        }
    });
    assert!(poll_now(&mut rt));
    let [asked] = rt.state.summaries.as_slice() else { panic!("asked once: {:?}", rt.state.summaries) };
    assert!(asked.contains("Round two is up.") && asked.contains("Here is the first draft."), "{asked}");
    assert!(!poll_now(&mut rt), "and no more");

    let answer = "The second round is ready for review.\n\nAction items:\n- Review it by Friday";
    rt.update(|host, _| assert!(summarized(host, FIRST, Ok(answer.to_owned()))));
    settle(&mut rt);
    let shown = texts(&rt);
    assert!(shown.contains(&"The second round is ready for review.".to_owned()), "{shown:?}");
    assert!(shown.contains(&"Action items:".to_owned()));
    assert!(shown.contains(&"Review it by Friday".to_owned()));
}

#[test]
fn a_failure_says_why_and_offers_settings_where_they_set_it_right() {
    let (mut rt, open, _) = design(Offer::Ready);
    rt.update(|host, _| {
        host.reader_mut().summary = Summary::Asking { ask: FIRST, of: WHOLE };
        summarized(host, FIRST, Err(Failure::KeyRefused("Invalid API key".to_owned())));
    });
    settle(&mut rt);
    assert!(texts(&rt).contains(&Failure::KeyRefused("Invalid API key".to_owned()).to_string()));
    rt.click("reader-summary-settings");
    settle(&mut rt);
    assert_eq!(rt.state.set_up, 1);
    rt.click("reader-summary-again");
    settle(&mut rt);
    assert_eq!(rt.state.reader.summary, Summary::Gathering { open, of: WHOLE }, "asked again");
}

#[test]
fn closing_the_summary_puts_it_away() {
    let (mut rt, _, _) = design(Offer::Ready);
    rt.update(|host, _| host.reader_mut().summary = summed_up("All good."));
    settle(&mut rt);
    assert!(shows(&rt, "reader-summary-copy"));
    rt.click("reader-summary-close");
    settle(&mut rt);
    assert!(!shows(&rt, "reader-summary"));
}

#[test]
fn a_summary_is_asked_about_further_in_the_assistants_chat() {
    let (mut rt, _, _) = design(Offer::Ready);
    rt.update(|host, _| host.reader_mut().summary = summed_up("All good.\n\n- Ship it"));
    settle(&mut rt);
    rt.click("reader-summary-follow-up");
    settle(&mut rt);
    assert_eq!(rt.state.followed_up, ["All good.\n\n- Ship it"], "the chat starts from the summary");
    assert!(!shows(&rt, "reader-summary"), "which is in the chat now");

    // One on its way, or none, has nothing to go on from.
    rt.update(|host, _| host.reader_mut().summary = Summary::Asking { ask: FIRST, of: WHOLE });
    settle(&mut rt);
    assert!(shows(&rt, "reader-summary-waiting") && !shows(&rt, "reader-summary-follow-up"));
}

#[test]
fn leaving_the_conversation_forgets_its_summary() {
    let (mut rt, _, _) = design(Offer::Ready);
    rt.update(|host, _| host.reader_mut().summary = summed_up("All good."));
    rt.state.reader.leave();
    assert_eq!(rt.state.reader.summary, Summary::Idle);
}

#[test]
fn a_summary_of_one_message_waits_for_that_message_alone() {
    let of = Summed::Message(B);
    let mut state = Summary::Idle;
    assert_eq!(step(&mut state, Event::Asked { open: A, of }), (Effect::None, true));
    assert_eq!(state.of(), Some(of));
    let asks = Effect::Ask { open: A, of };
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: true }), (asks, false));
    step(&mut state, Event::Sent(FIRST));
    assert_eq!(step(&mut state, Event::Came(FIRST, Ok("Short.".to_owned()))), (Effect::None, true));
    assert_eq!(state, Summary::Shown { of, text: Text::parse("Short.") });

    // Asking for the whole takes its place: one summary at a time.
    step(&mut state, Event::Asked { open: A, of: WHOLE });
    assert_eq!(state, Summary::Gathering { open: A, of: WHOLE });
}

/// The top of the element keyed `key`.
fn top(rt: &Runtime<Host>, key: &str) -> f32 {
    let found = rt.elements().into_iter().find(|element| !element.exiting && element.key.as_deref() == Some(key));
    found.unwrap_or_else(|| panic!("{key} shows")).rect[1]
}

/// Picks Summarize Message, or what it reads as, from the More menu of `message`'s card.
fn from_card_menu(rt: &mut Runtime<Host>, message: MessageId) {
    rt.click(&format!("reader-message-{}-more", message.0));
    settle(rt);
    rt.click("reader-menu-summarize");
    settle(rt);
}

#[test]
fn a_message_is_summed_up_alone_above_what_it_says() {
    let (mut rt, open, conversation) = design(Offer::Ready);
    from_card_menu(&mut rt, open);
    let [asked] = rt.state.summaries.as_slice() else { panic!("asked at once: {:?}", rt.state.summaries) };
    assert!(asked.contains("Round two is up."), "{asked}");
    assert_eq!(asked.matches("** · ").count(), 1, "that message alone: {asked}");
    assert_eq!(shown(&rt.state), [open], "no other body is read for it");
    assert!(shows(&rt, "reader-summary-waiting"));

    rt.update(|host, _| assert!(summarized(host, FIRST, Ok("Round two is ready.".to_owned()))));
    settle(&mut rt);
    assert!(texts(&rt).contains(&"Summary of This Message".to_owned()), "{:?}", texts(&rt));
    assert!(texts(&rt).contains(&"Round two is ready.".to_owned()));
    assert!(top(&rt, "reader-summary") > top(&rt, &format!("reader-message-{}-header", open.0)), "in its card");

    // Its menu puts the summary away again; the toolbar's button sums up the whole in its place.
    from_card_menu(&mut rt, open);
    assert_eq!(rt.state.reader.summary, Summary::Idle);
    from_card_menu(&mut rt, open);
    rt.click("reader-summarize");
    settle(&mut rt);
    assert_eq!(rt.state.reader.summary, Summary::Gathering { open, of: WHOLE });
    assert_eq!(shown(&rt.state), conversation);
}

#[test]
fn a_message_not_yet_read_is_read_for_its_summary() {
    let (mut rt, open, conversation) = design(Offer::Ready);
    let other = conversation.iter().copied().find(|&id| id != open).unwrap();
    rt.update(|host, _| press(host, other));
    settle(&mut rt);
    assert_eq!(rt.state.reader.summary, Summary::Gathering { open, of: Summed::Message(other) });
    assert!(shown(&rt.state).contains(&other), "the app reads it");
    assert!(rt.state.summaries.is_empty());

    rt.update(|host, _| drop(host.bodies.insert(other, Some(said("Here is the first draft.")))));
    assert!(poll_now(&mut rt));
    let [asked] = rt.state.summaries.as_slice() else { panic!("asked once: {:?}", rt.state.summaries) };
    assert!(asked.contains("Here is the first draft.") && !asked.contains("Round two is up."), "{asked}");
}

#[test]
fn a_message_that_is_its_whole_conversation_has_the_toolbars_button_alone() {
    let store = fixture::demo();
    let alone = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX));
    let alone = alone.iter().copied().find(|&id| store.conversation(id).len() == 1).expect("a message on its own");
    let mut rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), alone, said("Build passed."));
    rt.state.assistant = crate::tests::offering(Offer::Ready);
    rt.invalidate();
    settle(&mut rt);
    assert!(shows(&rt, "reader-summarize"));
    rt.click(&format!("reader-message-{}-more", alone.0));
    settle(&mut rt);
    assert!(shows(&rt, "reader-menu-forward"), "its menu is open");
    assert!(!shows(&rt, "reader-menu-summarize"), "the toolbar's button sums it up");
}

#[test]
fn a_bubble_is_summed_up_from_its_menu() {
    let (mut rt, open, _) = design(Offer::Ready);
    rt.update(|host, _| host.conversation_view = ConversationView::Chat);
    settle(&mut rt);
    rt.update(|host, _| menu::open_on_message(host, open, None, PointerPress { x: 200.0, y: 120.0 }));
    settle(&mut rt);
    assert!(texts(&rt).contains(&"Summarize Message".to_owned()), "{:?}", texts(&rt));
    rt.click("reader-menu-summarize");
    settle(&mut rt);
    assert!(!rt.state.reader.is_asking(), "the menu closed");
    assert_eq!(rt.state.summaries.len(), 1);
    rt.update(|host, _| assert!(summarized(host, FIRST, Ok("Round two is ready.".to_owned()))));
    settle(&mut rt);
    assert!(texts(&rt).contains(&"Round two is ready.".to_owned()));

    rt.update(|host, _| menu::open_on_message(host, open, None, PointerPress { x: 200.0, y: 120.0 }));
    settle(&mut rt);
    assert!(texts(&rt).contains(&"Close Summary".to_owned()), "{:?}", texts(&rt));
    rt.click("reader-menu-summarize");
    settle(&mut rt);
    assert_eq!(rt.state.reader.summary, Summary::Idle);
}

#[test]
fn a_summary_shows_its_items_numbered_as_the_model_numbered_them() {
    let text = Text::parse("1. First\n2. Second");
    assert_eq!(text.blocks()[1], Block::Item { number: Some(2), text: "Second".to_owned() });
}

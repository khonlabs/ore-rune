use ore_core::selection::{self, Event};
use ore_core::{Document, MessageId, Scope, Selection, fixture};
use rune::Runtime;

use super::*;
use crate::tests::{Host, reading, settle, type_key};

/// The newest message of the demo's design conversation open, after two read ones.
fn design() -> Runtime<Host> {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    reading(store, Scope::Mailbox(fixture::WORK_INBOX), open, Document::default())
}

fn titles(section: &[(&'static str, bool)]) -> Vec<&'static str> {
    section.iter().map(|&(title, _)| title).collect()
}

/// Each section's offers, as `(title, enabled)`.
fn offered(rt: &Runtime<Host>) -> [Vec<(&'static str, bool)>; 4] {
    offers(&rt.state).map(|section| section.iter().map(|offer| (offer.title, offer.enabled)).collect())
}

#[test]
fn the_menu_bar_is_offered_answering_filing_marking_and_the_conversation() {
    let rt = design();
    let [answering, filing, marking, conversation] = offered(&rt);
    assert_eq!(answering, [("Reply", true), ("Reply All", true), ("Forward", true)]);
    assert_eq!(
        titles(&filing),
        ["Archive", "Move to Junk", "Move to Trash", "Move to Inbox", "Move to…", "Label as…", "Snooze…", "Mute"]
    );
    assert_eq!(
        titles(&marking),
        ["Mark as Read", "Mark as Unread", "Flag", "Mark as Important", "Mark as Not Important"]
    );
    assert_eq!(
        conversation,
        [
            ("Expand All", true),
            ("Collapse All", false),
            ("Summarize Conversation", false),
            ("Translate Conversation", false),
            ("Print All…", true)
        ],
        "the earlier two are read: closed; no provider is chosen to sum it up or translate it",
    );
}

#[test]
fn each_offer_runs_what_its_key_does_and_follows_what_it_did() {
    let mut rt = design();
    let mut acted = false;
    rt.update(|host, tx| acted = act(host, Act::ExpandAll, tx));
    settle(&mut rt);
    assert!(acted);
    assert_eq!(offered(&rt)[3][..2], [("Expand All", false), ("Collapse All", true)]);
    assert!(type_key(&mut rt, ':'), "the key does the same");
    assert_eq!(offered(&rt)[3][..2], [("Expand All", true), ("Collapse All", false)]);

    rt.update(|host, tx| acted = act(host, Act::Answer(Answer::ReplyAll), tx));
    assert!(acted);
    assert_eq!(rt.state.answers.len(), 1);
}

#[test]
fn a_draft_open_is_gone_on_with_rather_than_answered() {
    let store = fixture::demo();
    let draft = store.messages_in(Scope::Mailbox(fixture::PERSONAL_DRAFTS))[0];
    let rt = reading(store, Scope::Mailbox(fixture::PERSONAL_DRAFTS), draft, Document::default());
    assert!(offered(&rt)[0].iter().all(|&(_, enabled)| !enabled));
}

#[test]
fn with_nothing_chosen_nothing_is_on() {
    let mut rt = design();
    rt.update(|host, _| host.selection = Selection::None);
    for section in offered(&rt) {
        assert!(section.iter().all(|&(_, enabled)| !enabled), "{section:?}");
    }
}

#[test]
fn with_several_chosen_answering_and_the_conversation_are_off_and_filing_on() {
    let mut rt = design();
    let rows: Vec<MessageId> = rt.state.store.messages_in(Scope::Mailbox(fixture::WORK_INBOX)).into_owned();
    rt.update(|host, _| {
        let effect = selection::step(&mut host.selection, Event::ExtendTo(rows[1]), &rows.clone().into());
        assert_eq!(effect, selection::Effect::Left);
    });
    assert_eq!(rt.state.selection.len(), 2);
    let [answering, filing, _, folding] = offered(&rt);
    assert!(answering.iter().chain(&folding).all(|&(_, enabled)| !enabled));
    assert!(filing.iter().all(|&(_, enabled)| enabled));
}

#[test]
fn summarize_conversation_is_offered_once_a_provider_is_chosen() {
    let mut rt = design();
    rt.state.assistant = crate::tests::offering(ore_ai::Offer::Unready);
    assert_eq!(offered(&rt)[3][2], ("Summarize Conversation", true));
    let mut acted = false;
    rt.update(|host, tx| acted = act(host, Act::Summarize, tx));
    assert!(acted);
    assert_eq!(rt.state.set_up, 1, "sent to finish setting it up");

    rt.state.assistant = crate::tests::offering(ore_ai::Offer::Ready);
    rt.update(|host, tx| acted = act(host, Act::Summarize, tx));
    assert!(acted);
    assert!(
        !summary::gathering(&rt.state, rt.state.selection.open().unwrap()).is_empty() || !rt.state.summaries.is_empty()
    );
}

#[test]
fn translate_conversation_is_offered_while_some_of_it_isnt_in_the_persons_language() {
    let mut rt = design();
    rt.state.assistant = crate::tests::offering(ore_ai::Offer::Ready);
    assert_eq!(offered(&rt)[3][3], ("Translate Conversation", true), "Ploy writes in Thai, the person reads English");
    let mut acted = false;
    rt.update(|host, tx| acted = act(host, Act::Translate, tx));
    assert!(acted);
    assert_eq!(offered(&rt)[3][3], ("Translate Conversation", false), "on its way");
    assert!(!rt.state.translating.is_empty());

    rt.state.assistant.apply(ore_ai::Change::Language(Some(ore_ai::Language::Thai)));
    assert_eq!(offered(&rt)[3][3], ("Translate Conversation", false), "all of it in the language they read");
}

use ore_core::chat::ConversationView;
use ore_core::document::{Block, Text};
use ore_core::{Document, MessageId, Scope, Selection, fixture};
use rune::Runtime;
use rune::clipboard::MemoryClipboard;

use super::*;
use crate::shown;
use crate::tests::{Host, reading, settle};

const A: MessageId = MessageId(1);
const B: MessageId = MessageId(2);

#[test]
fn a_transcript_waits_for_its_bodies_then_copies_once() {
    let mut state = Transcript::Idle;
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: true }), Effect::None, "nothing asked");
    assert_eq!(step(&mut state, Event::Asked(A)), Effect::None);
    assert_eq!(state, Transcript::Gathering(A));
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: false }), Effect::None);
    assert_eq!(state, Transcript::Gathering(A), "still on their way");
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: true }), Effect::Copy(A));
    assert_eq!(state, Transcript::Idle);
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: true }), Effect::None, "once");
}

#[test]
fn a_transcript_is_dropped_when_another_message_opens() {
    for open in [Some(B), None] {
        let mut state = Transcript::Gathering(A);
        assert_eq!(step(&mut state, Event::Looked { open, settled: true }), Effect::None);
        assert_eq!(state, Transcript::Idle);
    }
    let mut state = Transcript::Gathering(A);
    step(&mut state, Event::Asked(B));
    assert_eq!(state, Transcript::Gathering(B), "asked again, for the one open now");
}

/// The demo's conversation about the Reader's design, its newest message open, copying to a
/// clipboard of its own. Only the open message's body has come.
fn design() -> (Runtime<Host>, MessageId, Vec<MessageId>, MemoryClipboard) {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let conversation = store.conversation(open);
    let mut rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), open, said("Round two is up."));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    (rt, open, conversation, clipboard)
}

/// A body saying `fresh` over a quote of what came before.
fn said(fresh: &str) -> Document {
    Document::new(
        vec![
            Block::Paragraph(Text::plain(fresh)),
            Block::Paragraph(Text::plain("On Fri, 4 Dec 2026 at 09:00, Nok Chaiyo wrote:")),
            Block::Quote(vec![Block::Paragraph(Text::plain("What came before."))]),
        ],
        Vec::new(),
    )
}

fn poll_now(rt: &mut Runtime<Host>) -> bool {
    let mut changed = false;
    rt.update(|host, tx| changed = poll(host, tx));
    settle(rt);
    changed
}

#[test]
fn copy_as_markdown_gathers_every_body_then_copies_the_transcript() {
    let (mut rt, open, conversation, clipboard) = design();
    rt.click("reader-copy-markdown");
    settle(&mut rt);
    assert!(clipboard.text().is_none(), "two bodies are on their way");
    assert_eq!(shown(&rt.state), conversation, "so the app reads them all");
    assert!(!poll_now(&mut rt), "nothing came yet");

    rt.update(|host, _| {
        host.bodies.insert(conversation[0], Some(said("Here is the first draft.")));
        host.bodies.insert(conversation[1], None);
    });
    assert!(poll_now(&mut rt), "the button stops waiting");
    let copied = clipboard.text().expect("copied").to_string();
    let subject = rt.state.store.message(conversation[0]).unwrap().display_subject().to_owned();
    assert!(copied.starts_with(&format!("# {subject}\n")), "the conversation's first subject: {copied}");
    assert!(copied.contains("Here is the first draft."));
    assert!(copied.contains("Round two is up."));
    assert!(!copied.contains("What came before."), "no history");
    let preview = rt.state.store.message(conversation[1]).unwrap().preview.clone();
    assert!(copied.contains(&preview), "a body not to be had stands in by its preview");
    assert!(copied.find("Here is the first draft.") < copied.find("Round two is up."), "oldest first");
    assert_eq!(shown(&rt.state), [open], "back to what the thread shows");
}

#[test]
fn copy_as_markdown_copies_at_once_when_every_body_is_here_in_either_view() {
    for view in ConversationView::ALL {
        let (mut rt, _, conversation, clipboard) = design();
        rt.update(|host, _| {
            host.conversation_view = view;
            for &id in &conversation {
                host.bodies.entry(id).or_insert_with(|| Some(said("Said.")));
            }
        });
        settle(&mut rt);
        rt.click("reader-copy-markdown");
        settle(&mut rt);
        assert!(clipboard.text().is_some_and(|text| text.contains("Round two is up.")), "{view:?}");
    }
}

#[test]
fn a_transcript_still_gathering_is_dropped_when_another_message_opens() {
    let (mut rt, open, _, clipboard) = design();
    rt.click("reader-copy-markdown");
    settle(&mut rt);
    let other = rt.state.store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[1];
    rt.update(|host, _| {
        host.reader.open(crate::Arrival::InPlace);
        host.selection = Selection::One(other);
        host.bodies.clear();
    });
    assert!(!poll_now(&mut rt));
    assert!(clipboard.text().is_none());
    assert!(!gathering(&rt.state, open));
}

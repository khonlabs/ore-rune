use ore_core::chat::ConversationView;
use ore_core::document::{Block, Text};
use ore_core::{Document, MessageId, Scope, Selection, fixture};
use rune::Runtime;
use rune::clipboard::MemoryClipboard;

use super::*;
use crate::shown;
use crate::tests::{Host, reading, settle};
use crate::toolbar::tests::pick_from_more;

const A: MessageId = MessageId(1);
const B: MessageId = MessageId(2);

#[test]
fn a_transcript_waits_for_its_bodies_then_copies_once() {
    let mut state = Transcript::Idle;
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: true }), Effect::None, "nothing asked");
    assert_eq!(step(&mut state, Event::Asked(A, Wanted::Copy)), Effect::None);
    assert_eq!(state, Transcript::Gathering { open: A, wanted: Wanted::Copy });
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: false }), Effect::None);
    assert_eq!(state, Transcript::Gathering { open: A, wanted: Wanted::Copy }, "still on their way");
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: true }), Effect::Copy(A));
    assert_eq!(state, Transcript::Idle);
    assert_eq!(step(&mut state, Event::Looked { open: Some(A), settled: true }), Effect::None, "once");
}

#[test]
fn a_transcript_is_dropped_when_another_message_opens() {
    for open in [Some(B), None] {
        let mut state = Transcript::Gathering { open: A, wanted: Wanted::Copy };
        assert_eq!(step(&mut state, Event::Looked { open, settled: true }), Effect::None);
        assert_eq!(state, Transcript::Idle);
    }
    let mut state = Transcript::Gathering { open: A, wanted: Wanted::Copy };
    step(&mut state, Event::Asked(B, Wanted::Copy));
    assert_eq!(state, Transcript::Gathering { open: B, wanted: Wanted::Copy }, "asked again, for the one open now");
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
    pick_from_more(&mut rt, "reader-copy-markdown");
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
        pick_from_more(&mut rt, "reader-copy-markdown");
        assert!(clipboard.text().is_some_and(|text| text.contains("Round two is up.")), "{view:?}");
    }
}

#[test]
fn a_transcript_still_gathering_is_dropped_when_another_message_opens() {
    let (mut rt, open, _, clipboard) = design();
    pick_from_more(&mut rt, "reader-copy-markdown");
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

#[test]
fn print_all_gathers_every_body_then_prints_the_conversation_once() {
    let (mut rt, open, conversation, clipboard) = design();
    pick_from_more(&mut rt, "reader-print");
    assert!(rt.state.printed.is_empty(), "two bodies are on their way");
    assert!(gathering(&rt.state, open), "More shows a loader in its place meanwhile");
    assert_eq!(shown(&rt.state), conversation, "so the app reads them all");

    rt.update(|host, _| {
        host.bodies.insert(conversation[0], Some(said("Here is the first draft.")));
        host.bodies.insert(conversation[1], None);
    });
    assert!(poll_now(&mut rt));
    assert_eq!(rt.state.printed, std::slice::from_ref(&conversation), "oldest first");
    assert!(clipboard.text().is_none(), "printed, not copied");
    assert!(!poll_now(&mut rt), "once");
    assert_eq!(shown(&rt.state), [open]);
}

#[test]
fn command_p_prints_the_open_conversation_at_once_when_every_body_is_here() {
    let (mut rt, _, conversation, _) = design();
    rt.update(|host, _| {
        for &id in &conversation {
            host.bodies.entry(id).or_insert_with(|| Some(said("Said.")));
        }
    });
    settle(&mut rt);
    let mut acted = false;
    rt.update(|host, tx| acted = crate::act(host, crate::Act::Print, tx));
    assert!(acted);
    assert_eq!(rt.state.printed, [conversation]);
}

use ore_core::document::{Block, Cell, Table, Text};
use ore_core::{Action, Document, MailIntent, MessageId, NewMessage, Scope, Selection, fixture};
use rune::Runtime;

use super::*;
use crate::shown;
use crate::tests::{Host, mark_read, open_anew, reading, settle, texts, type_key};
use crate::toolbar::tests::pick_from_more;

/// The newest message of the design conversation open: Ploy's second answer, unread, after her
/// first message and Nok's reply, both read.
fn design() -> (Runtime<Host>, MessageId, [MessageId; 2]) {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let conversation = store.conversation(open);
    assert_eq!(conversation.len(), 3, "the demo's design conversation has three messages");
    assert_eq!(conversation[2], open, "oldest first, the open one newest");
    let earlier = [conversation[0], conversation[1]];
    (reading(store, Scope::Mailbox(fixture::WORK_INBOX), open, Document::default()), open, earlier)
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn turn_key(message: MessageId) -> String {
    format!("reader-message-{}-turn", message.0)
}

fn expanded(rt: &Runtime<Host>, key: &str) -> Option<bool> {
    rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key)).and_then(|element| element.expanded)
}

#[test]
fn the_open_message_shows_in_full_and_read_ones_before_it_as_a_line() {
    let (rt, open, earlier) = design();
    assert_eq!(shown(&rt.state), [open]);
    assert!(rt.find(&turn_key(open)).is_none(), "the open message always shows: nothing closes it");
    for message in earlier {
        assert_eq!(expanded(&rt, &turn_key(message)), Some(false));
        assert!(rt.find(&format!("reader-message-{}-header", message.0)).is_some());
    }
    let shown = texts(&rt);
    assert!(shown.iter().any(|text| text.starts_with("สวัสดีค่ะ แนบร่างหน้า Reader")), "a closed one shows how it starts");
    assert!(shown.iter().any(|text| text == "3 messages"));
}

#[test]
fn a_draft_being_written_shows_where_it_is_written_and_here_only_when_it_is_open() {
    let (mut rt, open, [first, reply]) = design();
    let shows = |rt: &Runtime<Host>, message: MessageId| rt.find(&format!("reader-message-{}", message.0)).is_some();
    for place in [WrittenIn::Reader, WrittenIn::Elsewhere] {
        rt.update(|host, _| host.written = [(reply, place)].into());
        settle(&mut rt);
        assert!(!shows(&rt, reply) && shows(&rt, first) && shows(&rt, open), "{place:?}");
        assert!(texts(&rt).iter().any(|text| text == "2 messages"), "nor is it counted: {:?}", texts(&rt));
        rt.update(|host, _| host.conversation_view = ConversationView::Chat);
        settle(&mut rt);
        assert!(!crate::chat::rows(&rt.state, open).iter().any(|row| row.message() == Some(reply)), "{place:?}, chat");
        rt.update(|host, _| host.conversation_view = ConversationView::Thread);
        settle(&mut rt);
    }
    assert_eq!(messages(&rt.state, open), [first, open], "nor printed, copied or summed up half written");

    rt.update(|host, _| host.written = [(open, WrittenIn::Elsewhere)].into());
    settle(&mut rt);
    assert!(shows(&rt, open), "written in the corner, the draft the person opened still shows");
    rt.update(|host, _| host.written = [(open, WrittenIn::Reader)].into());
    settle(&mut rt);
    assert!(!shows(&rt, open), "written right here, it shows there alone");
}

#[test]
fn an_unread_message_starts_open_until_it_is_closed() {
    let (mut rt, open, [first, _]) = design();
    mark_read(&mut rt, first, false);
    open_anew(&mut rt);
    assert_eq!(shown(&rt.state), [first, open]);
    assert_eq!(expanded(&rt, &turn_key(first)), Some(true));

    click(&mut rt, &turn_key(first));
    assert_eq!(shown(&rt.state), [open]);
    assert!(rt.find(&format!("reader-message-{}-unread", first.0)).is_some(), "closed, it still says it is unread");
}

#[test]
fn marked_read_or_unread_as_the_person_reads_nothing_folds_or_opens_up() {
    let (mut rt, open, [first, reply]) = design();
    mark_read(&mut rt, first, false);
    open_anew(&mut rt);
    mark_read(&mut rt, first, true);
    assert_eq!(shown(&rt.state), [first, open], "read by being opened, or on their phone, it stays as they read it");
    for message in [first, reply, open] {
        mark_read(&mut rt, message, false);
    }
    assert_eq!(shown(&rt.state), [first, open], "marked unread to come back to, no more of it opens up");
}

#[test]
fn pressing_a_header_or_its_chevron_opens_the_message_up_and_closes_it_again() {
    let (mut rt, open, [first, reply]) = design();
    click(&mut rt, &format!("reader-message-{}-header", first.0));
    assert_eq!(shown(&rt.state), [first, open]);
    assert_eq!(expanded(&rt, &turn_key(first)), Some(true));

    click(&mut rt, &turn_key(first));
    assert_eq!(shown(&rt.state), [open], "the chevron turns it once, not once more for the header under it");

    click(&mut rt, &turn_key(reply));
    assert_eq!(shown(&rt.state), [reply, open]);
}

#[test]
fn expand_all_and_collapse_all_turn_every_message_but_the_open_one() {
    let (mut rt, open, [first, reply]) = design();
    pick_from_more(&mut rt, "reader-expand-all");
    assert_eq!(shown(&rt.state), [first, reply, open]);
    rt.click("reader-more");
    settle(&mut rt);
    assert!(rt.find("reader-expand-all").is_none(), "with nothing closed, More closes them instead");
    rt.update(|host, _| host.reader.stop_asking());
    settle(&mut rt);

    pick_from_more(&mut rt, "reader-collapse-all");
    assert_eq!(shown(&rt.state), [open], "the open message stays in full");
}

#[test]
fn semicolon_opens_up_the_whole_conversation_and_colon_closes_it() {
    let (mut rt, open, [first, reply]) = design();
    let mut press = |key: char| (type_key(&mut rt, key), shown(&rt.state));
    assert_eq!(press(';'), (true, vec![first, reply, open]));
    assert!(!press(';').0, "nothing left to open up");
    assert_eq!(press(':'), (true, vec![open]));
    assert!(!press(':').0);
}

#[test]
fn the_header_shows_the_face_of_each_person_in_the_conversation_once_before_its_count() {
    let (rt, open, _) = design();
    let store = &rt.state.store;
    let mut wrote: Vec<&str> = Vec::new();
    for message in store.conversation(open).iter().filter_map(|&id| store.message(id)) {
        if !wrote.iter().any(|email| same_email(email, &message.from.email)) {
            wrote.push(&message.from.email);
        }
    }
    assert_eq!(wrote.len(), 2, "Ploy wrote twice, and Nok once");

    let element = |key: &str| rt.elements().into_iter().find(|element| element.key.as_deref() == Some(key));
    let people = element("reader-people").expect("the people of the conversation");
    let faces: Vec<_> =
        rt.elements().into_iter().filter(|e| e.path.starts_with(&format!("{}/", people.path))).collect();
    let discs =
        faces.iter().filter(|face| face.rect[2] == face::SMALL && face.rect[3] == face::SMALL && face.radius > 0.0);
    assert_eq!(discs.count(), wrote.len(), "a face each, however often they wrote");

    let count = element("reader-count").expect("how many messages");
    assert!(people.rect[0] + people.rect[2] <= count.rect[0], "before the count: {:?} {:?}", people.rect, count.rect);
    let subject = element("reader-subject").expect("the subject");
    assert!(people.rect[1] >= subject.rect[1] + subject.rect[3], "under the subject");
}

#[test]
fn a_message_alone_has_no_count_and_nothing_to_open_up() {
    let store = fixture::demo();
    let alone = store
        .messages_in(Scope::AllInboxes)
        .iter()
        .copied()
        .find(|&id| store.conversation(id).len() == 1)
        .expect("the demo has a message on its own");
    let mut rt = reading(store, Scope::AllInboxes, alone, Document::default());
    assert!(rt.find("reader-count").is_none());
    assert!(rt.find("reader-expand-all").is_none());
    let mut done = true;
    rt.update(|host, _| done = expand_all(host, true));
    assert!(!done);
}

#[test]
fn another_message_opens_as_its_conversation_starts() {
    let (mut rt, open, [first, _]) = design();
    pick_from_more(&mut rt, "reader-expand-all");
    assert_eq!(shown(&rt.state).len(), 3);

    // The app's way to another message, and back.
    let other = rt.state.store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[1];
    for to in [other, open] {
        rt.update(|host, _| {
            host.reader.leave();
            host.selection = Selection::One(to);
        });
        settle(&mut rt);
    }
    assert_eq!(shown(&rt.state), [open], "what was opened up is forgotten");
    assert_eq!(expanded(&rt, &turn_key(first)), Some(false));
}

#[test]
fn each_message_opens_at_the_top_of_its_page() {
    let (mut rt, open, _) = design();
    let other = rt.state.store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[1];
    let long = Document::new(
        (0..60).map(|i| Block::Paragraph(Text::plain(format!("Paragraph {i} of a long message.")))).collect(),
        Vec::new(),
    );
    rt.update(|host, _| {
        host.bodies.insert(open, Some(long.clone()));
        host.bodies.insert(other, Some(long));
    });
    settle(&mut rt);
    let top = |rt: &Runtime<Host>| rt.presented("reader-subject").map(|([_, y, _, _], _)| y).unwrap();
    let at_top = top(&rt);

    let ([x, y, w, h], _) = rt.presented(&page_key(open)).unwrap();
    rt.wheel(x + w / 2.0, y + h / 2.0, -600.0);
    settle(&mut rt);
    assert!(top(&rt) < at_top - 100.0, "scrolled down the long message");

    rt.update(|host, _| {
        host.reader.leave();
        host.selection = Selection::One(other);
    });
    settle(&mut rt);
    assert_eq!(top(&rt), at_top, "the next message opens at its top");
}

#[test]
fn the_wheel_over_a_message_scrolls_the_whole_conversation() {
    let (mut rt, open, _) = design();
    let columns = (0..80).map(|n| Cell::new(vec![Block::Paragraph(Text::plain(format!("Column{n}")))]));
    let wide = Block::Table(Table { rows: vec![columns.collect()], ..Table::default() });
    let paragraphs = (0..60).map(|i| Block::Paragraph(Text::plain(format!("Paragraph {i} of a long message."))));
    let blocks = std::iter::once(wide).chain(paragraphs).collect();
    rt.update(|host, _| {
        host.bodies.insert(open, Some(Document::new(blocks, Vec::new())));
    });
    settle(&mut rt);
    let first = |rt: &Runtime<Host>| {
        let shown = rt.elements().into_iter().find(|element| element.text.as_deref() == Some("Column0"));
        shown.expect("the table is shown").rect
    };
    let ([page_x, _, page_w, _], _) = rt.presented(&page_key(open)).unwrap();
    let [cell_x, cell_y, _, cell_h] = first(&rt);
    let over_the_table = (page_x + page_w / 2.0, cell_y + cell_h / 2.0);

    rt.wheel_xy(over_the_table.0, over_the_table.1, -300.0, 0.0);
    settle(&mut rt);
    assert!(first(&rt)[0] < cell_x - 100.0, "sideways, a page wider than the pane moves along");
    assert_eq!(first(&rt)[1], cell_y, "and the conversation stays put");

    rt.wheel(over_the_table.0, over_the_table.1, -300.0);
    settle(&mut rt);
    assert!(first(&rt)[1] < cell_y - 100.0, "up and down, the whole conversation scrolls");
}

#[test]
fn a_message_gone_from_the_store_while_open_says_so() {
    let (mut rt, open, _) = design();
    rt.update(|host, _| {
        for action in [Action::Trash, Action::DeleteForever] {
            host.store.apply(&MailIntent::one(action, open), fixture::DAY0).unwrap();
        }
    });
    settle(&mut rt);
    let shown = texts(&rt);
    assert!(shown.iter().any(|text| text == "Message unavailable"), "{shown:?}");
    assert!(rt.find("reader-subject").is_none());
    assert!(rt.find("reader-archive").is_none(), "nothing to act on");
}

#[test]
fn the_subject_carries_the_open_messages_flag() {
    let (mut rt, open, _) = design();
    assert!(rt.find("reader-flagged").is_none());
    rt.update(|host, _| {
        host.store.apply(&MailIntent::one(Action::Flag(true), open), fixture::DAY0).unwrap();
    });
    settle(&mut rt);
    assert!(rt.find("reader-flagged").is_some());
}

#[test]
fn a_reply_that_came_back_through_a_list_shows_once() {
    let mut store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let reply = store.message(store.conversation(open)[1]).unwrap().clone();
    let again = store
        .ingest(NewMessage {
            account: reply.account,
            mailboxes: vec![fixture::WORK_INBOX],
            from: reply.from,
            to: reply.to,
            cc: reply.cc,
            bcc: Vec::new().into(),
            reply_to: reply.reply_to,
            subject: reply.subject,
            preview: reply.preview,
            received: reply.received + jiff::SignedDuration::from_secs(2),
            flags: reply.flags,
            message_id: reply.message_id,
            in_reply_to: reply.in_reply_to,
            references: reply.references,
            thread_hint: reply.thread_hint,
            size: None,
            list_id: Some("Design <design.ore.example>".into()),
            attachments: reply.attachments,
            category: reply.category,
        })
        .unwrap();
    assert!(store.is_in_conversation(again, open), "the list's copy is of the conversation");

    let rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), open, Document::default());
    assert!(rt.find(&format!("reader-message-{}-header", reply.id.0)).is_some(), "the reply as Nok wrote it");
    assert!(rt.find(&format!("reader-message-{}-header", again.0)).is_none(), "and not again as the list passed it on");
    assert!(texts(&rt).iter().any(|text| text == "3 messages"));
}

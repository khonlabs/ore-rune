use jiff::SignedDuration;
use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::document::{Block, Href, LinkSpan, Text};
use ore_core::{Address, Answer, Attachment, Document, MailStore, MessageId, NewMessage, Scope, fixture};
use rune::{Key, KeyEvent, Mods, PointerPress, Runtime};

use super::*;
use crate::tests::{Host, mark_read, open_anew, reading, rect, settle, tab_to, texts};
use crate::{bubble, menu, shown as reading_now};

/// The demo's conversation about the Reader's design, its newest message open as a chat, each
/// message saying `Message <n>`, oldest first, over a quote of the one before.
fn design() -> (Runtime<Host>, MessageId, Vec<MessageId>) {
    let store = fixture::demo();
    let open = store.messages_in(Scope::Mailbox(fixture::WORK_INBOX))[0];
    let conversation = store.conversation(open);
    let mut rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), open, Document::default());
    rt.update(|host, _| {
        host.conversation_view = ConversationView::Chat;
        for (n, &id) in conversation.iter().enumerate() {
            host.bodies.insert(id, Some(said(&format!("Message {n}"), "Earlier, someone wrote this.")));
        }
    });
    settle(&mut rt);
    (rt, open, conversation)
}

/// A body: `fresh`, then the history it quotes, `quoted`, under the usual line.
fn said(fresh: &str, quoted: &str) -> Document {
    Document::new(
        vec![
            Block::Paragraph(Text::plain(fresh)),
            Block::Paragraph(Text::plain("On Fri, 4 Dec 2026 at 09:00, Ploy Srisuk wrote:")),
            Block::quote(vec![Block::Paragraph(Text::plain(quoted))]),
        ],
        Vec::new(),
    )
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    assert!(rt.find(key).is_some(), "{key} is shown");
    rt.click(key);
    settle(rt);
}

/// Presses the toolbar's button that reads the conversation as `view`.
fn switch(rt: &mut Runtime<Host>, view: ConversationView) {
    let key = format!("reader-view-{}", view.name());
    assert!(rt.find(&key).is_some(), "the toolbar's {key} shows");
    rt.click(&key);
    settle(rt);
}

fn balloon(message: MessageId) -> String {
    format!("{}-balloon", bubble::key(message))
}

fn focused(rt: &Runtime<Host>) -> Option<String> {
    rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn key(rt: &mut Runtime<Host>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    settle(rt);
}

/// Adds `count` more messages to the Reader conversation, a minute apart from `start` minutes
/// after the demo's day, alternately from Ploy and from the person.
fn add_many(store: &mut MailStore, start: i64, count: i64) -> Vec<MessageId> {
    (0..count)
        .map(|n| {
            let from = if n % 2 == 0 {
                Address::new("Ploy Srisuk", "ploy@ore.example")
            } else {
                Address::new("Nok Chaiyo", "nok@ore.example")
            };
            let message = NewMessage {
                account: fixture::WORK,
                mailboxes: vec![fixture::WORK_INBOX],
                from: from.into(),
                subject: "Re: ร่างดีไซน์หน้า Reader รอบสอง".to_owned(),
                received: fixture::DAY0 + SignedDuration::from_mins(start + n),
                message_id: Some(format!("many-{n}@ore.example").into()),
                thread_hint: Some("gm-reader".into()),
                size: None,
                ..NewMessage::default()
            };
            store.ingest(message).unwrap()
        })
        .collect()
}

#[test]
fn the_switch_reads_the_conversation_as_a_chat_and_as_a_thread_again() {
    let (mut rt, open, conversation) = design();
    rt.update(|host, _| host.conversation_view = ConversationView::Thread);
    settle(&mut rt);
    assert!(rt.find("reader-conversation").is_some());
    assert!(rt.find("reader-chat").is_none());

    switch(&mut rt, ConversationView::Chat);
    assert_eq!(rt.state.conversation_view, ConversationView::Chat, "the host keeps the choice");
    assert!(rt.find("reader-conversation").is_none());
    for &message in &conversation {
        assert!(rt.find(&bubble::key(message)).is_some(), "every message is a bubble");
    }
    assert!(rt.find("reader-count").is_some_and(|_| texts(&rt).iter().any(|text| text == "3 messages")));

    switch(&mut rt, ConversationView::Thread);
    assert_eq!(rt.state.conversation_view, ConversationView::Thread);
    assert!(rt.find("reader-conversation").is_some());
    assert!(rt.find(&bubble::key(open)).is_none());
}

#[test]
fn a_bubble_says_what_its_sender_wrote_without_the_history_it_quotes() {
    let (rt, _, _) = design();
    let shown = texts(&rt);
    for n in 0..3 {
        assert!(shown.iter().any(|text| text == &format!("Message {n}")), "message {n}");
    }
    assert!(!shown.iter().any(|text| text.contains("Earlier, someone wrote")), "the quote is hidden");
    assert!(!shown.iter().any(|text| text.ends_with("wrote:")), "and the line over it");
}

#[test]
fn a_dot_marks_what_was_new_as_the_person_opened_the_chat_and_what_they_marked_unread() {
    let (mut rt, _, conversation) = design();
    let dots = |rt: &Runtime<Host>| -> Vec<Option<String>> {
        let dot = |id: &MessageId| {
            let key = format!("reader-bubble-{}-unread", id.0);
            rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&key))?.label
        };
        conversation.iter().map(dot).collect()
    };
    let says = |dots: [Option<&str>; 3]| dots.map(|dot| dot.map(str::to_owned)).to_vec();
    for (at, &message) in conversation.iter().enumerate() {
        mark_read(&mut rt, message, at < 2);
    }
    open_anew(&mut rt);
    assert_eq!(dots(&rt), says([None, None, Some("Unread")]));
    mark_read(&mut rt, conversation[2], true);
    assert_eq!(dots(&rt), says([None, None, Some("New")]), "read by being opened, it still says it was new");
    mark_read(&mut rt, conversation[0], false);
    assert_eq!(dots(&rt), says([Some("Unread"), None, Some("New")]));
}

#[test]
fn the_persons_own_bubbles_sit_on_the_right_and_everyone_elses_on_the_left() {
    let (rt, _, conversation) = design();
    let [first, answer, second] = conversation[..] else { panic!("three messages") };
    let [x_first, _, w_first, _] = rect(&rt, &balloon(first));
    let [x_answer, _, w_answer, _] = rect(&rt, &balloon(answer));
    let [x_second, _, _, _] = rect(&rt, &balloon(second));
    assert!(x_answer > x_first, "Nok's own answer is further right");
    assert!(x_answer + w_answer > x_first + w_first, "and ends further right");
    assert_eq!(x_first, x_second, "Ploy's line up on the left");
    assert!(rt.find(&format!("{}-sender", bubble::key(first))).is_some(), "each leads a run here");
}

#[test]
fn newest_first_puts_the_latest_at_the_top_and_oldest_first_at_the_bottom() {
    let (mut rt, open, conversation) = design();
    let first = conversation[0];
    let top = |rt: &Runtime<Host>, message| rect(rt, &balloon(message))[1];
    assert!(top(&rt, open) < top(&rt, first), "newest first, as the person starts");

    rt.update(|host, _| host.chat_order = ChatOrder::OldestFirst);
    settle(&mut rt);
    assert!(top(&rt, open) > top(&rt, first));
}

#[test]
fn days_head_the_bubbles_sent_on_them() {
    let (rt, _, _) = design();
    let days: Vec<String> =
        rt.elements().into_iter().filter_map(|e| e.key.filter(|key| key.starts_with("reader-day-"))).collect();
    assert!(!days.is_empty(), "a day heads them");
    let heading = rt.elements().into_iter().find(|e| e.key.as_deref() == Some(days[0].as_str())).unwrap();
    assert_eq!(heading.role, "heading");
}

#[test]
fn a_bubble_opens_whole_by_its_chevron_or_return_and_brief_again() {
    let (mut rt, open, _) = design();
    let turn = format!("{}-turn", bubble::key(open));
    let expanded =
        |rt: &Runtime<Host>| rt.elements().into_iter().find(|e| e.key.as_deref() == Some(turn.as_str()))?.expanded;
    assert_eq!(expanded(&rt), Some(false));

    let reply = format!("reader-message-{}-reply", open.0);
    assert!(rt.find(&reply).is_none());
    click(&mut rt, &turn);
    assert_eq!(expanded(&rt), Some(true));
    assert!(rt.find(&reply).is_some(), "whole, the buttons that answer it show");
    assert!(texts(&rt).iter().any(|text| text == "Nok Chaiyo <nok@ore.example>"), "and who it went to");
    assert!(!texts(&rt).iter().any(|text| text == "Earlier, someone wrote this."), "the history stays trimmed");

    rt.update(|_, tx| tx.focus(bubble::key(open), true));
    settle(&mut rt);
    key(&mut rt, Key::Enter);
    assert_eq!(expanded(&rt), Some(false), "Return turns it back");
    assert!(rt.find(&reply).is_none());

    click(&mut rt, &format!("{}-sender", bubble::key(open)));
    assert_eq!(expanded(&rt), Some(true), "so does its sender's name");
}

#[test]
fn return_on_a_link_within_a_bubble_follows_it_and_leaves_the_bubble_as_it_is() {
    let (mut rt, open, _) = design();
    let to = "https://x.example/agenda";
    let href = Href::parse(to).unwrap();
    let link = LinkSpan { range: 0..10, href: href.clone() };
    let linked = Block::Paragraph(Text::new("The agenda".to_owned(), Vec::new(), vec![link]));
    rt.update(|host, _| {
        host.bodies.insert(open, Some(Document::new(vec![linked], Vec::new())));
    });
    settle(&mut rt);
    let whole = format!("reader-message-{}-reply", open.0);
    tab_to(&mut rt, to);
    key(&mut rt, Key::Enter);
    assert_eq!(rt.state.opened, [href]);
    assert!(rt.find(&whole).is_none(), "the bubble stays brief");
}

#[test]
fn a_bubbles_three_dots_show_the_history_it_quotes_where_it_was_and_hide_it_again() {
    let (mut rt, open, conversation) = design();
    let trimmed = |message: MessageId| format!("reader-trimmed-{}", message.0);
    for &message in &conversation {
        assert!(rt.find(&trimmed(message)).is_some(), "each bubble trims the history it quotes");
    }
    let history = |rt: &Runtime<Host>| texts(rt).iter().filter(|text| *text == "Earlier, someone wrote this.").count();
    assert_eq!(history(&rt), 0);

    click(&mut rt, &trimmed(open));
    assert_eq!(history(&rt), 1, "that bubble's alone");
    assert!(texts(&rt).iter().any(|text| text == "On Fri, 4 Dec 2026 at 09:00, Ploy Srisuk wrote:"));
    let dots = rect(&rt, &trimmed(open))[1];
    let shown = rect(&rt, &format!("{}-content", trimmed(open)))[1];
    assert!(dots < shown, "under its dots");

    click(&mut rt, &trimmed(open));
    assert_eq!(history(&rt), 0);
}

#[test]
fn a_long_bubble_shows_its_three_dots_once_all_it_says_shows() {
    let (mut rt, open, _) = design();
    let paragraph =
        |n: usize| Block::Paragraph(Text::plain(format!("Paragraph {n}: {}", "said at length. ".repeat(20))));
    let mut blocks: Vec<Block> = (0..10).map(paragraph).collect();
    blocks.extend(said("", "Earlier, someone wrote this.").blocks);
    rt.update(|host, _| {
        host.bodies.insert(open, Some(Document::new(blocks, Vec::new())));
    });
    settle(&mut rt);
    let trimmed = format!("reader-trimmed-{}", open.0);
    assert!(rt.find(&trimmed).is_none(), "brief, what it says goes on under Show More");

    click(&mut rt, &format!("{}-more", bubble::key(open)));
    assert!(rt.find(&trimmed).is_some());
}

#[test]
fn arrows_go_from_bubble_to_bubble() {
    let (mut rt, open, _) = design();
    let messages: Vec<MessageId> = rows(&rt.state, open).iter().filter_map(|row| row.message()).collect();
    assert_eq!(messages[0], open, "newest first");
    rt.update(|_, tx| tx.focus(bubble::key(open), true));
    settle(&mut rt);
    assert_eq!(focused(&rt), Some(bubble::key(open)));

    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(bubble::key(messages[1])));
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(bubble::key(messages[2])), "the last stays");
    key(&mut rt, Key::Up);
    assert_eq!(focused(&rt), Some(bubble::key(messages[1])));
}

#[test]
fn a_long_message_shows_its_start_until_the_person_asks_for_more() {
    let (mut rt, open, _) = design();
    let paragraph = |n: usize| format!("Paragraph {n}: {}", "said at some length. ".repeat(14).trim_end());
    let long = Document::new((0..10).map(|n| Block::Paragraph(Text::plain(paragraph(n)))).collect(), Vec::new());
    rt.update(|host, _| {
        host.bodies.insert(open, Some(long));
    });
    settle(&mut rt);
    let more = format!("{}-more", bubble::key(open));
    let last = paragraph(9);
    assert!(texts(&rt).contains(&paragraph(0)));
    assert!(!texts(&rt).contains(&last));

    click(&mut rt, &more);
    assert!(rt.find(&more).is_none());
    assert!(texts(&rt).contains(&last), "all of it now");
}

#[test]
fn a_message_of_files_alone_shows_them_and_one_saying_nothing_says_so() {
    let (mut rt, _, conversation) = design();
    let answer = conversation[1];
    assert!(!rt.state.store.message(answer).unwrap().has_files(), "Nok's answer came without files");
    let file = Attachment { part: "2".into(), name: "plan.pdf".into(), size: 1, ..Attachment::default() };
    let mut files = None;
    rt.update(|host, _| {
        let message = NewMessage {
            account: fixture::WORK,
            mailboxes: vec![fixture::WORK_INBOX],
            from: Address::new("Ploy Srisuk", "ploy@ore.example").into(),
            subject: "Re: ร่างดีไซน์หน้า Reader รอบสอง".to_owned(),
            received: fixture::DAY0 + SignedDuration::from_hours(30),
            message_id: Some("files@ore.example".into()),
            thread_hint: Some("gm-reader".into()),
            size: None,
            attachments: vec![file].into(),
            ..NewMessage::default()
        };
        let id = host.store.ingest(message).unwrap();
        host.bodies.insert(id, Some(Document::default()));
        host.bodies.insert(answer, Some(Document::default()));
        files = Some(id);
    });
    settle(&mut rt);
    let files = files.unwrap();
    assert!(rt.find(&format!("reader-files-{}", files.0)).is_some());
    assert!(rt.find(&format!("{}-empty", bubble::key(files))).is_none(), "its files say enough");
    assert!(rt.find(&format!("{}-empty", bubble::key(answer))).is_some());
}

#[test]
fn a_single_message_is_a_chat_of_one() {
    let store = fixture::demo();
    let alone = store
        .messages_in(Scope::AllInboxes)
        .iter()
        .copied()
        .find(|&id| store.conversation(id).len() == 1)
        .expect("the demo has a message on its own");
    let mut rt = reading(store, Scope::AllInboxes, alone, said("Just this.", "Before."));
    rt.update(|host, _| host.conversation_view = ConversationView::Chat);
    settle(&mut rt);
    assert!(rt.find(&bubble::key(alone)).is_some());
    assert!(rt.find("reader-count").is_none());
    assert!(rt.find("reader-view").is_some(), "the switch is there to go back");
    assert!(texts(&rt).iter().any(|text| text == "Just this."));
}

#[test]
fn a_bubbles_menu_answers_it_and_copies_what_it_says() {
    let (mut rt, open, conversation) = design();
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let answer = conversation[1];
    let [x, y, w, h] = rect(&rt, &balloon(answer));
    rt.secondary_down(x + w / 2.0, y + h / 2.0);
    rt.secondary_up(x + w / 2.0, y + h / 2.0);
    settle(&mut rt);
    assert_eq!(rt.state.reader.menu_messages(), [answer]);
    click(&mut rt, "reader-menu-reply");
    assert_eq!(rt.state.answers, [(answer, Answer::Reply)]);

    rt.update(|host, _| menu::open_on_message(host, open, None, PointerPress { x: 200.0, y: 200.0 }));
    settle(&mut rt);
    for key in ["reply-all", "forward", "archive", "trash", "flag"] {
        assert!(rt.find(&format!("reader-menu-{key}")).is_some(), "{key}");
    }
    click(&mut rt, "reader-menu-copy");
    assert_eq!(clipboard.text().as_deref().map(String::as_str), Some("Message 2"), "what it says itself");
    assert!(!rt.state.reader.is_asking());
}

#[test]
fn a_long_chat_builds_and_reads_only_what_is_near_the_screen() {
    let mut store = fixture::demo();
    let added = add_many(&mut store, 24 * 60, 150);
    let open = *added.last().unwrap();
    let mut rt = reading(store, Scope::Mailbox(fixture::WORK_INBOX), open, Document::default());
    rt.update(|host, _| host.conversation_view = ConversationView::Chat);
    settle(&mut rt);
    let all = rt.state.store.conversation(open).len();
    assert!(all > 150);

    let reading = reading_now(&rt.state);
    assert!(reading.contains(&open));
    assert!(reading.len() < all / 3, "{} of {all} bodies read", reading.len());
    let built = rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.ends_with("-balloon"))).count();
    assert!(built < all / 3, "{built} of {all} bubbles built");
    assert!(rt.find(&bubble::key(open)).is_some(), "the open one among them");
}

#[test]
fn leaving_the_conversation_forgets_what_was_unfolded() {
    let (mut rt, open, _) = design();
    click(&mut rt, &format!("{}-turn", bubble::key(open)));
    assert_eq!(rt.state.reader.chat.unfold(open), Some(Unfold::Whole));
    rt.update(|host, _| host.reader.leave());
    assert_eq!(rt.state.reader.chat.unfold(open), None);
}

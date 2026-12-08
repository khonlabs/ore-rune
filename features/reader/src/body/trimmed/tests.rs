use ore_core::chat::ConversationView;
use ore_core::document::{Block, Space, Text};
use ore_core::{Document, MessageId};
use rune::Runtime;

use crate::tests::{Host, runtime, settle, texts};

const INTRODUCTION: &str = "On Fri, 4 Dec 2026 at 16:49, Pimpaka Paengthit <pimpaka@ore.example> wrote:";

fn paragraph(content: &str) -> Block {
    Block::Paragraph(Text::plain(content))
}

/// An answer: what its sender wrote, then the message it answers quoted under the usual line,
/// then `sign_off` under that, where there is one.
fn answer(sign_off: Option<&str>) -> Document {
    let mut blocks = vec![
        paragraph("Thank you so much for the offer!"),
        Block::Space(Space::PARAGRAPH),
        paragraph(INTRODUCTION),
        Block::Quote(vec![paragraph("Congratulations on the internship.")]),
    ];
    if let Some(sign_off) = sign_off {
        blocks.extend([Block::Space(Space::PARAGRAPH), paragraph(sign_off)]);
    }
    Document::new(blocks, Vec::new())
}

fn pill(message: MessageId) -> String {
    format!("reader-trimmed-{}", message.0)
}

fn content(message: MessageId) -> String {
    format!("{}-content", pill(message))
}

fn shows(rt: &Runtime<Host>, words: &str) -> bool {
    texts(rt).iter().any(|text| text == words)
}

/// Where the element keyed `key`, or the text reading `words`, is drawn.
fn top(rt: &Runtime<Host>, found: impl Fn(&rune::ElementInfo) -> bool) -> f32 {
    rt.elements().into_iter().find(|e| !e.exiting && found(e)).expect("it is drawn").rect[1]
}

fn press(rt: &mut Runtime<Host>, key: &str) {
    assert!(rt.find(key).is_some(), "{key} is shown");
    rt.click(key);
    settle(rt);
}

fn expanded(rt: &Runtime<Host>, key: &str) -> Option<bool> {
    rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key))?.expanded
}

#[test]
fn a_reply_trims_what_it_quotes_behind_three_dots_that_show_it_in_place_and_hide_it_again() {
    let (mut rt, open) = runtime(answer(None));
    assert!(shows(&rt, "Thank you so much for the offer!"));
    assert!(!shows(&rt, INTRODUCTION), "the line over the quote is trimmed");
    assert!(!shows(&rt, "Congratulations on the internship."), "and the quote");
    assert_eq!(expanded(&rt, &pill(open)), Some(false));
    assert!(rt.find(&content(open)).is_none());

    press(&mut rt, &pill(open));
    assert_eq!(expanded(&rt, &pill(open)), Some(true));
    assert!(rt.find(&content(open)).is_some());
    assert!(shows(&rt, INTRODUCTION) && shows(&rt, "Congratulations on the internship."));
    let said = top(&rt, |e| e.text.as_deref() == Some("Thank you so much for the offer!"));
    let dots = top(&rt, |e| e.key.as_deref() == Some(pill(open).as_str()));
    let trimmed = top(&rt, |e| e.text.as_deref() == Some(INTRODUCTION));
    assert!(said < dots && dots < trimmed, "what it trims shows under the dots, where it was");

    press(&mut rt, &pill(open));
    assert_eq!(expanded(&rt, &pill(open)), Some(false));
    assert!(!shows(&rt, "Congratulations on the internship."), "trimmed again");
}

#[test]
fn a_sign_off_under_the_quote_stays_where_its_sender_wrote_it() {
    let (mut rt, open) = runtime(answer(Some("Thanathip")));
    let dots = |rt: &Runtime<Host>| top(rt, |e| e.key.as_deref() == Some(pill(open).as_str()));
    let sign_off = |rt: &Runtime<Host>| top(rt, |e| e.text.as_deref() == Some("Thanathip"));
    assert!(dots(&rt) < sign_off(&rt), "under the dots");

    let before = dots(&rt);
    press(&mut rt, &pill(open));
    assert_eq!(dots(&rt), before, "nothing above the dots moves");
    let quote = top(&rt, |e| e.text.as_deref() == Some("Congratulations on the internship."));
    assert!(quote < sign_off(&rt), "the quote comes between them");
}

#[test]
fn a_message_that_trims_nothing_has_no_dots() {
    let (rt, open) = runtime(Document::new(vec![paragraph("Lunch at noon?")], Vec::new()));
    assert!(rt.find(&pill(open)).is_none());
    assert!(shows(&rt, "Lunch at noon?"));
}

#[test]
fn what_the_person_showed_shows_in_either_view_until_the_reader_leaves_the_conversation() {
    let (mut rt, open) = runtime(answer(None));
    press(&mut rt, &pill(open));
    rt.update(|host, _| host.conversation_view = ConversationView::Chat);
    settle(&mut rt);
    assert_eq!(expanded(&rt, &pill(open)), Some(true), "the bubble shows it too");
    assert!(shows(&rt, "Congratulations on the internship."));

    rt.update(|host, _| host.reader.leave());
    settle(&mut rt);
    assert!(!rt.state.reader.shows_trimmed(open));
}

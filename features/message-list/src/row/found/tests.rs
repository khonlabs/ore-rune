use ore_core::density::Density;
use ore_core::{Address, Attachment, MessageId, NewMessage, Scope, fixture};
use ore_ui::format;
use rune::Runtime;

use crate::tests::{Host, texts, window};
use crate::{row, search_for};

/// The list searched for `typed`, its newest mail from Siam Cement saying `body` and carrying
/// `file`: the bodies found, and no excerpt cut yet.
fn searched(typed: &str, body: &str, file: &str) -> (Runtime<Host>, MessageId) {
    let mut rt = window(Scope::AllInboxes);
    let attachment = Attachment { part: "2".to_owned(), name: file.to_owned(), ..Attachment::default() };
    let message = NewMessage {
        account: fixture::WORK,
        mailboxes: vec![fixture::WORK_INBOX],
        from: Address::new("Siam Cement", "sales@siam.example").into(),
        subject: "Please see attached".to_owned(),
        preview: "Dear all".to_owned(),
        received: format::now(),
        attachments: vec![attachment].into(),
        ..NewMessage::default()
    };
    let id = rt.state.store.ingest(message).expect("the demo takes it");
    rt.update(|host, _| {
        host.hold(id, body);
        search_for(host, typed);
        host.answer_finds();
    });
    settle(&mut rt);
    (rt, id)
}

fn settle(rt: &mut Runtime<Host>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

/// Cuts the excerpts asked for, and lets the rows show them.
fn cut(rt: &mut Runtime<Host>) {
    rt.update(|host, _| {
        host.answer_excerpts();
    });
    settle(rt);
}

fn shows(rt: &Runtime<Host>, words: &str) -> bool {
    texts(rt).iter().any(|text| text == words)
}

/// What the row of `message` is called.
fn name(rt: &Runtime<Host>, message: MessageId) -> String {
    let row = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(&row::key(message)));
    row.and_then(|row| row.label).expect("its row is on screen")
}

#[test]
fn mail_found_by_what_its_file_is_called_shows_the_file() {
    for density in [Density::Full, Density::Compact] {
        let (mut rt, message) = searched("ใบเสนอราคา", "Dear all, see attached.", "ใบเสนอราคา 2026.pdf");
        rt.update(|host, _| host.density = density);
        settle(&mut rt);
        assert!(shows(&rt, "Dear all"), "its preview until its body is looked in");
        cut(&mut rt);
        assert!(shows(&rt, "ใบเสนอราคา 2026.pdf") && !shows(&rt, "Dear all"), "{density:?}: {:?}", texts(&rt));
        assert_eq!(name(&rt, message), "Unread, Siam Cement, Please see attached, has ใบเสนอราคา 2026.pdf");
    }
}

#[test]
fn a_file_is_not_named_for_words_the_row_shows_already() {
    let file = "Siam quotation.pdf";
    for (typed, body, shown) in [
        ("siam", "Dear all", "Dear all"),
        ("quotation", "Dear all, our quotation is attached.", "Dear all, our quotation is attached."),
        // One of its words is only in the file's name.
        ("siam quotation", "Dear all", file),
        // Asked for by the name of a file, it is the file that was found.
        ("filename:siam", "Dear all", file),
    ] {
        let (mut rt, message) = searched(typed, body, file);
        cut(&mut rt);
        assert!(shows(&rt, shown), "{typed:?} shows {shown:?}: {:?}", texts(&rt));
        assert_eq!(name(&rt, message).ends_with(", has attachments"), shown != file, "{typed:?}");
    }
}

#[test]
fn a_long_name_shows_from_a_little_before_the_words_in_it() {
    let file = "รายงานผลการดำเนินงานประจำไตรมาสที่ 3 ปี 2569 ฉบับที่ 2 (final, signed).pdf";
    let (mut rt, _) = searched("signed", "Dear all", file);
    cut(&mut rt);
    let named = texts(&rt).into_iter().find(|text| text.ends_with("signed).pdf")).expect("the file");
    assert!(named.starts_with('…') && file.ends_with(named.trim_start_matches('…')), "{named:?}");
}

use std::sync::Arc;

use jiff::Timestamp;
use ore_core::{DraftId, Enclosure};

use super::*;
use crate::message::{HeaderSummary, ParsedMessage};
use crate::part::header_boundary;

pub(super) const STAMP: Stamp =
    Stamp { date: Timestamp::constant(1_792_117_800, 0), unique: 0x0123_4567_89ab_cdef_0011_2233_4455_6677 };

pub(super) fn outgoing(to: &str) -> OutgoingMessage {
    OutgoingMessage {
        from: Address::email("me@icloud.com"),
        to: vec![Address::email(to)],
        subject: "Hi".to_owned(),
        text: "Body".to_owned(),
        ..OutgoingMessage::default()
    }
}

pub(super) fn file(name: &str, mime_type: &str, data: &[u8]) -> OutgoingAttachment {
    OutgoingAttachment { name: name.to_owned(), mime_type: mime_type.to_owned(), data: data.into() }
}

pub(super) fn sent(message: &OutgoingMessage) -> Built {
    build(message, Purpose::Transmission, STAMP)
}

pub(super) fn text(built: &Built) -> String {
    String::from_utf8(built.bytes()).unwrap_or_default()
}

/// The header block's lines, unfolded lines apart.
pub(super) fn header_lines(bytes: &[u8]) -> Vec<&str> {
    let text = std::str::from_utf8(bytes).unwrap_or_default();
    text.split("\r\n").take_while(|line| !line.is_empty()).collect()
}

/// The Content-IDs of the parts that went with `message`: its pictures, as a file goes without one.
fn pictures_sent<'m>(message: &'m ParsedMessage) -> Vec<&'m str> {
    message.body().attachments.iter().filter_map(|part| part.content_id.as_deref()).collect()
}

pub(super) fn assert_lines_within_998(bytes: &[u8]) {
    for line in bytes.split(|&b| b == b'\n') {
        assert!(line.len() <= 999, "{} octets", line.len());
    }
}

#[test]
fn round_trips_through_the_parser() {
    let message = OutgoingMessage {
        from: Address::new("ธนทิพย์", "me@icloud.com"),
        to: vec![Address::new("Doe, Jane", "jane@x.com")],
        bcc: vec![Address::email("secret@x.com")],
        subject: "สวัสดีครับ — hello".to_owned(),
        text: format!("บรรทัดแรก\nline two with trailing space \n{}", "x".repeat(120)),
        html: Some("<p>สวัสดี</p>".to_owned()),
        in_reply_to: Some("abc@x.com".to_owned()),
        references: vec!["root@x.com".to_owned(), "abc@x.com".to_owned()],
        attachments: vec![file("รายงาน.pdf", "application/pdf", &[7; 300])],
        ..OutgoingMessage::default()
    };
    let built = sent(&message);
    assert!(!text(&built).contains("secret@x.com"), "Bcc must not be in the headers");
    assert!(built.bytes().is_ascii());
    assert_lines_within_998(&built.bytes());
    assert_eq!(
        built.envelope,
        Envelope {
            from: "me@icloud.com".to_owned(),
            recipients: vec!["jane@x.com".to_owned(), "secret@x.com".to_owned()]
        }
    );

    let bytes = built.bytes();
    let parsed = ParsedMessage::parse(&bytes);
    let summary = parsed.summary();
    assert_eq!(summary.subject, message.subject);
    assert_eq!(summary.from, std::slice::from_ref(&message.from));
    assert_eq!(summary.to, message.to);
    assert_eq!(summary.date, Some(STAMP.date));
    assert_eq!(summary.message_id.as_deref(), Some(built.message_id.as_str()));
    assert_eq!(summary.in_reply_to.as_deref(), Some("abc@x.com"));
    assert_eq!(summary.references, ["root@x.com", "abc@x.com"]);
    assert_eq!(parsed.body().text.as_deref(), Some(message.text.replace('\n', "\r\n").as_str()));
    assert_eq!(parsed.body().html.as_deref(), Some("<p>สวัสดี</p>"));
    let files = parsed.attachments();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].sent_filename(), Some("รายงาน.pdf"));
    assert_eq!(files[0].decoded(), vec![7; 300]);
}

#[test]
fn one_stamp_builds_the_same_bytes() {
    let mut message = outgoing("jane@x.com");
    message.html = Some("<p>Body</p>".to_owned());
    message.attachments = vec![file("a.pdf", "application/pdf", b"x")];
    assert_eq!(sent(&message).bytes(), sent(&message).bytes());
    let built = sent(&message);
    assert_eq!(built.message_id, "0123456789abcdef0011223344556677@icloud.com");
    assert!(text(&built).contains("boundary=\"=_Ore_0123456789abcdef0011223344556677_1\""));
    assert!(text(&built).contains("boundary=\"=_Ore_0123456789abcdef0011223344556677_2\""));
    let other = build(&message, Purpose::Transmission, Stamp { unique: 1, ..STAMP });
    assert_ne!(other.message_id, built.message_id);
}

#[test]
fn file_names_keep_their_own_words() {
    for name in ["my filename.pdf", "ไฟล์ filename.pdf"] {
        let mut message = outgoing("jane@x.com");
        message.attachments = vec![file(name, "application/pdf", &[1, 2, 3])];
        let built = sent(&message);
        let bytes = built.bytes();
        let parsed = ParsedMessage::parse(&bytes);
        assert_eq!(parsed.attachments()[0].sent_filename(), Some(name));
    }
}

#[test]
fn a_text_file_says_how_its_letters_are_written() {
    let sent_type = |mime_type: &str, data: &[u8]| {
        let built =
            sent(&OutgoingMessage { attachments: vec![file("a.txt", mime_type, data)], ..outgoing("jane@x.com") });
        let head = text(&built).split("name=\"a.txt\"").next().unwrap_or_default().to_owned();
        head.rsplit("Content-Type: ").next().unwrap_or_default().trim_end().to_owned()
    };
    assert_eq!(sent_type("text/plain", "สวัสดี".as_bytes()), "text/plain; charset=utf-8;");
    assert_eq!(sent_type("text/csv", "ชื่อ,เบอร์".as_bytes()), "text/csv; charset=utf-8;");
    assert_eq!(sent_type("text/plain", b"plain"), "text/plain;", "ASCII is what a text is without a word on it");
    assert_eq!(sent_type("text/plain", b"\xa1\xc3\xd8"), "text/plain;", "nor does Ore guess at another encoding");
    assert_eq!(sent_type("application/json", "สวัสดี".as_bytes()), "application/json;");
}

/// Replies and forwards copy names, ids and file names out of received mail into the headers Ore
/// writes: none of them can add a header.
#[test]
fn a_line_break_from_received_mail_cannot_add_a_header() {
    let message = OutgoingMessage {
        to: vec![Address::new("x\r\nBcc: spy@evil.com\r\n\r\nbody", "a@b.com")],
        subject: "Re: hi".to_owned(),
        in_reply_to: Some("id@x\r\nBcc: spy@evil.com".to_owned()),
        references: vec!["ok@x".to_owned(), "bad\r\nX: y@x".to_owned()],
        attachments: vec![file("a.pdf\r\nX-Evil: 1", "text/html\rX: y", &[1])],
        ..outgoing("unused@x.com")
    };
    let built = sent(&message);
    let bytes = built.bytes();
    let lines: Vec<&str> = std::str::from_utf8(&bytes).unwrap_or_default().split("\r\n").collect();
    assert!(!header_lines(&bytes).iter().any(|line| line.to_lowercase().starts_with("bcc:")));
    assert!(!lines.iter().any(|line| line.starts_with("X-Evil") || line.starts_with("X: ")));
    assert!(text(&built).contains("application/octet-stream"));
    assert_eq!(built.envelope.recipients, ["a@b.com"]);
    // No bare CR or LF anywhere: every line break is CRLF.
    for (index, _) in bytes.iter().enumerate().filter(|(_, b)| **b == b'\n') {
        assert_eq!(bytes.get(index.wrapping_sub(1)), Some(&b'\r'));
    }
    for (index, _) in bytes.iter().enumerate().filter(|(_, b)| **b == b'\r') {
        assert_eq!(bytes.get(index + 1), Some(&b'\n'));
    }
}

#[test]
fn hostile_values_stay_within_998_octets_and_round_trip() {
    let message = OutgoingMessage {
        from: Address::new("N".repeat(1_000), "me@icloud.com"),
        subject: format!("Re: {}", "x".repeat(1_200)),
        text: format!("{}\0\u{b}", "w".repeat(1_200)),
        in_reply_to: Some(format!("{}@x.com", "i".repeat(1_000))),
        attachments: vec![file(&format!("{}.pdf", "ร".repeat(150)), "application/pdf", &[1])],
        ..outgoing("jane@x.com")
    };
    let built = sent(&message);
    let bytes = built.bytes();
    assert!(bytes.iter().all(|byte| matches!(byte, b'\r' | b'\n' | b' '..=b'~')), "nothing a server refuses");
    assert_lines_within_998(&bytes);
    let parsed = ParsedMessage::parse(&bytes);
    let summary = parsed.summary();
    assert_eq!(summary.subject, message.subject);
    assert_eq!(summary.from, std::slice::from_ref(&message.from));
    assert_eq!(summary.in_reply_to, None);
    // The name as sent comes back whole.
    assert_eq!(parsed.attachments()[0].sent_filename(), Some(message.attachments[0].name.as_str()));
}

/// Only the copy filed in Drafts carries Bcc and the draft's id; mail that leaves the account
/// carries neither.
/// RFC 2047 §2: a line of a field that holds an encoded word holds 76 characters at most.
#[test]
fn a_line_with_encoded_words_is_never_long() {
    let far = Address::new("บริษัท ตัวอย่าง จำกัด (มหาชน)", "accounts.payable.department@subsidiary.example.com");
    let message = OutgoingMessage {
        from: Address::new("ธนทิพย์ ใจดีมีสุข", "thanathip.jaidee.meesuk@mail.example.co.th"),
        cc: vec![far.clone(), Address::new("ยอด", "yod@x.com"), far.clone()],
        reply_to: vec![far.clone()],
        subject: "สรุปการประชุมประจำเดือนและกำหนดส่งงาน".to_owned(),
        ..outgoing("jane@x.com")
    };
    let bytes = sent(&message).bytes();
    for line in header_lines(&bytes).into_iter().filter(|line| line.contains("=?")) {
        assert!(line.len() <= 76, "{} characters: {line}", line.len());
    }
    let read = HeaderSummary::of_message(&bytes);
    assert_eq!((read.cc, read.reply_to), (message.cc, message.reply_to));
}

#[test]
fn only_drafts_keep_bcc_and_their_draft_id() {
    let message = OutgoingMessage {
        draft: Some(DraftId::new("D-1")),
        bcc: vec![Address::email("auditor@corp.com")],
        ..outgoing("to@x.com")
    };
    let transmitted = sent(&message);
    assert!(!text(&transmitted).contains("X-Ore-Draft-ID") && !text(&transmitted).contains("auditor@corp.com"));
    assert_eq!(HeaderSummary::of_message(&transmitted.bytes()).draft_id, None);
    assert_eq!(transmitted.envelope.recipients, ["to@x.com", "auditor@corp.com"]);

    let draft = build(&message, Purpose::Draft, STAMP);
    let bytes = draft.bytes();
    let parsed = ParsedMessage::parse(&bytes);
    assert_eq!(parsed.headers().get("Bcc"), Some("auditor@corp.com"));
    assert_eq!(parsed.summary().draft_id.as_deref(), Some("D-1"));
}

/// The address chosen to send from is the From header and the envelope's sender; Reply-To is there
/// only when the alias has one.
#[test]
fn the_chosen_address_sends_the_message() {
    let alias = OutgoingMessage {
        from: Address::new("Alex at Sales", "sales@x.com"),
        reply_to: vec![Address::email("desk@x.com")],
        ..outgoing("ploy@example.com")
    };
    let built = sent(&alias);
    let summary = HeaderSummary::of_message(&built.bytes());
    assert_eq!(summary.from, [Address::new("Alex at Sales", "sales@x.com")]);
    assert_eq!(summary.reply_to, [Address::email("desk@x.com")]);
    assert_eq!(built.envelope.from, "sales@x.com");
    assert!(!text(&sent(&OutgoingMessage { reply_to: Vec::new(), ..alias })).contains("Reply-To"));
}

/// A domain beyond ASCII goes out as A-labels, in the headers and the envelope alike, so the message
/// needs no server that takes SMTPUTF8; a mailbox's own name beyond ASCII stays itself.
#[test]
fn internationalized_domains_go_out_as_a_labels() {
    let thai = OutgoingMessage {
        from: Address::new("พลอย", "ploy@ตัวอย่าง.ไทย"),
        cc: vec![Address::email("Mika@Bücher.example")],
        bcc: vec![Address::email("นก@ตัวอย่าง.ไทย")],
        ..outgoing("anan@ตัวอย่าง.ไทย")
    };
    let built = sent(&thai);
    let summary = HeaderSummary::of_message(&built.bytes());
    assert_eq!(summary.from, [Address::new("พลอย", "ploy@xn--72c1a1bt4awk9o.xn--o3cw4h")]);
    assert_eq!(summary.to, [Address::email("anan@xn--72c1a1bt4awk9o.xn--o3cw4h")]);
    assert_eq!(summary.cc, [Address::email("Mika@xn--bcher-kva.example")]);
    assert_eq!(built.envelope.from, "ploy@xn--72c1a1bt4awk9o.xn--o3cw4h");
    assert_eq!(
        built.envelope.recipients,
        ["anan@xn--72c1a1bt4awk9o.xn--o3cw4h", "Mika@xn--bcher-kva.example", "นก@xn--72c1a1bt4awk9o.xn--o3cw4h"]
    );
    assert!(built.message_id.ends_with("@xn--72c1a1bt4awk9o.xn--o3cw4h"), "{}", built.message_id);
    assert!(header_lines(&built.bytes()).iter().all(|line| line.is_ascii()), "{}", text(&built));
}

#[test]
fn a_forward_goes_with_the_original_as_it_was_written_and_the_pictures_it_shows() {
    let logo = InlineImage {
        content_id: "logo@shop.example".to_owned(),
        mime_type: "image/png".to_owned(),
        data: vec![9; 40].into(),
    };
    let unshown = InlineImage { content_id: "spare@shop.example".to_owned(), ..logo.clone() };
    let message = OutgoingMessage {
        text: "Have a look".to_owned(),
        enclosure: Some(Enclosure {
            kind: ore_core::Enclosed::Forward,
            head: "---------- Forwarded message ----------\nFrom: Shop <news@shop.example>".to_owned(),
            said: "Coupons inside".to_owned(),
            html: Some("<table><tr><td><img src=\"cid:logo@shop.example\">Coupons inside</td></tr></table>".to_owned()),
            images: vec![logo.clone(), unshown],
        }),
        attachments: vec![file("terms.pdf", "application/pdf", b"%PDF")],
        ..outgoing("jane@x.com")
    };
    let built = sent(&message);
    assert_lines_within_998(&built.bytes());
    let bytes = built.bytes();
    let parsed = ParsedMessage::parse(&bytes);
    let body = parsed.body();
    assert_eq!(
        body.text.as_deref(),
        Some(
            "Have a look\r\n\r\n---------- Forwarded message ----------\r\nFrom: Shop <news@shop.example>\r\n\r\nCoupons inside"
        ),
    );
    let html = body.html.as_deref().unwrap_or_default();
    assert!(html.starts_with("<div dir=\"auto\"><div>Have a look</div></div>"), "{html}");
    assert!(html.contains("<img src=\"cid:logo@shop.example\">Coupons inside</td>"), "the original as written");
    assert_eq!(pictures_sent(&parsed), ["logo@shop.example"], "the picture it shows, and no other");
    assert_eq!(parsed.content().body.images, [logo]);
    let files = parsed.attachments();
    assert_eq!(files.iter().filter_map(|file| file.sent_filename()).collect::<Vec<_>>(), ["terms.pdf"]);
    assert!(
        text(&built).contains("Content-Type: multipart/related; type=\"text/html\";\r\n boundary=\"=_Ore_"),
        "which says what it is about, as RFC 2387 §3.1 has it"
    );
}

#[test]
fn text_the_person_formatted_goes_as_html_with_its_plain_text_marking_lists() {
    use ore_core::formatting::{Line, Mark, Marked};
    let message = OutgoingMessage {
        text: "Before Friday:\nthe colours\nthe type".to_owned(),
        formatting: ore_core::Formatting {
            marks: vec![Marked { range: 0..6, mark: Mark::Bold }],
            lines: vec![Line::Paragraph, Line::Bullet(0), Line::Bullet(0)],
        },
        ..outgoing("jane@x.com")
    };
    let built = sent(&message);
    let bytes = built.bytes();
    let parsed = ParsedMessage::parse(&bytes);
    let body = parsed.body();
    assert_eq!(body.text.as_deref(), Some("Before Friday:\r\n* the colours\r\n* the type"));
    assert_eq!(
        body.html.as_deref(),
        Some("<div dir=\"auto\"><div><b>Before</b> Friday:</div><ul><li>the colours</li><li>the type</li></ul></div>")
    );
}

/// An app that shows plain text joins its lines, or sets it in typewriter letters; one that shows HTML makes
/// no links of its own.
#[test]
fn text_formatted_in_no_way_goes_as_html_too_with_its_addresses_as_links() {
    let long = "word ".repeat(300);
    let text = format!("Hi  Ann,\n\nSee www.x.example or ask bob@x.example.\n{long}");
    let bytes = sent(&OutgoingMessage { text: text.clone(), ..outgoing("jane@x.com") }).bytes();
    let parsed = ParsedMessage::parse(&bytes);
    assert_eq!(parsed.body().text.as_deref(), Some(text.replace('\n', "\r\n").as_str()), "a paragraph in one line");
    let html = parsed.body().html.as_deref().unwrap_or_default();
    let expected = "<div dir=\"auto\"><div>Hi&nbsp; Ann,</div><div><br></div>\
                    <div>See <a href=\"http://www.x.example\">www.x.example</a> or ask \
                    <a href=\"mailto:bob@x.example\">bob@x.example</a>.</div><div>word word ";
    assert!(html.starts_with(expected), "{html}");
    let (_, body) = header_boundary(&bytes);
    assert!(bytes[body..].split(|&byte| byte == b'\n').all(|line| line.len() <= 77), "no line a relay would cut");
}

/// The composer says how much a message is before any of it is built, and asks past what a service takes.
#[test]
fn a_message_comes_to_about_what_it_was_reckoned_to() {
    let text = "สวัสดีครับ all of you, this is a line of some length.\n".repeat(4_000);
    let said = OutgoingMessage { text, ..outgoing("jane@x.com") };
    let attachments = vec![file("a.pdf", "application/pdf", &[7; 200_000])];
    for message in [said.clone(), OutgoingMessage { attachments, ..said }] {
        let (built, reckoned) = (sent(&message).size() as f64, message.sent_size() as f64);
        assert!((built / reckoned - 1.0).abs() < 0.1, "{built} built, {reckoned} reckoned");
    }
}

/// Each of those it goes to would otherwise be left to wonder, and a server may name them all to all.
#[test]
fn a_message_that_goes_to_everyone_unseen_names_no_one() {
    let bcc = vec![Address::email("a@x.com"), Address::email("b@x.com")];
    let message = OutgoingMessage { to: Vec::new(), bcc: bcc.clone(), ..outgoing("unused@x.com") };
    let built = sent(&message);
    let lines = |bytes: Vec<u8>| header_lines(&bytes).iter().map(|line| (*line).to_owned()).collect::<Vec<_>>();
    let to = |bytes| lines(bytes).into_iter().filter(|line| line.starts_with("To:")).collect::<Vec<_>>();
    assert_eq!(to(built.bytes()), ["To: undisclosed-recipients:;"]);
    assert_eq!(HeaderSummary::of_message(&built.bytes()).to, []);
    assert_eq!(built.envelope.recipients, ["a@x.com", "b@x.com"]);
    // The copies that name them say so in no other words.
    for copy in [built.senders_copy(), build(&message, Purpose::Draft, STAMP)] {
        assert_eq!(to(copy.bytes()), <[&str; 0]>::default());
        assert_eq!(HeaderSummary::of_message(&copy.header()).bcc, bcc);
    }
    let seen = OutgoingMessage { cc: vec![Address::email("c@x.com")], ..message };
    assert_eq!(to(sent(&seen).bytes()), <[&str; 0]>::default());
}

/// Whoever it answers finds the conversation by these, letter for letter.
#[test]
fn the_messages_it_answers_are_named_as_they_were_written() {
    let long = format!("{}@mail.example", "x".repeat(600));
    let message = OutgoingMessage {
        in_reply_to: Some("odd;(one)@@x".to_owned()),
        references: vec![long.clone(), "bad\nid@x".to_owned(), "odd;(one)@@x".to_owned()],
        ..outgoing("jane@x.com")
    };
    let bytes = sent(&message).bytes();
    assert_lines_within_998(&bytes);
    let summary = HeaderSummary::of_message(&bytes);
    assert_eq!(summary.in_reply_to.as_deref(), Some("odd;(one)@@x"));
    assert_eq!(summary.references, [long.as_str(), "odd;(one)@@x"]);
}

#[test]
fn pictures_the_person_set_go_with_its_html_and_those_taken_out_dont() {
    use ore_core::formatting::{Mark, Marked};
    let picture = |id: &str| InlineImage {
        content_id: id.to_owned(),
        mime_type: "image/png".to_owned(),
        data: Arc::from(&b"\x89PNG"[..]),
    };
    let message = OutgoingMessage {
        text: "Look: [image: cat.png]".to_owned(),
        formatting: ore_core::Formatting {
            marks: vec![Marked { range: 6..22, mark: Mark::Picture { id: "ore_1_d1".to_owned(), width: None } }],
            lines: Vec::new(),
        },
        pictures: vec![picture("ore_1_d1"), picture("ore_2_d1")],
        ..outgoing("jane@x.com")
    };
    let built = sent(&message);
    let bytes = built.bytes();
    let parsed = ParsedMessage::parse(&bytes);
    assert_eq!(parsed.body().text.as_deref(), Some("Look: [image: cat.png]"), "named in plain text, as Gmail does");
    assert!(
        parsed.body().html.as_deref().is_some_and(|html| html.contains("<img src=\"cid:ore_1_d1\" alt=\"cat.png\""))
    );
    assert!(text(&built).contains("Content-Disposition: inline; filename=\"cat.png\"\r\nContent-ID: <ore_1_d1>"));
    assert_eq!(pictures_sent(&parsed), ["ore_1_d1"], "one deleted from the text stays behind");
    assert!(
        text(&built).contains("Content-Type: multipart/related; type=\"text/html\";\r\n boundary=\"=_Ore_"),
        "which says what it is about, as RFC 2387 §3.1 has it"
    );
}

/// The sender's own copy names who it goes to unseen, by name, folded so no header line passes 998
/// octets; one its To names too is no secret.
#[test]
fn the_senders_copy_names_those_it_goes_to_unseen() {
    let mut message = outgoing("to@x.com");
    message.bcc = (1..=80).map(|n| Address::new("นก", format!("hidden{n}@example.com"))).collect();
    let built = sent(&message);
    let copy = built.senders_copy();
    assert_lines_within_998(&copy.bytes());
    assert_eq!(HeaderSummary::of_message(&copy.header()).bcc, message.bcc);
    assert_eq!(copy.senders_copy(), copy, "named once");
    assert!(copy.bytes().ends_with(&built.bytes()), "the rest as it went");

    message.bcc = vec![Address::email("TO@x.com"), Address::email("")];
    assert_eq!(sent(&message).senders_copy(), sent(&message));

    message.bcc = vec![Address::email("hidden@example.com")];
    let draft = build(&message, Purpose::Draft, STAMP);
    assert_eq!(draft.senders_copy(), draft, "a draft names them already");
}

#[test]
fn every_message_ends_with_a_line_break() {
    for text in ["Body", "Body\n", ""] {
        assert!(sent(&OutgoingMessage { text: text.to_owned(), ..outgoing("to@x.com") }).bytes().ends_with(b"--\r\n"));
    }
}

/// A message is written into one buffer made for it: a large file is held twice while it goes, as
/// it is and as the message carries it, and never once more.
#[test]
fn a_message_knows_its_size_before_it_is_written() {
    let picture =
        InlineImage { content_id: "one@ore".to_owned(), mime_type: "image/png".to_owned(), data: vec![1; 58].into() };
    let html = Some("<img src=\"cid:one@ore\">".to_owned());
    let message = |data: &[u8]| OutgoingMessage {
        html: html.clone(),
        pictures: vec![picture.clone()],
        attachments: vec![
            file("รายงาน.pdf", "application/pdf", data),
            file("old.eml", "message/rfc822", b"Subject: a\n\nb\r\nc\n"),
            file("new.eml", "message/rfc822", "Subject: ก\n\nข".as_bytes()),
        ],
        ..outgoing("to@x.com")
    };
    let mut built: Vec<Built> = [0, 1, 2, 3, 56, 57, 58, 114, 1_000].map(|size| sent(&message(&vec![7; size]))).into();
    built.extend(
        ["", "Body", "Body\n"].map(|text| sent(&OutgoingMessage { text: text.into(), ..outgoing("to@x.com") })),
    );
    built.push(built[0].in_seven_bits());
    for built in built {
        let bytes = built.bytes();
        assert_eq!((built.size(), bytes.capacity()), (bytes.len(), bytes.len()), "{}", text(&built));
        assert!(bytes.starts_with(&built.header()));
    }
}

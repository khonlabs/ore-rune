use std::sync::Arc;

use jiff::Timestamp;
use ore_core::{DraftId, Enclosure};

use super::*;
use crate::message::ParsedMessage;

const STAMP: Stamp =
    Stamp { date: Timestamp::constant(1_792_117_800, 0), unique: 0x0123_4567_89ab_cdef_0011_2233_4455_6677 };

fn outgoing(to: &str) -> OutgoingMessage {
    OutgoingMessage {
        from: Address::email("me@icloud.com"),
        to: vec![Address::email(to)],
        subject: "Hi".to_owned(),
        text: "Body".to_owned(),
        ..OutgoingMessage::default()
    }
}

fn file(name: &str, mime_type: &str, data: &[u8]) -> OutgoingAttachment {
    OutgoingAttachment { name: name.to_owned(), mime_type: mime_type.to_owned(), data: data.into() }
}

fn sent(message: &OutgoingMessage) -> Built {
    build(message, Purpose::Transmission, STAMP)
}

fn text(built: &Built) -> &str {
    std::str::from_utf8(&built.bytes).unwrap_or_default()
}

/// The header block's lines, unfolded lines apart.
fn header_lines(bytes: &[u8]) -> Vec<&str> {
    let text = std::str::from_utf8(bytes).unwrap_or_default();
    text.split("\r\n").take_while(|line| !line.is_empty()).collect()
}

fn assert_lines_within_998(bytes: &[u8]) {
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
    assert!(built.bytes.is_ascii());
    assert_lines_within_998(&built.bytes);
    assert_eq!(
        built.envelope,
        Envelope {
            from: "me@icloud.com".to_owned(),
            recipients: vec!["jane@x.com".to_owned(), "secret@x.com".to_owned()]
        }
    );

    let parsed = ParsedMessage::parse(&built.bytes);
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
    assert_eq!(sent(&message), sent(&message));
    let built = sent(&message);
    assert_eq!(built.message_id, "0123456789abcdef0011223344556677@icloud.com");
    assert!(text(&built).contains("boundary=\"=_Ore_0123456789abcdef0011223344556677_1\""));
    assert!(text(&built).contains("boundary=\"=_Ore_0123456789abcdef0011223344556677_2\""));
    let other = build(&message, Purpose::Transmission, Stamp { unique: 1, ..STAMP });
    assert_ne!(other.message_id, built.message_id);
}

#[test]
fn a_message_id_never_takes_an_unsafe_domain() {
    assert_eq!(id_domain("me@icloud.com"), "icloud.com");
    assert_eq!(id_domain("ploy@ตัวอย่าง.th"), "localhost");
    assert_eq!(id_domain("nobody"), "localhost");
    assert_eq!(id_domain("a@"), "localhost");
}

#[test]
fn file_names_keep_their_own_words() {
    for name in ["my filename.pdf", "ไฟล์ filename.pdf"] {
        let mut message = outgoing("jane@x.com");
        message.attachments = vec![file(name, "application/pdf", &[1, 2, 3])];
        let built = sent(&message);
        assert!(text(&built).contains("Content-Type: application/pdf; name"));
        let parsed = ParsedMessage::parse(&built.bytes);
        assert_eq!(parsed.attachments()[0].sent_filename(), Some(name));
    }
}

#[test]
fn a_file_name_kept_in_pieces_by_the_disk_goes_whole() {
    // macOS hands names over with each syllable and accent taken apart.
    assert_eq!(parameter("filename", "\u{1112}\u{1161}\u{11ab}.pdf"), "filename*0*=UTF-8''%ED%95%9C.pdf");
    assert_eq!(parameter("filename", "re\u{301}sume\u{301}.pdf"), "filename*0*=UTF-8''r%C3%A9sum%C3%A9.pdf");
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

#[test]
fn file_name_parameters_fit_their_lines() {
    assert_eq!(parameter("filename", "a.pdf"), "filename=\"a.pdf\"");
    assert_eq!(parameter("filename", " \r\n "), "filename=\"attachment\"");
    // Read as an encoded-word if it went out plain.
    assert_eq!(parameter("name", "=?UTF-8?B?4LiB?=.pdf"), "name*0*=UTF-8''%3D%3FUTF-8%3FB%3F4LiB%3F%3D.pdf");
    let thai = parameter("filename", &format!("{}.pdf", "ร".repeat(150)));
    let sections: Vec<&str> = thai.split(";\r\n ").collect();
    assert!(sections.len() > 1);
    for (index, section) in sections.iter().enumerate() {
        let (key, value) = section.split_once('=').unwrap_or_default();
        assert_eq!(key, format!("filename*{index}*"));
        let value = value.trim_start_matches("UTF-8''");
        assert!(value.len() <= MAX_PARAMETER_LEN);
        // No %XX triplet is split.
        assert!(!value.ends_with('%') && value.as_bytes().get(value.len().saturating_sub(2)) != Some(&b'%'));
    }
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
    let lines: Vec<&str> = text(&built).split("\r\n").collect();
    assert!(!header_lines(&built.bytes).iter().any(|line| line.to_lowercase().starts_with("bcc:")));
    assert!(!lines.iter().any(|line| line.starts_with("X-Evil") || line.starts_with("X: ")));
    assert!(text(&built).contains("application/octet-stream"));
    assert_eq!(built.envelope.recipients, ["a@b.com"]);
    // No bare CR or LF anywhere: every line break is CRLF.
    for (index, _) in built.bytes.iter().enumerate().filter(|(_, b)| **b == b'\n') {
        assert_eq!(built.bytes.get(index.wrapping_sub(1)), Some(&b'\r'));
    }
    for (index, _) in built.bytes.iter().enumerate().filter(|(_, b)| **b == b'\r') {
        assert_eq!(built.bytes.get(index + 1), Some(&b'\n'));
    }
}

#[test]
fn hostile_values_stay_within_998_octets_and_round_trip() {
    let message = OutgoingMessage {
        from: Address::new("N".repeat(1_000), "me@icloud.com"),
        subject: format!("Re: {}", "x".repeat(1_200)),
        in_reply_to: Some(format!("{}@x.com", "i".repeat(1_000))),
        attachments: vec![file(&format!("{}.pdf", "ร".repeat(150)), "application/pdf", &[1])],
        ..outgoing("jane@x.com")
    };
    let built = sent(&message);
    assert!(built.bytes.is_ascii());
    assert_lines_within_998(&built.bytes);
    let parsed = ParsedMessage::parse(&built.bytes);
    let summary = parsed.summary();
    assert_eq!(summary.subject, message.subject);
    assert_eq!(summary.from, std::slice::from_ref(&message.from));
    assert_eq!(summary.in_reply_to, None);
    // The name as sent comes back whole.
    assert_eq!(parsed.attachments()[0].sent_filename(), Some(message.attachments[0].name.as_str()));
}

/// Only the copy filed in Drafts carries Bcc and the draft's id; mail that leaves the account
/// carries neither.
#[test]
fn only_drafts_keep_bcc_and_their_draft_id() {
    let message = OutgoingMessage {
        draft: Some(DraftId::new("D-1")),
        bcc: vec![Address::email("auditor@corp.com")],
        ..outgoing("to@x.com")
    };
    let transmitted = sent(&message);
    assert!(!text(&transmitted).contains("X-Ore-Draft-ID") && !text(&transmitted).contains("auditor@corp.com"));
    assert_eq!(HeaderSummary::of_message(&transmitted.bytes).draft_id, None);
    assert_eq!(transmitted.envelope.recipients, ["to@x.com", "auditor@corp.com"]);

    let draft = build(&message, Purpose::Draft, STAMP);
    let parsed = ParsedMessage::parse(&draft.bytes);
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
    let summary = HeaderSummary::of_message(&built.bytes);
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
    let summary = HeaderSummary::of_message(&built.bytes);
    assert_eq!(summary.from, [Address::new("พลอย", "ploy@xn--72c1a1bt4awk9o.xn--o3cw4h")]);
    assert_eq!(summary.to, [Address::email("anan@xn--72c1a1bt4awk9o.xn--o3cw4h")]);
    assert_eq!(summary.cc, [Address::email("Mika@xn--bcher-kva.example")]);
    assert_eq!(built.envelope.from, "ploy@xn--72c1a1bt4awk9o.xn--o3cw4h");
    assert_eq!(
        built.envelope.recipients,
        ["anan@xn--72c1a1bt4awk9o.xn--o3cw4h", "Mika@xn--bcher-kva.example", "นก@xn--72c1a1bt4awk9o.xn--o3cw4h"]
    );
    assert!(built.message_id.ends_with("@xn--72c1a1bt4awk9o.xn--o3cw4h"), "{}", built.message_id);
    assert!(header_lines(&built.bytes).iter().all(|line| line.is_ascii()), "{}", text(&built));
}

/// The sender's own copy names the Bcc recipients, folded so no header line passes 998 octets.
#[test]
fn bcc_is_added_folded_for_the_senders_copy() {
    let message = OutgoingMessage {
        bcc: (1..=80).map(|n| Address::email(format!("hidden{n}@example.com"))).collect(),
        ..outgoing("to@x.com")
    };
    let built = sent(&message);
    let copy = adding_bcc(&built.bytes, &built.envelope);
    assert_lines_within_998(&copy);
    assert_eq!(HeaderSummary::of_message(&copy).bcc.len(), 80);
    let visible = Envelope { from: "me@icloud.com".to_owned(), recipients: vec!["TO@x.com".to_owned()] };
    assert!(matches!(adding_bcc(&built.bytes, &visible), Cow::Borrowed(_)));
}

/// An attached message goes as 7bit when it is 7-bit text (RFC 2046 §5.2.1), its line breaks made
/// CRLF; an 8-bit one stays a message, in base64, rather than an opaque file.
#[test]
fn attached_messages_go_as_7bit_when_they_can() {
    let forward = |data: &[u8], mime_type: &str| {
        let message = OutgoingMessage {
            subject: "Fwd".to_owned(),
            attachments: vec![file("old.eml", mime_type, data)],
            ..outgoing("to@x.com")
        };
        String::from_utf8(sent(&message).bytes).unwrap_or_default()
    };
    let headers =
        "Content-Type: message/rfc822; name=\"old.eml\"\r\nContent-Disposition: attachment; filename=\"old.eml\"\r\n";
    for data in [&b"From: a@b.com\r\nSubject: Old\r\n\r\nHello\r\n"[..], b"From: a@b.com\nSubject: Old\n\nHello\n"] {
        let expected =
            format!("{headers}Content-Transfer-Encoding: 7bit\r\n\r\nFrom: a@b.com\r\nSubject: Old\r\n\r\nHello\r\n");
        assert!(forward(data, "message/rfc822").contains(&expected));
    }
    let eight_bit = forward("From: a@b.com\r\nSubject: เก่า\r\n\r\nสวัสดี\r\n".as_bytes(), "message/rfc822");
    assert!(eight_bit.contains(&format!("{headers}Content-Transfer-Encoding: base64")));
    let multipart = forward(b"--x\r\n", "multipart/mixed");
    assert!(multipart.contains("Content-Type: application/octet-stream; name=\"old.eml\""));

    assert_eq!(seven_bit_text(b"a\nb\rc\r\nd").as_deref(), Some("a\r\nb\r\nc\r\nd"));
    assert_eq!(seven_bit_text(format!("{}\r\n", "x".repeat(999)).as_bytes()), None);
    assert!(seven_bit_text(format!("{}\r\n", "x".repeat(998)).as_bytes()).is_some());
    assert_eq!(seven_bit_text(&[0x41, 0x00]), None);
}

#[test]
fn every_message_ends_with_a_line_break() {
    assert!(sent(&outgoing("to@x.com")).bytes.ends_with(b"\r\n\r\nBody\r\n"));
    let message = OutgoingMessage { text: "Body\n".to_owned(), ..outgoing("to@x.com") };
    assert!(sent(&message).bytes.ends_with(b"\r\n\r\nBody\r\n"));
}

#[test]
fn files_detach_from_the_message_they_were_built_into() {
    let without_files = OutgoingMessage {
        bcc: vec![Address::email("hidden@example.com")],
        html: Some("<p>Body</p>".to_owned()),
        ..outgoing("you@example.com")
    };
    let files = vec![
        file("รายงานประจำปี ๒๕๖๙ ฉบับสมบูรณ์ พร้อมภาคผนวก.pdf", "application/pdf", &[0, 159, 146, 150, 255]),
        file("notes.txt", "text/plain", b"line one\r\nline two\r\n"),
    ];
    let with_files = OutgoingMessage { attachments: files.clone(), ..without_files.clone() };
    for purpose in [Purpose::Transmission, Purpose::Draft] {
        let built = build(&with_files, purpose, STAMP);
        let sent = adding_bcc(&built.bytes, &built.envelope);

        let detached = detach_files(&sent).expect("files");

        let plain = build(&without_files, purpose, STAMP);
        assert_eq!(detached.bytes, adding_bcc(&plain.bytes, &plain.envelope).as_ref());
        assert_eq!(detached.parts, files);
    }
}

#[test]
fn a_text_alone_keeps_its_own_fields() {
    let without_files = outgoing("you@example.com");
    let with_files = OutgoingMessage {
        attachments: vec![file("a.bin", "application/octet-stream", b"\x01\x02")],
        ..without_files.clone()
    };

    let detached = detach_files(&sent(&with_files).bytes).expect("files");

    assert_eq!(detached.bytes, sent(&without_files).bytes);
    let lines = header_lines(&detached.bytes);
    assert_eq!(lines.iter().filter(|line| line.starts_with("Content-Type:")).count(), 1, "{lines:?}");
}

#[test]
fn pictures_detach_from_the_message_that_shows_them() {
    let picture = |id: &str, byte: u8| InlineImage {
        content_id: format!("{id}@ore"),
        mime_type: "image/png".to_owned(),
        data: vec![byte; 300].into(),
    };
    let pictures = vec![picture("one", 1), picture("two", 2)];
    let html = "<p>Look</p><img src=\"cid:one@ore\"><img src=\"cid:two@ore\">";
    let alone = OutgoingMessage { html: Some(html.to_owned()), ..outgoing("you@example.com") };
    let showing = OutgoingMessage { pictures: pictures.clone(), ..alone.clone() };
    let files = vec![file("notes.txt", "text/plain", b"line one")];

    for attachments in [Vec::new(), files.clone()] {
        let built = sent(&OutgoingMessage { attachments: attachments.clone(), ..showing.clone() });
        let without = sent(&OutgoingMessage { attachments: attachments.clone(), ..alone.clone() });

        let detached = detach_pictures(&built.bytes).expect("pictures");

        assert_eq!(detached.parts, pictures);
        assert_lines_within_998(&detached.bytes);
        assert_eq!(header_lines(&detached.bytes).len(), header_lines(&without.bytes).len());
        let [left, without] = [&detached.bytes, &without.bytes].map(|bytes| ParsedMessage::parse(bytes));
        assert_eq!(left.body(), without.body(), "the words as they would be built without them");
        assert!(left.inline_images().is_empty(), "none left");
        assert_eq!(left.attachments().len(), attachments.len());
    }

    // Both taken out, one after the other, leave the words alone.
    let both = sent(&OutgoingMessage { attachments: files.clone(), ..showing });
    let detached = detach_files(&both.bytes).expect("files");
    assert_eq!(detached.parts, files);
    let detached = detach_pictures(&detached.bytes).expect("pictures");
    assert_eq!(detached.parts, pictures);
    assert_eq!(ParsedMessage::parse(&detached.bytes).body().html.as_deref(), Some(html));
}

#[test]
fn a_message_without_files_has_nothing_to_detach() {
    let html = OutgoingMessage { html: Some("<p>Body</p>".to_owned()), ..outgoing("you@example.com") };

    assert_eq!(detach_files(&sent(&outgoing("you@example.com")).bytes), None);
    assert_eq!(detach_files(&sent(&html).bytes), None);
    assert_eq!(detach_pictures(&sent(&html).bytes), None);
    let with_file = OutgoingMessage { attachments: vec![file("a.txt", "text/plain", b"a")], ..html };
    assert_eq!(detach_pictures(&sent(&with_file).bytes), None);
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
    assert_lines_within_998(&built.bytes);
    let parsed = ParsedMessage::parse(&built.bytes);
    let body = parsed.body();
    assert_eq!(
        body.text.as_deref(),
        Some(
            "Have a look\r\n\r\n---------- Forwarded message ----------\r\nFrom: Shop <news@shop.example>\r\n\r\nCoupons inside"
        ),
    );
    let html = body.html.as_deref().unwrap_or_default();
    assert!(html.starts_with("<div dir=\"auto\">Have a look</div>"), "{html}");
    assert!(html.contains("<img src=\"cid:logo@shop.example\">Coupons inside</td>"), "the original as written");
    let pictures = parsed.inline_images();
    assert_eq!(
        pictures.keys().copied().collect::<Vec<_>>(),
        ["logo@shop.example"],
        "the picture it shows, and no other"
    );
    assert_eq!(pictures["logo@shop.example"].decoded(), vec![9; 40]);
    let files = parsed.attachments();
    assert_eq!(files.iter().filter_map(|file| file.sent_filename()).collect::<Vec<_>>(), ["terms.pdf"]);
    assert!(text(&built).contains("multipart/related"));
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
    let parsed = ParsedMessage::parse(&built.bytes);
    let body = parsed.body();
    assert_eq!(body.text.as_deref(), Some("Before Friday:\r\n* the colours\r\n* the type"));
    assert_eq!(
        body.html.as_deref(),
        Some("<div dir=\"auto\"><div><b>Before</b> Friday:</div><ul><li>the colours</li><li>the type</li></ul></div>")
    );

    let plain = OutgoingMessage { text: "Before Friday".to_owned(), ..outgoing("jane@x.com") };
    assert_eq!(ParsedMessage::parse(&sent(&plain).bytes).body().html, None, "text formatted in no way goes plain");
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
            marks: vec![Marked { range: 6..22, mark: Mark::Picture("ore_1_d1".to_owned()) }],
            lines: Vec::new(),
        },
        pictures: vec![picture("ore_1_d1"), picture("ore_2_d1")],
        ..outgoing("jane@x.com")
    };
    let built = sent(&message);
    let parsed = ParsedMessage::parse(&built.bytes);
    assert_eq!(parsed.body().text.as_deref(), Some("Look: [image: cat.png]"), "named in plain text, as Gmail does");
    assert!(
        parsed.body().html.as_deref().is_some_and(|html| html.contains("<img src=\"cid:ore_1_d1\" alt=\"cat.png\""))
    );
    let sent: Vec<String> = parsed.inline_images().into_keys().map(str::to_owned).collect();
    assert_eq!(sent, ["ore_1_d1"], "one deleted from the text stays behind");
    assert!(text(&built).contains("multipart/related"));
}

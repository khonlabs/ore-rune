use ore_core::{Address, OutgoingMessage};

use super::*;
use crate::builder::tests::{STAMP, assert_lines_within_998, file, header_lines, outgoing, sent, text};
use crate::builder::{Purpose, build};
use crate::message::ParsedMessage;

/// A message with `file` alone attached, as it goes out.
fn with(file: OutgoingAttachment) -> OutgoingMessage {
    OutgoingMessage { attachments: vec![file], ..outgoing("jane@x.com") }
}

/// The header block and the content of the one file attached to `message`, from the bytes.
fn attached(bytes: &[u8]) -> (String, Vec<u8>) {
    // The words are between the first of its boundaries, the file after them between the second.
    let part = |bytes: &[u8]| memchr::memmem::find(bytes, b"_2\r\nContent-Type: ").map(|at| at + 4);
    let start = part(bytes).expect("the words");
    let start = start + part(&bytes[start..]).expect("the file");
    let head = memchr::memmem::find(&bytes[start..], b"\r\n\r\n").expect("the end of its header");
    let content = &bytes[start + head + 4..];
    let end = memchr::memmem::rfind(content, b"\r\n--=_Ore").expect("the end of the file");
    (String::from_utf8_lossy(&bytes[start..start + head]).into_owned(), content[..end].to_vec())
}

#[test]
fn a_file_goes_named_for_every_app() {
    let bytes = sent(&with(file("a.pdf", "application/pdf", b"%PDF"))).bytes();
    let (header, content) = attached(&bytes);
    assert_eq!(
        header,
        "Content-Type: application/pdf; name=\"a.pdf\"\r\n\
         Content-Disposition: attachment; filename=\"a.pdf\"\r\n\
         Content-Transfer-Encoding: base64"
    );
    assert_eq!(content, b"JVBERg==");

    let bytes = sent(&with(file("รายงานการประชุมครั้งที่ ๑.txt", "text/plain", "สวัสดี".as_bytes()))).bytes();
    assert_eq!(
        attached(&bytes).0,
        "Content-Type: text/plain; charset=utf-8;\r\n \
         name=\"=?UTF-8?B?4Lij4Liy4Lii4LiH4Liy4LiZ4LiB4Liy4Lij4Lib4Lij4Liw?=\r\n \
         =?UTF-8?B?4LiK4Li44Lih4LiE4Lij4Lix4LmJ4LiH4LiX4Li14LmIIOC5kS50?=\r\n \
         =?UTF-8?B?eHQ=?=\"\r\n\
         Content-Disposition: attachment;\r\n \
         filename*=UTF-8''%E0%B8%A3%E0%B8%B2%E0%B8%A2%E0%B8%87%E0%B8%B2%E0%B8%99%E0%B8%81%E0%B8%B2%E0%B8%A3\
         %E0%B8%9B%E0%B8%A3%E0%B8%B0%E0%B8%8A%E0%B8%B8%E0%B8%A1%E0%B8%84%E0%B8%A3%E0%B8%B1%E0%B9%89%E0%B8%87\
         %E0%B8%97%E0%B8%B5%E0%B9%88%20%E0%B9%91.txt\r\n\
         Content-Transfer-Encoding: base64"
    );
}

/// A text file is a file: its line breaks, the spaces that end its lines and the letters no one
/// knows the writing of are its own.
#[test]
fn files_arrive_byte_for_byte() {
    let files = [
        file("unix.txt", "text/plain", b"one\ntwo \n\n"),
        file("windows.csv", "text/csv", "\u{feff}ชื่อ,เบอร์\r\nนก,1\r\n".as_bytes()),
        file("old.csv", "text/csv", b"a\rb\t\r\xa1\xc3\xd8"),
        file("page.html", "text/html", format!("<p>{}</p>", "x".repeat(3_000)).as_bytes()),
        file("empty.txt", "text/plain", b""),
        file("empty.bin", "application/octet-stream", b""),
        file("dots", "application/octet-stream", b".\r\n..\r\n\0"),
    ];
    let bytes = sent(&OutgoingMessage { attachments: files.to_vec(), ..outgoing("jane@x.com") }).bytes();
    assert!(bytes.is_ascii());
    assert_lines_within_998(&bytes);
    let parsed = ParsedMessage::parse(&bytes);
    let arrived = parsed.attachments();
    assert_eq!(arrived.len(), files.len());
    for (arrived, file) in arrived.iter().zip(&files) {
        assert_eq!(arrived.sent_filename(), Some(file.name.as_str()));
        assert_eq!(arrived.mime_type(), file.mime_type);
        assert_eq!(arrived.decoded(), &*file.data, "{}", file.name);
    }
}

#[test]
fn an_attached_message_goes_as_it_is() {
    let named = "Content-Type: message/rfc822; name=\"old.eml\"\r\n\
                 Content-Disposition: attachment; filename=\"old.eml\"\r\n\
                 Content-Transfer-Encoding: ";
    let old = "From: a@b.com\r\nSubject: Old\r\n\r\nHello\r\n";
    let thai = "From: a@b.com\r\nSubject: Old\r\nContent-Transfer-Encoding: 8bit\r\n\r\nสวัสดี\r\n";
    for (source, encoding, goes) in [
        (old.to_owned(), "7bit", old),
        // As macOS and Linux write one to disk.
        (old.replace("\r\n", "\n"), "7bit", old),
        (thai.to_owned(), "8bit", thai),
        (thai.replace("\r\n", "\n"), "8bit", thai),
    ] {
        let built = sent(&with(file("old.eml", "message/rfc822", source.as_bytes())));
        let bytes = built.bytes();
        assert_eq!(attached(&bytes), (format!("{named}{encoding}"), goes.as_bytes().to_vec()));
        assert_eq!(built.is_eight_bit(), encoding == "8bit");
        // What holds 8-bit text says so too, on every level (RFC 2045 §6.4).
        let says_so = header_lines(&bytes).contains(&"Content-Transfer-Encoding: 8bit");
        assert_eq!(says_so, encoding == "8bit");
    }
}

/// What no server carries as text goes as a file, byte for byte: an app opens it as the message it
/// is, by its name.
#[test]
fn a_message_that_cant_go_as_text_goes_as_the_file_it_is() {
    let long = format!("Subject: {}\r\n\r\nHello", "x".repeat(990));
    for (mime_type, source) in [
        ("message/rfc822", &b"Subject: a\r\n\r\nNUL \0 here"[..]),
        ("message/rfc822", b"Subject: a\r\n\r\nCR \r here"),
        ("message/rfc822", b"Subject: a\r\n\r\nCR at the end\r"),
        ("message/rfc822", b"Subject: a\r\r\n\r\r\nHello"),
        ("message/rfc822", long.as_bytes()),
        // Only 7-bit text may go under these (RFC 2046 §5.2.2, RFC 3464 §2.1).
        ("message/partial", "ก".as_bytes()),
        ("message/delivery-status", "ก".as_bytes()),
        // Its boundary would be missing.
        ("multipart/mixed", b"--x\r\n"),
    ] {
        let bytes = sent(&with(file("old.eml", mime_type, source))).bytes();
        assert!(bytes.is_ascii());
        assert_lines_within_998(&bytes);
        let parsed = ParsedMessage::parse(&bytes);
        let [arrived] = parsed.attachments().try_into().expect("one file");
        assert_eq!(arrived.mime_type(), "application/octet-stream");
        assert_eq!(arrived.sent_filename(), Some("old.eml"));
        assert_eq!(arrived.decoded(), source);
    }
    let whole = format!("{}\r\n", "x".repeat(998));
    assert!(attached(&sent(&with(file("a", "message/rfc822", whole.as_bytes()))).bytes()).0.ends_with("7bit"));
}

#[test]
fn a_server_of_seven_bits_is_handed_no_more() {
    let source = "Subject: Old\n\nสวัสดี\n".as_bytes();
    let mut message = with(file("เก่า.eml", "message/rfc822", source));
    message.attachments.push(file("older.eml", "message/rfc822", b"Subject: Older\r\n\r\nHi"));
    let built = sent(&message);
    let plain = built.in_seven_bits();
    assert!(!plain.is_eight_bit() && plain.bytes().is_ascii());
    assert_eq!((&plain.message_id, &plain.envelope), (&built.message_id, &built.envelope));
    let bytes = plain.bytes();
    let parsed = ParsedMessage::parse(&bytes);
    let files = parsed.attachments();
    assert_eq!(files[0].mime_type(), "application/octet-stream");
    assert_eq!((files[0].sent_filename(), &*files[0].decoded()), (Some("เก่า.eml"), source));
    assert_eq!(files[1].mime_type(), "message/rfc822", "what is 7-bit text already goes as it did");
    assert_eq!(plain.in_seven_bits(), plain);
}

#[test]
fn files_are_taken_out_of_the_message_they_were_built_into() {
    let without_files = OutgoingMessage {
        bcc: vec![Address::email("hidden@example.com")],
        html: Some("<p>Body</p>".to_owned()),
        ..outgoing("you@example.com")
    };
    let files = vec![
        file("รายงานประจำปี ๒๕๖๙ ฉบับสมบูรณ์ พร้อมภาคผนวก.pdf", "application/pdf", &[0, 159, 146, 150, 255]),
        file("notes.txt", "text/plain", b"line one\r\nline two\r\n"),
        file("old.eml", "message/rfc822", "Subject: Old\n\nสวัสดี\n".as_bytes()),
    ];
    let with_files = OutgoingMessage { attachments: files.clone(), ..without_files.clone() };
    for purpose in [Purpose::Transmission, Purpose::Draft] {
        let mut message = build(&with_files, purpose, STAMP).senders_copy();
        assert_eq!(message.take_files(), files, "as they are, not as they would have gone");
        assert_eq!(message.bytes(), build(&without_files, purpose, STAMP).senders_copy().bytes());
        assert!(message.take_files().is_empty());
    }
}

#[test]
fn a_picture_is_named_by_whoever_set_it_there_and_otherwise_for_what_it_is() {
    let named = |name: Option<&str>, mime_type: &str| {
        let image =
            InlineImage { content_id: "one@ore".to_owned(), mime_type: mime_type.to_owned(), data: vec![1].into() };
        let mut header = Vec::new();
        Entity::picture(&image, name).write_header(&mut header);
        String::from_utf8(header).unwrap_or_default()
    };
    assert_eq!(
        named(Some("cat.png"), "image/png"),
        "Content-Type: image/png; name=\"cat.png\"\r\n\
         Content-Disposition: inline; filename=\"cat.png\"\r\n\
         Content-ID: <one@ore>\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n"
    );
    assert!(named(Some("แมว"), "image/jpeg").contains("filename*=UTF-8''%E0%B9%81%E0%B8%A1%E0%B8%A7.jpg\r\n"));
    for nameless in [None, Some(""), Some(" ")] {
        assert!(named(nameless, "image/gif").contains("filename=\"image.gif\"\r\n"), "{nameless:?}");
    }
}

#[test]
fn pictures_are_taken_out_of_the_message_that_shows_them() {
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
        let mut left = sent(&OutgoingMessage { attachments: attachments.clone(), ..showing.clone() });
        let without = sent(&OutgoingMessage { attachments: attachments.clone(), ..alone.clone() });

        assert_eq!(left.take_pictures(), pictures);

        let [left, without] = [left.bytes(), without.bytes()];
        assert_eq!(header_lines(&left).len(), header_lines(&without).len());
        let [left, without] = [&left, &without].map(|bytes| ParsedMessage::parse(bytes));
        assert_eq!(left.body(), without.body(), "the words as they would be built without them");
        assert_eq!(left.body().attachments.len(), attachments.len(), "none left");
    }

    // Both taken out, one after the other, leave the words alone.
    let mut both = sent(&OutgoingMessage { attachments: files.clone(), ..showing });
    assert_eq!(both.take_files(), files);
    assert_eq!(both.take_pictures(), pictures);
    assert_eq!(ParsedMessage::parse(&both.bytes()).body().html.as_deref(), Some(html));
}

#[test]
fn a_message_without_files_has_none_to_take() {
    let html = OutgoingMessage { html: Some("<p>Body</p>".to_owned()), ..outgoing("you@example.com") };
    let with_file = OutgoingMessage { attachments: vec![file("a.txt", "text/plain", b"a")], ..html.clone() };
    for (message, files) in [(&outgoing("you@example.com"), 0), (&html, 0), (&with_file, 1)] {
        let mut built = sent(message);
        assert!(built.take_pictures().is_empty());
        assert_eq!(built, sent(message), "{}", text(&built));
        assert_eq!(built.take_files().len(), files);
    }
}

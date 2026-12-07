//! A message listed from what an IMAP server says of it (its header block, its BODYSTRUCTURE and
//! the start of one part) lists as the message read whole does.

use jiff::Timestamp;
use ore_core::RemoteRef;

use super::*;
use crate::message::ParsedMessage;
use crate::part::{Part, header_boundary};
use crate::transfer::{encode_base64_lines, encode_quoted_printable};

fn reference() -> RemoteRef {
    RemoteRef::new("INBOX/7")
}

fn received() -> Timestamp {
    Timestamp::from_second(1_792_117_800).unwrap()
}

/// What a server lists of `source`: its header block, its outline and a preview read from the first
/// `cut` bytes of its preview part, as sent.
fn listed_from_parts(source: &str, cut: usize) -> Header {
    let message = ParsedMessage::parse(source.as_bytes());
    let (_, body_start) = header_boundary(source.as_bytes());
    let outline = message.root().outline();
    let preview = Layout::new(&outline)
        .preview_part()
        .map(|leaf| {
            let part = find(message.root(), &leaf.part_id).expect("the preview part is in the message");
            let start = &part.body[..cut.min(part.body.len())];
            preview(start, part.transfer_encoding(), part.charset(), part.mime_type() == "text/html")
        })
        .unwrap_or_default();
    listed(&source.as_bytes()[..body_start], &outline, preview, reference(), received())
}

fn find<'p, 'a>(part: &'p Part<'a>, part_id: &str) -> Option<&'p Part<'a>> {
    if part.part_id() == part_id && part.children.is_empty() {
        return Some(part);
    }
    part.children.iter().find_map(|child| find(child, part_id))
}

fn whole(source: &str) -> Header {
    ParsedMessage::parse(source.as_bytes()).listed(reference(), received())
}

const MIXED: &str = "From: Maya <maya@x.com>\r\n\
To: me@icloud.com, Ann <ann@x.com>\r\n\
Cc: team@x.com\r\n\
Subject: =?UTF-8?B?4Lij4Liy4Lii4LiH4Liy4LiZ?= Q3\r\n\
Message-ID: <m1@x>\r\n\
In-Reply-To: <m0@x>\r\n\
References: <r@x> <m0@x>\r\n\
Content-Type: multipart/mixed; boundary=\"b\"\r\n\
\r\n\
--b\r\n\
Content-Type: multipart/alternative; boundary=\"c\"\r\n\
\r\n\
--c\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Numbers attached.\r\n\
--c\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>Numbers <b>attached</b>.</p>\r\n\
--c--\r\n\
--b\r\n\
Content-Type: application/pdf; name=\"=?UTF-8?B?4Lij4Liy4Lii4LiH4Liy4LiZ?=.pdf\"\r\n\
Content-Disposition: attachment\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0x\r\n\
LjQ=\r\n\
--b\r\n\
Content-Type: image/png\r\n\
Content-Disposition: attachment; filename*=utf-8''%E0%B8%81.png\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
iVBORw0KGgo=\r\n\
--b--\r\n";

#[test]
fn a_message_lists_from_its_parts_as_it_does_read_whole() {
    let related = "From: a@x.com\r\nSubject: Photo\r\nContent-Type: multipart/related; boundary=r\r\n\r\n\
                   --r\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><head><style>p{color:red}</style>\
                   </head><body><p>Look <img src=\"cid:i@x\"></p></body></html>\r\n--r\r\nContent-Type: image/jpeg\r\n\
                   Content-Id: <i@x>\r\nContent-Transfer-Encoding: base64\r\n\r\n/9j/4AAQ\r\n--r--\r\n";
    let plain = "From: a@x.com\r\nTo: b@x.com\r\nSubject: Hi\r\n\r\nJust text.\r\n\r\n> quoted\r\n";
    for source in [MIXED, related, plain] {
        assert_eq!(listed_from_parts(source, usize::MAX), whole(source), "{source}");
    }
}

#[test]
fn files_keep_the_part_ids_the_server_fetches_them_by() {
    let header = listed_from_parts(MIXED, usize::MAX);
    let files: Vec<_> =
        header.attachments.listed().iter().map(|file| (file.part.as_str(), file.name.as_str())).collect();
    assert_eq!(files, [("2", "รายงาน.pdf"), ("3", "ก.png")]);
    assert_eq!(header.preview, "Numbers attached.");
}

#[test]
fn the_preview_reads_the_plain_text_when_there_is_one() {
    let outline = ParsedMessage::parse(MIXED.as_bytes()).root().outline();
    let layout = Layout::new(&outline);
    let part = layout.preview_part().expect("a text part");
    assert_eq!((part.part_id.as_str(), part.mime_type.as_str()), ("1.1", "text/plain"));
}

#[test]
fn a_message_of_files_alone_has_no_preview_part() {
    let source =
        "From: a@x.com\r\nContent-Type: application/pdf\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERi0x\r\n";
    let outline = ParsedMessage::parse(source.as_bytes()).root().outline();
    assert!(Layout::new(&outline).preview_part().is_none());
    assert_eq!(listed_from_parts(source, usize::MAX).preview, "");
}

/// A cut mid-character, mid-escape or mid-quantum leaves the rest of the preview as it was.
#[test]
fn a_cut_leaves_out_what_it_halves() {
    let text = "สวัสดีครับ ทุกคน ".repeat(4);
    let utf8 = text.as_bytes();
    let cut = (1..utf8.len()).find(|&cut| !text.is_char_boundary(cut)).unwrap() + 30;
    let expected = text::snippet(&text[..text.floor_char_boundary(cut)], text::PREVIEW_LEN);
    assert_eq!(preview(&utf8[..cut], TransferEncoding::Identity, Some("utf-8"), false), expected);

    let base64 = encode_base64_lines(utf8);
    for cut in [31, 32, 33, 34, 79, 80] {
        let shown = preview(&base64.as_bytes()[..cut], TransferEncoding::Base64, Some("utf-8"), false);
        assert!(text.starts_with(&shown), "cut {cut}: {shown:?}");
        assert!(!shown.contains(char::REPLACEMENT_CHARACTER), "cut {cut}");
    }

    let quoted = encode_quoted_printable(&text);
    for cut in [1, 2, 3, 4, 5, 6, 40] {
        let shown = preview(&quoted.as_bytes()[..cut], TransferEncoding::QuotedPrintable, Some("utf-8"), false);
        assert!(text.starts_with(&shown), "cut {cut}: {shown:?}");
        assert!(!shown.contains(['=', char::REPLACEMENT_CHARACTER]), "cut {cut}: {shown:?}");
    }
}

#[test]
fn a_preview_reads_the_charset_the_part_is_in() {
    let tis620 = [0xca, 0xc7, 0xd1, 0xca, 0xb4, 0xd5];
    assert_eq!(preview(&tis620, TransferEncoding::Identity, Some("tis-620"), false), "สวัสดี");
}

#[test]
fn html_cut_short_shows_none_of_its_markup() {
    let html = |start: &str| preview(start.as_bytes(), TransferEncoding::Identity, None, true);
    assert_eq!(html("<p>Hello <b>there</b></p><p>more <a href=\"https://x"), "Hello there more");
    assert_eq!(html("<html><head><title>Sale</title><style>p { color: red"), "");
    assert_eq!(html("<html><HEAD><Style type=text/css>p{}</style><meta x"), "");
    assert_eq!(html("<p>Hi</p><script>var a = 1"), "Hi");
    assert_eq!(html("<header>Top</header><p>Body"), "Top Body");
}

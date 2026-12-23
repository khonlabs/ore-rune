use super::*;
use crate::transfer::encode_base64_lines;

const NESTED: &str = "From: Maya <maya@x.com>\r\n\
To: me@icloud.com\r\n\
Subject: Report\r\n\
Content-Type: multipart/mixed; boundary=\"outer\"\r\n\
\r\n\
preamble\r\n\
--outer\r\n\
Content-Type: multipart/alternative; boundary=inner\r\n\
\r\n\
--inner\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
Content-Transfer-Encoding: quoted-printable\r\n\
\r\n\
Hello =E0=B8=AA=E0=B8=A7=E0=B8=B1=E0=B8=AA=E0=B8=94=E0=B8=B5 soft=\r\n\
break\r\n\
--inner\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>Hello <b>สวัสดี</b></p>\r\n\
--inner--\r\n\
--outer\r\n\
Content-Type: application/pdf; name=\"r.pdf\"\r\n\
Content-Disposition: attachment; filename=\"r.pdf\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0x\r\n\
LjQ=\r\n\
--outer--\r\n";

/// Every node below `part`, `part` first, in document order.
fn all_parts<'p, 'a>(part: &'p Part<'a>) -> Vec<&'p Part<'a>> {
    let mut parts = vec![part];
    for child in &part.children {
        parts.extend(all_parts(child));
    }
    parts
}

/// Deterministic bytes of every value.
fn bytes(count: usize) -> Vec<u8> {
    (0..count).map(|i| (i.wrapping_mul(37) + (i >> 7)) as u8).collect()
}

/// `levels` multipart/mixed containers, one inside the other, around a base64 file.
fn nested(levels: usize, file: &[u8]) -> Vec<u8> {
    let mut raw = String::new();
    for level in 0..levels {
        raw += &format!("Content-Type: multipart/mixed; boundary=\"level{level}\"\r\n\r\n--level{level}\r\n");
    }
    raw += "Content-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=data.bin\r\n";
    raw += &format!("Content-Transfer-Encoding: base64\r\n\r\n{}\r\n", encode_base64_lines(file));
    for level in (0..levels).rev() {
        raw += &format!("--level{level}--\r\n");
    }
    raw.into_bytes()
}

#[test]
fn reads_a_nested_multipart() {
    let root = parse(NESTED.as_bytes());
    assert_eq!(root.mime_type(), "multipart/mixed");
    assert_eq!(root.headers.decoded("Subject").as_deref(), Some("Report"));
    let ids: Vec<&str> = all_parts(&root).iter().map(|part| part.id.as_str()).collect();
    assert_eq!(ids, ["", "1", "1.1", "1.2", "2"]);
    let leaves = root.leaves();
    assert_eq!(leaves[0].text().as_deref(), Some("Hello สวัสดี softbreak"));
    assert_eq!(leaves[1].text().as_deref(), Some("<p>Hello <b>สวัสดี</b></p>"));
    let file = leaves[2];
    assert_eq!((file.sent_filename(), file.role()), (Some("r.pdf"), Role::Attachment));
    assert_eq!(&*file.decoded(), b"%PDF-1.4");
    assert_eq!(file.decoded_len(), 8);
    // Only leaves keep a body.
    assert!(root.body.is_empty() && root.children[0].body.is_empty());
}

#[test]
fn reads_bare_line_feeds_and_missing_headers() {
    let root = parse(b"Subject: hi\n\nbody line\n");
    assert_eq!(root.headers.get("subject"), Some("hi"));
    assert_eq!((root.mime_type(), root.part_id()), ("text/plain", "1"));
    assert_eq!(root.text().as_deref(), Some("body line\n"));
    // A part that starts with an empty line has no headers; one with no empty line, no body.
    assert_eq!(header_boundary(b"\r\nbody"), (0, 2));
    assert_eq!(header_boundary(b"Subject: x"), (10, 10));
    assert_eq!(header_boundary(b"A: b\n\r\nbody"), (4, 7));
}

#[test]
fn every_part_is_text_an_inline_image_or_a_file() {
    assert_eq!(Role::of("text/plain", None, None), Role::Body);
    assert_eq!(Role::of("TEXT/HTML", Some("inline"), None), Role::Body);
    assert_eq!(Role::of("text/html", Some("attachment"), None), Role::Attachment);
    assert_eq!(Role::of("text/calendar", None, None), Role::Attachment);
    assert_eq!(Role::of("message/rfc822", None, None), Role::Attachment);
    assert_eq!(Role::of("image/png", None, Some("logo@x")), Role::Inline);
    assert_eq!(Role::of("application/octet-stream", Some("inline"), Some("logo@x")), Role::Inline);
    assert_eq!(Role::of("image/png", Some("ATTACHMENT"), Some("logo@x")), Role::Attachment);
    assert_eq!(Role::of("image/jpeg", Some("inline"), None), Role::Attachment);
    // Only an image can show inline: anything else with a Content-ID would be listed nowhere.
    assert_eq!(Role::of("application/pdf", Some("inline"), Some("doc@x")), Role::Attachment);
}

#[test]
fn only_images_show_inline() {
    for (mime_type, is_image) in [
        ("image/png", true),
        ("IMAGE/GIF; name=a.gif", true),
        ("image/svg+xml", true),
        ("application/octet-stream", true),
        ("text/html", false),
        ("application/xhtml+xml", false),
        ("text/plain", false),
        ("", false),
    ] {
        assert_eq!(is_inline_image(mime_type), is_image, "{mime_type}");
    }
}

#[test]
fn nesting_holds_every_byte_once() {
    let file = bytes(1 << 20);
    let raw = nested(20, &file);
    let root = parse(&raw);
    let parts = all_parts(&root);
    assert_eq!(parts.iter().filter(|part| part.is_multipart()).count(), 20);
    assert!(parts.iter().filter(|part| part.is_multipart()).all(|part| part.body.is_empty()));
    assert!(parts.iter().map(|part| part.body.len()).sum::<usize>() <= raw.len());
    let leaves = root.leaves();
    assert_eq!(leaves.len(), 1);
    assert_eq!(leaves[0].id, vec!["1"; 20].join("."));
    assert_eq!(leaves[0].decoded(), file);
    assert_eq!(leaves[0].sent_filename(), Some("data.bin"));

    // Nesting past the depth limit is cut off there.
    let deep = nested(30, &file);
    let deep = parse(&deep);
    assert!(deep.leaves().is_empty());
    assert!(all_parts(&deep).iter().all(|part| part.body.is_empty()));
}

#[test]
fn the_part_count_is_capped() {
    let mut raw = String::from("Content-Type: multipart/mixed; boundary=b\r\n\r\n");
    raw += &"--b\r\nContent-Type: x/y\r\n\r\n\r\n".repeat(5_000);
    raw += "--b--\r\n";
    let root = parse(raw.as_bytes());
    let ids: Vec<String> = root.children.iter().map(|part| part.id.clone()).collect();
    assert_eq!(ids, (1..MAX_PARTS).map(|id| id.to_string()).collect::<Vec<_>>());

    // Containers count too: 60 multiparts of 100 parts keep the first 1,000 nodes in order.
    let mut nested = String::from("Content-Type: multipart/mixed; boundary=outer\r\n\r\n");
    for _ in 0..60 {
        nested += "--outer\r\nContent-Type: multipart/mixed; boundary=inner\r\n\r\n";
        nested += &"--inner\r\nContent-Type: x/y\r\n\r\nz\r\n".repeat(100);
        nested += "--inner--\r\n";
    }
    nested += "--outer--\r\n";
    let root = parse(nested.as_bytes());
    assert_eq!(all_parts(&root).len(), MAX_PARTS);
    assert_eq!(root.leaves()[0].id, "1.1");
    assert!(root.children[..9].iter().all(|part| part.children.len() == 100));

    // A digest of a few hundred messages is kept whole.
    let mut digest = String::from("Content-Type: multipart/digest; boundary=d\r\n\r\n");
    for index in 0..300 {
        digest += &format!("--d\r\n\r\nSubject: {index}\r\n\r\nbody\r\n");
    }
    digest += "--d--\r\n";
    assert_eq!(parse(digest.as_bytes()).children.len(), 300);
}

#[test]
fn splits_at_delimiter_lines_only() {
    let body = b"preamble\r\n--b\r\nfirst\r\n--bx\r\n--b \t\r\nsecond\n--b--\r\nepilogue";
    assert_eq!(split_multipart(body, "b", usize::MAX), [&b"first\r\n--bx"[..], b"second"]);
    // A missing close delimiter keeps what came after the last one.
    assert_eq!(split_multipart(b"--b\r\nopen", "b", usize::MAX), [b"open"]);
    assert!(split_multipart(b"no delimiters", "b", usize::MAX).is_empty());
}

/// A script that gives an inner multipart its outer one's boundary closes the inner one first: what
/// follows is the outer one's still. An epilogue is not.
#[test]
fn parts_go_on_past_a_close_delimiter_when_another_opens_one() {
    let body = b"--b\r\nfirst\r\n--b--\r\n\r\n--b\r\nsecond\r\n--b--\r\nepilogue\r\n";
    assert_eq!(split_multipart(body, "b", usize::MAX), [b"first".as_slice(), b"second"]);
}

/// A multipart whose boundary is missing, or stands nowhere in it, has something to say all the same.
#[test]
fn a_multipart_that_cannot_be_split_is_text() {
    for content_type in ["multipart/mixed", "multipart/mixed; boundary=never", "multipart/mixed; boundary=\"\""] {
        let source = format!("Content-Type: {content_type}\r\n\r\nPlease call me back.\r\n");
        let root = parse(source.as_bytes());
        assert_eq!(root.text().as_deref(), Some("Please call me back.\r\n"), "{content_type}");
    }
    // One that holds nothing says nothing; a boundary never ends in the space some mailers leave there.
    let empty = parse(b"Content-Type: multipart/mixed; boundary=b\r\n\r\n--b--\r\n");
    assert!(empty.is_multipart() && empty.leaves().is_empty());
    let spaced = parse(b"Content-Type: multipart/mixed; boundary=\"b \"\r\n\r\n--b\r\n\r\nHi\r\n--b--\r\n");
    assert_eq!(spaced.leaves().len(), 1);
}

/// The name is read wherever its sender put it, when it isn't where it should be.
#[test]
fn a_file_name_is_found_in_either_field() {
    for (headers, name) in [
        ("Content-Type: x/y; name=a.pdf\r\nContent-Disposition: attachment; filename=b.pdf", Some("b.pdf")),
        ("Content-Type: x/y; name=a.pdf\r\nContent-Disposition: attachment; filename=\"\"", Some("a.pdf")),
        ("Content-Type: x/y; filename=a.pdf\r\nContent-Disposition: attachment; name=b.pdf", Some("b.pdf")),
        ("Content-Type: x/y; filename=a.pdf", Some("a.pdf")),
        ("Content-Type: x/y; name=\" . \"\r\nContent-Disposition: attachment", None),
    ] {
        assert_eq!(parse(format!("{headers}\r\n\r\n").as_bytes()).sent_filename(), name, "{headers}");
    }
}

#[test]
fn a_flood_of_parts_splits_in_one_pass() {
    let flood = format!("{}--b--", "--b\nContent-Type: x/y\n\n".repeat(100_000));
    assert_eq!(split_multipart(flood.as_bytes(), "b", usize::MAX).len(), 100_000);
    assert_eq!(split_multipart(flood.as_bytes(), "b", 7).len(), 7);
    // Parsing stops splitting once the part budget is spent.
    let message = format!("Content-Type: multipart/mixed; boundary=b\n\n{flood}");
    assert_eq!(parse(message.as_bytes()).children.len(), MAX_PARTS - 1);
}

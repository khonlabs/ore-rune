use ore_core::Attachment;

use crate::message::ParsedMessage;
use crate::part::MAX_PARTS;
use crate::tnef::testing::Stream;
use crate::transfer::encode_base64_lines;

const TNEF: &str = "Content-Type: application/ms-tnef; name=\"winmail.dat\"\r\n\
                    Content-Disposition: attachment; filename=\"winmail.dat\"";
const SIGNED: &str = "Content-Type: application/pkcs7-mime; smime-type=signed-data; name=smime.p7m\r\n\
                      Content-Disposition: attachment; filename=smime.p7m";
const SAID: &str = "Content-Type: text/plain\r\n\r\nSee attached.";

/// A part with `headers` whose body is `bytes`.
fn holding(headers: &str, bytes: &[u8]) -> String {
    format!("{headers}\r\nContent-Transfer-Encoding: base64\r\n\r\n{}", encode_base64_lines(bytes))
}

fn mixed(parts: &[&str]) -> String {
    let parts: String = parts.iter().map(|part| format!("--b\r\n{part}\r\n")).collect();
    format!("Subject: s\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n{parts}--b--\r\n")
}

/// The files `source` lists: each its part and its name.
fn files(source: &str) -> Vec<(String, String)> {
    let content = ParsedMessage::parse(source.as_bytes()).content();
    let listed = |file: &Attachment| (file.part.clone(), file.name.clone());
    content.attachments.iter().filter(|file| !file.inline).map(listed).collect()
}

fn listed(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|&(part, name)| (part.to_owned(), name.to_owned())).collect()
}

/// The PKCS #7 signature around `message`, as short as one may be.
fn signature_of(message: &[u8]) -> Vec<u8> {
    let element = |tag: u8, inside: &[u8]| [&[tag, 0x80][..], inside, &[0, 0]].concat();
    let id = |last: u8| [6, 9, 0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 1, 7, last];
    let length = u32::try_from(message.len()).unwrap().to_be_bytes();
    let octets = [&[4, 0x84][..], &length, message].concat();
    let held = element(0x30, &[&id(1)[..], &element(0xA0, &octets)].concat());
    let signed = element(0x30, &[&[2, 1, 1, 0x31, 0][..], &held].concat());
    element(0x30, &[&id(2)[..], &element(0xA0, &signed)].concat())
}

#[test]
fn winmail_dat_gives_way_to_the_files_inside_it() {
    let words = Stream::new().html("<p>See attached.</p>");
    let stream = words.file(b"budget.xlsx\0", b"PK").file(b"notes\0", b"hi");
    let source = mixed(&[SAID, &holding(TNEF, &stream.0)]);
    assert_eq!(files(&source), listed(&[("2-1", "budget.xlsx"), ("2-2", "notes")]));

    let content = ParsedMessage::parse(source.as_bytes()).content();
    let bytes: Vec<(&str, &[u8])> = content.files.iter().map(|file| (file.part.as_str(), &file.data[..])).collect();
    assert_eq!(bytes, [("2-1", &b"PK"[..]), ("2-2", b"hi")]);
    let sheet = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
    assert_eq!(content.attachments[0].mime_type, sheet, "from its name");
    assert_eq!((content.body.text.as_deref(), content.body.html), (Some("See attached."), None), "said once");
}

/// Relays and gateways that don't know its type send it as bytes.
#[test]
fn winmail_dat_is_known_by_its_name() {
    let stream = Stream::new().file(b"a.pdf\0", b"%PDF");
    let bytes = "Content-Type: application/octet-stream; name=\"WINMAIL.DAT\"";
    assert_eq!(files(&mixed(&[SAID, &holding(bytes, &stream.0)])), listed(&[("2-1", "a.pdf")]));
    let other = "Content-Type: application/octet-stream; name=\"mail.dat\"";
    assert_eq!(files(&mixed(&[SAID, &holding(other, &stream.0)])), listed(&[("2", "mail.dat")]));
}

#[test]
fn a_container_that_cant_be_read_whole_is_still_a_file() {
    assert_eq!(files(&mixed(&[SAID, &holding(TNEF, b"garbled")])), listed(&[("2", "winmail.dat")]));
    let object = Stream::new().file(b"a.pdf\0", b"%PDF").object();
    assert_eq!(files(&mixed(&[SAID, &holding(TNEF, &object.0)])), listed(&[("2-1", "a.pdf"), ("2", "winmail.dat")]));
}

#[test]
fn the_words_of_winmail_dat_are_shown_when_the_message_has_none() {
    let html = "<p>Hello <img src=\"cid:logo@x\"></p>";
    let stream = Stream::new().html(html).file(b"a.pdf\0", b"%PDF").shown_file("image/png", "logo@x", b"\x89PNG");
    for source in [holding(TNEF, &stream.0), mixed(&[&holding(TNEF, &stream.0)])] {
        let content = ParsedMessage::parse(source.as_bytes()).content();
        assert_eq!(content.body.html.as_deref(), Some(html));
        assert_eq!(content.body.image("logo@x").map(|image| &image.data[..]), Some(&b"\x89PNG"[..]));
        assert_eq!(files(&source), listed(&[("1-1", "a.pdf")]), "a picture the page shows isn’t a file");
    }
}

/// Rich text isn't read: where nothing else says what the message does, its container is there to
/// open elsewhere.
#[test]
fn words_in_rich_text_alone_keep_winmail_dat_listed() {
    let packed = holding(TNEF, &Stream::new().rich_text().file(b"a.pdf\0", b"%PDF").0);
    assert_eq!(files(&mixed(&[&packed])), listed(&[("1-1", "a.pdf"), ("1", "winmail.dat")]));
    assert_eq!(files(&mixed(&[SAID, &packed])), listed(&[("2-1", "a.pdf")]), "said beside it too");
}

#[test]
fn a_type_that_claims_a_file_is_parts_leaves_it_a_file() {
    let stream = Stream::new().shown_file("multipart/mixed", "a@x", b"%PDF");
    assert_eq!(files(&mixed(&[SAID, &holding(TNEF, &stream.0)])), listed(&[("2-1", "attachment")]));
}

#[test]
fn a_message_inside_its_signature_is_shown_with_its_files() {
    let message = mixed(&[SAID, "Content-Type: application/pdf; name=a.pdf\r\n\r\n%PDF"]);
    let content = |source: &str| ParsedMessage::parse(source.as_bytes()).content().body.text;
    let source = format!("Subject: s\r\n{}", holding(SIGNED, &signature_of(message.as_bytes())));
    assert_eq!(content(&source).as_deref(), Some("See attached."));
    assert_eq!(files(&source), listed(&[("1-1.2", "a.pdf"), ("1", "smime.p7m")]), "all that says it is signed");

    let source = mixed(&[SAID, &holding(SIGNED, b"encrypted")]);
    assert_eq!(files(&source), listed(&[("2", "smime.p7m")]));
}

#[test]
fn what_is_unpacked_counts_towards_the_most_parts_of_a_message() {
    let flood = (0..2 * MAX_PARTS).fold(Stream::new(), |stream, _| stream.file(b"a\0", b"a"));
    let packed = holding(TNEF, &flood.0);
    let source = mixed(&[SAID, &packed, &packed, &packed]);
    let files = files(&source);
    assert!(files.len() <= MAX_PARTS, "{} files", files.len());
    assert!(files.contains(&("2".to_owned(), "winmail.dat".to_owned())), "it holds more than is listed");

    let parts: String = (0..2 * MAX_PARTS).map(|_| "--b\r\n\r\nx\r\n").collect();
    let message = format!("Content-Type: multipart/mixed; boundary=b\r\n\r\n{parts}--b--\r\n");
    let packed = holding(SIGNED, &signature_of(message.as_bytes()));
    let parsed = mixed(&[SAID, &packed, &packed, &packed]);
    let count = ParsedMessage::parse(parsed.as_bytes()).root().count();
    assert!(count <= MAX_PARTS + 6, "{count} parts, the containers of three signatures with them");
}

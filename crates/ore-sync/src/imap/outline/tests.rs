use ore_imap::Disposition;
use ore_mime::message::ParsedMessage;
use ore_mime::transfer::encode_base64_lines;

use super::*;

fn pairs(list: &[(&str, &str)]) -> Vec<(String, Vec<u8>)> {
    list.iter().map(|(name, value)| ((*name).to_owned(), value.as_bytes().to_vec())).collect()
}

fn single(mime_type: &str, params: &[(&str, &str)], encoding: &str, size: u64) -> Single {
    Single {
        mime_type: mime_type.to_owned(),
        params: pairs(params),
        id: None,
        encoding: encoding.to_owned(),
        size,
        disposition: None,
    }
}

/// `outline` with every size taken out: a structure's sizes are estimates, compared apart.
fn without_sizes(outline: Outline) -> Outline {
    match outline {
        Outline::Multipart { subtype, start, parts } => {
            Outline::Multipart { subtype, start, parts: parts.into_iter().map(without_sizes).collect() }
        }
        Outline::Leaf(leaf) => Outline::Leaf(Leaf { size: 0, ..leaf }),
    }
}

/// A message's outline from its BODYSTRUCTURE is the one ore-mime reads from the message whole.
#[test]
fn a_structure_outlines_as_the_message_read_whole_does() {
    let file = encode_base64_lines(&[7; 3_000]);
    let source = format!(
        "Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: multipart/related; boundary=r; \
         start=\"<page@x>\"\r\n\r\n--r\r\nContent-Type: text/html; charset=utf-8\r\nContent-ID: <page@x>\r\n\r\n\
         <p>Hi <img src=\"cid:logo@x\"></p>\r\n--r\r\nContent-Type: image/png\r\nContent-ID: <logo@x>\r\n\
         Content-Transfer-Encoding: base64\r\n\r\n{file}\r\n--r--\r\n--b\r\nContent-Type: application/pdf; \
         name=\"=?UTF-8?B?4Lij4Liy4Lii4LiH4Liy4LiZ?=.pdf\"\r\nContent-Disposition: attachment; \
         filename*=utf-8''%E0%B8%81.pdf\r\nContent-Transfer-Encoding: base64\r\n\r\n{file}\r\n--b--\r\n"
    );
    let encoded = (file.len() + 2) as u64;
    let structure = Structure::Multipart {
        subtype: "mixed".to_owned(),
        params: pairs(&[("BOUNDARY", "b")]),
        parts: vec![
            Structure::Multipart {
                subtype: "related".to_owned(),
                params: pairs(&[("boundary", "r"), ("start", "<page@x>")]),
                parts: vec![
                    Structure::Single(Single {
                        id: Some("<page@x>".to_owned()),
                        ..single("text/html", &[("CHARSET", "utf-8")], "7bit", 36)
                    }),
                    Structure::Single(Single {
                        id: Some("<logo@x>".to_owned()),
                        ..single("image/png", &[], "base64", encoded)
                    }),
                ],
            },
            Structure::Single(Single {
                disposition: Some(Disposition {
                    value: "attachment".to_owned(),
                    params: pairs(&[("FILENAME*", "utf-8''%E0%B8%81.pdf")]),
                }),
                ..single("application/pdf", &[("NAME", "=?UTF-8?B?4Lij4Liy4Lii4LiH4Liy4LiZ?=.pdf")], "base64", encoded)
            }),
        ],
    };
    let whole = ParsedMessage::parse(source.as_bytes()).root().outline();
    assert_eq!(without_sizes(outline(&structure)), without_sizes(whole));
}

/// Older Thai mail names its files in raw TIS-620, neither an encoded word nor RFC 2231.
#[test]
fn a_file_named_in_raw_thai_is_listed_under_its_name() {
    let name = b"\xE3\xBA\xE0\xCA\xB9\xCD\xC3\xD2\xA4\xD2.pdf".to_vec();
    let named = |single: Single| {
        let Outline::Leaf(leaf) = outline(&Structure::Single(single)) else { panic!("one part") };
        leaf.filename
    };
    let file = single("application/pdf", &[], "base64", 100);
    let by_type = Single { params: vec![("NAME".to_owned(), name.clone())], ..file.clone() };
    assert_eq!(named(by_type).as_deref(), Some("ใบเสนอราคา.pdf"));
    let disposition = Disposition { value: "attachment".to_owned(), params: vec![("FILENAME".to_owned(), name)] };
    assert_eq!(named(Single { disposition: Some(disposition), ..file }).as_deref(), Some("ใบเสนอราคา.pdf"));
}

#[test]
fn a_message_of_one_part_is_part_one() {
    let structure = Structure::Single(single("text/plain", &[("charset", "us-ascii")], "7bit", 12));
    let Outline::Leaf(leaf) = outline(&structure) else { panic!("one part is a leaf") };
    assert_eq!(leaf.part_id, "1");
    assert!(part(&structure, "1").is_some());
    assert!(part(&structure, "2").is_none());
    assert!(part(&structure, "1.1").is_none());
}

#[test]
fn parts_are_found_by_the_ids_imap_gives_them() {
    let structure = Structure::Multipart {
        subtype: "mixed".to_owned(),
        params: Vec::new(),
        parts: vec![
            Structure::Multipart {
                subtype: "alternative".to_owned(),
                params: Vec::new(),
                parts: vec![
                    Structure::Single(single("text/plain", &[], "7bit", 1)),
                    Structure::Single(single("text/html", &[], "quoted-printable", 2)),
                ],
            },
            Structure::Single(single("image/png", &[], "base64", 3)),
        ],
    };
    let found = |id: &str| part(&structure, id).map(|single| single.mime_type.as_str());
    assert_eq!(found("1.2"), Some("text/html"));
    assert_eq!(found("2"), Some("image/png"));
    assert_eq!(found("1"), None, "a multipart is no part to read");
    assert_eq!(found("3"), None);
    assert_eq!(found("0"), None);
    assert_eq!(found("x"), None);
}

#[test]
fn base64_is_counted_as_what_it_decodes_to() {
    for size in [0, 1, 57, 58, 3_000, 100_000] {
        let encoded = encode_base64_lines(&vec![1; size]);
        let structure = Structure::Single(single("image/png", &[], "BASE64", encoded.len() as u64));
        let Outline::Leaf(leaf) = outline(&structure) else { panic!("one part is a leaf") };
        assert!(leaf.size.abs_diff(size) <= 2, "{size} counted as {}", leaf.size);
    }
}

#[test]
fn flags_are_read_and_written_as_imap_keeps_them() {
    let written = ["\\SEEN".to_owned(), "$forwarded".to_owned(), "$Junk".to_owned(), "\\Recent".to_owned()];
    assert_eq!(flags(&written), Flags::SEEN.union(Flags::FORWARDED));
    let all = [Flags::SEEN, Flags::FLAGGED, Flags::ANSWERED, Flags::FORWARDED, Flags::DRAFT]
        .into_iter()
        .fold(Flags::empty(), Flags::union);
    let names: Vec<String> = flag_names(all).into_iter().map(str::to_owned).collect();
    assert_eq!(flags(&names), all);
    assert!(flag_names(Flags::empty()).is_empty());
}

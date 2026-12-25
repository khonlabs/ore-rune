use super::{Disposition, Parameters, Single, Structure, structure};
use crate::Error;
use crate::parse::Cursor;
use crate::reader::read_response;
use crate::response::{Data, Response};
use crate::testing::parse;

/// What `written` describes, read to its end.
fn read(written: &str) -> Result<Structure, Error> {
    let received = read_response(&mut format!("{written}\r\n").as_bytes())?;
    let mut cursor = Cursor::new(&received.line, received.literals);
    let structure = structure(&mut cursor)?;
    assert!(cursor.at_end(), "read whole: {written}");
    Ok(structure)
}

fn pairs(list: &[(&str, &str)]) -> Parameters {
    list.iter().map(|(name, value)| ((*name).to_owned(), value.as_bytes().to_vec())).collect()
}

fn single(structure: &Structure) -> &Single {
    match structure {
        Structure::Single(single) => single,
        Structure::Multipart { .. } => panic!("one part, not {structure:?}"),
    }
}

#[test]
fn a_text_message_is_one_part() {
    let structure = read(r#"("TEXT" "PLAIN" ("CHARSET" "US-ASCII") NIL NIL "7BIT" 3028 92)"#).unwrap();
    assert_eq!(
        structure,
        Structure::Single(Single {
            mime_type: "text/plain".to_owned(),
            params: pairs(&[("CHARSET", "US-ASCII")]),
            id: None,
            encoding: "7bit".to_owned(),
            size: 3028,
            disposition: None,
        })
    );
}

#[test]
fn a_message_with_versions_and_a_file_nests_its_parts_in_order() {
    let structure = read(concat!(
        r#"((("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "QUOTED-PRINTABLE" 1234 30 NIL NIL NIL)"#,
        r#"("TEXT" "HTML" ("CHARSET" "UTF-8") NIL NIL "QUOTED-PRINTABLE" 5678 100 NIL NIL NIL)"#,
        r#" "ALTERNATIVE" ("BOUNDARY" "b1") NIL NIL)"#,
        r#"("APPLICATION" "PDF" ("NAME" "report.pdf") "<att1@x>" NIL "BASE64" 10240 NIL"#,
        r#" ("ATTACHMENT" ("FILENAME" "report.pdf")) NIL) "MIXED" ("BOUNDARY" "b0") NIL NIL)"#,
    ))
    .unwrap();

    let Structure::Multipart { subtype, params, parts } = &structure else { panic!("{structure:?}") };
    assert_eq!((subtype.as_str(), params), ("mixed", &pairs(&[("BOUNDARY", "b0")])));
    let Structure::Multipart { subtype, parts: versions, .. } = &parts[0] else { panic!("{:?}", parts[0]) };
    assert_eq!(subtype, "alternative");
    assert_eq!(single(&versions[0]).mime_type, "text/plain");
    assert_eq!(single(&versions[1]).encoding, "quoted-printable");
    assert_eq!(
        single(&parts[1]),
        &Single {
            mime_type: "application/pdf".to_owned(),
            params: pairs(&[("NAME", "report.pdf")]),
            id: Some("<att1@x>".to_owned()),
            encoding: "base64".to_owned(),
            size: 10240,
            disposition: Some(Disposition {
                value: "attachment".to_owned(),
                params: pairs(&[("FILENAME", "report.pdf")])
            }),
        }
    );
}

#[test]
fn an_attached_message_is_a_file_whose_insides_are_passed_over() {
    let structure = read(concat!(
        r#"(("TEXT" "PLAIN" NIL NIL NIL "7BIT" 10 1)"#,
        r#"("MESSAGE" "RFC822" NIL NIL NIL "7BIT" 500"#,
        r#" ("Mon, 7 Feb 1994 21:52:25 -0800" "Hi" (("Ann" NIL "ann" "x.example")) NIL NIL NIL NIL NIL NIL "<m@x>")"#,
        r#" ("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT" 20 2) 12"#,
        r#" NIL ("INLINE" NIL) NIL) "MIXED")"#,
    ))
    .unwrap();

    let Structure::Multipart { parts, params, .. } = &structure else { panic!("{structure:?}") };
    assert!(params.is_empty(), "a server may leave the extension data out");
    assert_eq!(single(&parts[0]).params, []);
    let attached = single(&parts[1]);
    assert_eq!((attached.mime_type.as_str(), attached.size), ("message/rfc822", 500));
    assert_eq!(attached.disposition, Some(Disposition { value: "inline".to_owned(), params: Vec::new() }));
}

#[test]
fn an_attached_message_to_several_people_in_several_versions_is_passed_over_too() {
    // Two addresses, and two parts, with no space between them, as RFC 3501 writes them.
    let structure = read(concat!(
        r#"("MESSAGE" "RFC822" NIL NIL NIL "7BIT" 900"#,
        r#" (NIL "Hi" (("Ann" NIL "ann" "x.example")) NIL NIL"#,
        r#" ((NIL NIL "bo" "x.example")(NIL NIL "cy" "x.example")) NIL NIL NIL "<m@x>")"#,
        r#" (("TEXT" "PLAIN" NIL NIL NIL "7BIT" 20 2)("TEXT" "HTML" NIL NIL NIL "7BIT" 40 2) "ALTERNATIVE") 12"#,
        r#" NIL ("ATTACHMENT" ("FILENAME" "hi.eml")) NIL)"#,
    ))
    .unwrap();
    let attached = single(&structure);
    assert_eq!((attached.mime_type.as_str(), attached.size), ("message/rfc822", 900));
    assert_eq!(attached.disposition.as_ref().unwrap().params, pairs(&[("FILENAME", "hi.eml")]));
}

#[test]
fn the_shorter_form_reads_the_same_without_a_disposition() {
    let line = "* 3 FETCH (BODY (\"TEXT\" \"PLAIN\" (\"CHARSET\" \"UTF-8\") NIL NIL \"7BIT\" 10 1))\r\n";
    let Ok(Response::Untagged(Data::Fetch(fetch))) = parse(line.as_bytes()) else { panic!("a FETCH") };
    let structure = fetch.structure().unwrap();
    assert_eq!(single(structure).mime_type, "text/plain");
    assert_eq!(single(structure).disposition, None);
}

#[test]
fn what_servers_write_loosely_is_read_as_they_mean_it() {
    // A space between parts, no encoding, a name in a literal, encoded the RFC 2231 way.
    let structure = read(concat!(
        r#"(("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL NIL 10 1)"#,
        " (\"IMAGE\" \"PNG\" NIL \"<logo@x>\" NIL \"BASE64\" 100 NIL (\"inline\" (\"FILENAME*\" {20}\r\nutf-8''%E0%B8%81.png)))",
        r#" "RELATED" ("TYPE" "text/html" "START" "<root@x>") NIL NIL "extra" (1 2))"#,
    ))
    .unwrap();

    let Structure::Multipart { parts, params, .. } = &structure else { panic!("{structure:?}") };
    assert_eq!(params[1], ("START".to_owned(), b"<root@x>".to_vec()));
    assert_eq!(single(&parts[0]).encoding, "7bit");
    let image = single(&parts[1]);
    assert_eq!(
        image.disposition,
        Some(Disposition { value: "inline".to_owned(), params: pairs(&[("FILENAME*", "utf-8''%E0%B8%81.png")]) })
    );
}

#[test]
fn a_list_may_end_past_a_space() {
    // iCloud, where parameters would come.
    let structure = read(concat!(
        r#"(("TEXT" "PLAIN" ("CHARSET" "UTF-8" ) NIL NIL "7BIT" 10 1 NIL NIL )"#,
        r#"("IMAGE" "PNG" NIL NIL NIL "BASE64" 100 NIL ("inline" ) NIL ) "MIXED" )"#,
    ))
    .unwrap();
    let Structure::Multipart { subtype, params, parts } = &structure else { panic!("{structure:?}") };
    assert_eq!((subtype.as_str(), params.len()), ("mixed", 0));
    assert_eq!(single(&parts[0]).params, pairs(&[("CHARSET", "UTF-8")]));
    assert_eq!(single(&parts[1]).disposition.as_ref().unwrap().value, "inline");
}

#[test]
fn quotes_a_server_left_in_a_name_are_the_names() {
    let structure = read(concat!(
        r#"("APPLICATION" "PDF" ("NAME" "The "big" one.pdf") "<"a b"@x>" NIL "BASE64" 100 NIL"#,
        r#" ("ATTACHMENT" ("FILENAME" "Quote for "Acme" 2026.pdf")) NIL)"#,
    ))
    .unwrap();
    let part = single(&structure);
    assert_eq!(part.params, pairs(&[("NAME", r#"The "big" one.pdf"#)]));
    assert_eq!(part.id.as_deref(), Some(r#"<"a b"@x>"#));
    assert_eq!(part.disposition.as_ref().unwrap().params, pairs(&[("FILENAME", r#"Quote for "Acme" 2026.pdf"#)]));
}

#[test]
fn what_a_server_leaves_out_past_the_size_costs_itself_alone() {
    let attachment = Some(Disposition { value: "attachment".to_owned(), params: pairs(&[("FILENAME", "a.eml")]) });
    let says = r#"NIL ("ATTACHMENT" ("FILENAME" "a.eml")) NIL"#;
    for written in [
        // Text whose lines weren't counted, and an attached message that couldn't be read.
        format!(r#"("TEXT" "PLAIN" NIL NIL NIL "7BIT" 10 {says})"#),
        format!(r#"("MESSAGE" "RFC822" NIL NIL NIL "7BIT" 10 {says})"#),
        format!(r#"("MESSAGE" "RFC822" NIL NIL NIL "7BIT" 10 NIL NIL 0 {says})"#),
        format!(r#"("APPLICATION" "PDF" NIL NIL NIL "7BIT" NIL {says})"#),
    ] {
        assert_eq!(single(&read(&written).unwrap()).disposition, attachment, "{written}");
    }
    let unsaid = read(r#"("TEXT" "PLAIN" NIL NIL NIL "7BIT" 10 1 NIL "inline" NIL)"#).unwrap();
    assert_eq!(single(&unsaid).disposition, None);
}

#[test]
fn a_part_whose_type_a_server_cannot_say_is_plain_text() {
    // Dovecot, of `Content-Type: ;;; what` and of `Content-Type: text`.
    for written in [
        r#"("" "" NIL NIL NIL "7bit" 8)"#,
        r#"("text" "" NIL NIL NIL "7bit" 8 1 NIL NIL NIL NIL)"#,
        r#"(NIL NIL NIL NIL NIL "7bit" 8)"#,
    ] {
        assert_eq!(single(&read(written).unwrap()).mime_type, "text/plain", "{written}");
    }
}

#[test]
fn parts_nested_past_any_mail_program_are_refused() {
    let leaf = r#"("TEXT" "PLAIN" NIL NIL NIL "7BIT" 1 1)"#;
    let deep = format!("{}{leaf}{}", "(".repeat(40), r#" "MIXED")"#.repeat(40));
    assert!(matches!(read(&deep), Err(Error::Garbled(_))));
}

#[test]
fn a_part_cut_short_is_garbled() {
    assert!(matches!(read(r#"("TEXT" "PLAIN" ("CHARSET" "UTF-8") NIL NIL "7BIT")"#), Err(Error::Garbled(_))));
    assert!(matches!(read(r#"("TEXT" "PLAIN" ("CHARSET") NIL NIL "7BIT" 1 1)"#), Err(Error::Garbled(_))));
}

/// Older Thai mail names its files in raw TIS-620, and a server hands the bytes on as they are.
#[test]
fn a_name_in_no_charset_the_server_says_is_kept_as_its_bytes() {
    // "ใบเสนอราคา.pdf" in TIS-620.
    let name = b"\xE3\xBA\xE0\xCA\xB9\xCD\xC3\xD2\xA4\xD2.pdf";
    let mut line = b"* 3 FETCH (UID 7 BODYSTRUCTURE (\"APPLICATION\" \"PDF\" (\"NAME\" {14}\r\n".to_vec();
    line.extend_from_slice(name);
    line.extend_from_slice(b") NIL NIL \"BASE64\" 100 NIL NIL NIL))\r\n");
    let Ok(Response::Untagged(Data::Fetch(fetch))) = parse(&line) else { panic!("a FETCH") };
    let params = &single(fetch.structure().unwrap()).params;
    assert_eq!(params, &[("NAME".to_owned(), name.to_vec())]);
}

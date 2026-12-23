use super::testing::{BINARY, NARROW, NUMBER, OBJECT, Stream, WIDE, one, sized, wide};
use super::*;

/// `outer` with the message `inner` attached: the interface IID_IMessage, then its stream.
fn attaching(outer: Stream, inner: &Stream) -> Stream {
    let interface = [7, 3, 2, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];
    let object = one(&[&interface[..], &inner.0].concat());
    outer.attachment().properties(&[(OBJECT, property::ATTACHED, object)])
}

fn names<'a>(contents: &'a Contents) -> Vec<&'a str> {
    contents.files.iter().map(|file| file.name.as_deref().unwrap_or_default()).collect()
}

#[test]
fn files_are_read_with_their_names_and_bytes() {
    let stream = Stream::new().file(b"AUTHORS\0", b"Mark Simpson\n").file(b"README\0", b"");
    let contents = read(&stream.0).unwrap();
    assert_eq!(names(&contents), ["AUTHORS", "README"]);
    assert_eq!(contents.files[0].data, b"Mark Simpson\n");
    assert_eq!(contents.files[1].data, b"", "an empty file is a file");
    assert_eq!((contents.words, contents.leaves_out), (None, false));
}

#[test]
fn a_file_goes_by_its_whole_name_in_any_script() {
    let named = |list: &[(u16, u16, Vec<u8>)]| {
        let stream = Stream::new()
            .attribute(attribute::OEM_CODE_PAGE, &[874_u32.to_le_bytes(), [0; 4]].concat())
            .file(b"BUDGET~1.XLS\0", b"x")
            .properties(list);
        read(&stream.0).unwrap().files.remove(0).name
    };
    assert_eq!(named(&[]).as_deref(), Some("BUDGET~1.XLS"));
    assert_eq!(
        named(&[
            (WIDE, property::FILE_NAME, one(&wide("งบปร~1.XLS"))),
            (WIDE, property::LONG_FILE_NAME, one(&wide("งบประมาณปี 2570.xlsx"))),
        ])
        .as_deref(),
        Some("งบประมาณปี 2570.xlsx")
    );
    let (thai, ..) = encoding_rs::WINDOWS_874.encode("งบประมาณ.xlsx");
    let narrow = [(NARROW, property::LONG_FILE_NAME, one(&[&thai[..], &[0]].concat()))];
    assert_eq!(named(&narrow).as_deref(), Some("งบประมาณ.xlsx"), "in the code page the stream names");
}

#[test]
fn a_file_with_no_name_but_the_short_one_goes_by_that() {
    let short = [(WIDE, property::FILE_NAME, one(&wide("NOTE.TXT")))];
    let stream = Stream::new().attachment().attribute(attribute::DATA, b"x").properties(&short);
    assert_eq!(names(&read(&stream.0).unwrap()), ["NOTE.TXT"]);
}

#[test]
fn a_file_says_its_type_and_what_the_page_shows_it_by() {
    let stream = Stream::new().shown_file("image/png", "image001.png@01D4", b"\x89PNG");
    let contents = read(&stream.0).unwrap();
    let file = &contents.files[0];
    assert_eq!(file.data, b"\x89PNG", "held among the properties, not as the attachment’s data");
    assert_eq!(file.mime_type.as_deref(), Some("image/png"));
    assert_eq!(file.content_id.as_deref(), Some("image001.png@01D4"));
}

#[test]
fn the_words_are_its_html_or_else_its_text() {
    let words = |list: &[(u16, u16, Vec<u8>)]| {
        let stream = Stream::new().attribute(attribute::BODY, b"Old text\0").message_properties(list);
        read(&stream.0).unwrap().words
    };
    let plain = (WIDE, property::BODY, one(&wide("สวัสดี")));
    let html = (BINARY, property::HTML, one("<p>สวัสดี</p>".as_bytes()));
    let utf8 = (NUMBER, property::INTERNET_CODE_PAGE, 65001_u32.to_le_bytes().to_vec());
    assert_eq!(words(&[]), Some(Words::Plain("Old text".to_owned())));
    assert_eq!(words(std::slice::from_ref(&plain)), Some(Words::Plain("สวัสดี".to_owned())));
    assert_eq!(words(&[plain, html, utf8]), Some(Words::Html("<p>สวัสดี</p>".to_owned())));

    let rich = Stream::new().rich_text();
    assert_eq!(read(&rich.0).unwrap().words, Some(Words::Rich), "said to be there, not read");
    let both = rich.attribute(attribute::BODY, b"Text\0");
    assert_eq!(read(&both.0).unwrap().words, Some(Words::Plain("Text".to_owned())));
}

#[test]
fn properties_of_every_shape_are_passed_over_on_the_way() {
    let named = |name: &[u8]| [&[0; 16][..], name].concat();
    let list = [
        (0x0002, 0x0001, vec![1, 0, 0, 0]),
        (0x0040, 0x0002, vec![0; 8]),
        (0x0048, 0x0003, vec![0; 16]),
        (0x1003, 0x0004, [&2_u32.to_le_bytes()[..], &[0; 8]].concat()),
        (0x101F, 0x0005, [&2_u32.to_le_bytes()[..], &sized(&wide("one")), &sized(&wide("two"))].concat()),
        (WIDE, 0x0006, 0_u32.to_le_bytes().to_vec()),
        (NUMBER, 0x8001, [named(&[&[0; 4][..], &[9, 0, 0, 0]].concat()), vec![1, 0, 0, 0]].concat()),
        (WIDE, 0x8002, [named(&[&[1, 0, 0, 0][..], &sized(&wide("Key"))].concat()), one(&wide("x"))].concat()),
        (WIDE, property::LONG_FILE_NAME, one(&wide("last.pdf"))),
    ];
    let stream = Stream::new().file(b"A.PDF\0", b"x").properties(&list);
    assert_eq!(names(&read(&stream.0).unwrap()), ["last.pdf"]);
}

#[test]
fn an_object_or_a_link_is_said_to_be_left_out() {
    let object = Stream::new().file(b"a.txt\0", b"a").object().attribute(attribute::DATA, b"how it looks");
    let contents = read(&object.0).unwrap();
    assert_eq!((names(&contents), contents.leaves_out), (vec!["a.txt"], true));

    let link = Stream::new().attachment().attribute(attribute::TITLE, b"on a share.doc\0");
    let contents = read(&link.0).unwrap();
    assert_eq!((contents.files, contents.leaves_out), (Vec::new(), true));
}

#[test]
fn the_files_of_an_attached_message_are_read_but_not_what_it_says() {
    let inner = Stream::new().attribute(attribute::BODY, b"Inside\0").file(b"inner.pdf\0", b"%PDF");
    let outer = attaching(Stream::new().file(b"outer.pdf\0", b"%PDF"), &inner);
    let contents = read(&outer.0).unwrap();
    assert_eq!(names(&contents), ["outer.pdf", "inner.pdf"]);
    assert_eq!((contents.words, contents.leaves_out), (None, true));
}

#[test]
fn what_came_before_a_stream_was_cut_is_kept() {
    let first = Stream::new().file(b"first.txt\0", b"whole");
    let whole = first.clone().file(b"second.txt\0", b"cut short");
    let contents = read(&whole.0[..whole.0.len() - 6]).unwrap();
    assert_eq!(names(&contents), ["first.txt"]);
    assert!(contents.leaves_out);
}

#[test]
fn a_wrong_checksum_and_padding_at_the_end_take_nothing_away() {
    let mut stream = Stream::new().file(b"a.txt\0", b"abc");
    *stream.0.last_mut().unwrap() ^= 0xFF;
    stream.0.extend_from_slice(b"\0\0\r\n\r\n");
    let contents = read(&stream.0).unwrap();
    assert_eq!((names(&contents), contents.leaves_out), (vec!["a.txt"], false));
}

#[test]
fn what_is_no_stream_is_not_read() {
    assert_eq!(read(b""), None);
    assert_eq!(read(b"%PDF-1.4"), None);
    assert_eq!(read(&Stream::new().0[..5]), None, "cut inside its key");
}

/// Every cut, and every byte turned to what a length or a count makes the most of, is read without
/// a panic.
#[test]
fn a_garbled_stream_is_read_as_far_as_it_goes() {
    let inner = Stream::new().file(b"inner.txt\0", b"abc");
    let outer = Stream::new().html("<p>Hello</p>").file(b"a.txt\0", b"abc").properties(&[(
        WIDE,
        property::LONG_FILE_NAME,
        one(&wide("long.txt")),
    )]);
    let stream = attaching(outer, &inner);
    for at in 0..stream.0.len() {
        read(&stream.0[..at]);
        for byte in [0x00, 0x7F, 0xFF] {
            let mut garbled = stream.0.clone();
            garbled[at] = byte;
            read(&garbled);
        }
    }
}

#[test]
fn hostile_streams_are_read_in_linear_time() {
    let endless = |list: Vec<u8>| Stream::new().attachment().attribute(attribute::PROPERTIES, &list);
    let repeated = |unit: &[u8]| [&u32::MAX.to_le_bytes()[..], &unit.repeat(1_000_000 / unit.len())].concat();
    // Four billion properties, then one with four billion values, none of them there.
    read(&endless(repeated(&[0])).0);
    read(&endless(repeated(&[3, 0, 1, 0, 0, 0, 0, 0])).0);
    read(&endless([&1_u32.to_le_bytes()[..], &[0x1F, 0x10, 1, 0], &repeated(&[0; 4])].concat()).0);

    let flood = (0..100_000).fold(Stream::new(), |stream, _| stream.file(b"a\0", b"a"));
    let contents = read(&flood.0).unwrap();
    assert_eq!((contents.files.len(), contents.leaves_out), (MAX_FILES, true));

    let deep = Stream::new().file(b"deep.txt\0", b"x");
    let nested = (0..=MAX_DEPTH).fold(deep, |inner, _| attaching(Stream::new(), &inner));
    let contents = read(&nested.0).unwrap();
    assert_eq!((contents.files, contents.leaves_out), (Vec::new(), true), "too deep to be sent by anyone");
}

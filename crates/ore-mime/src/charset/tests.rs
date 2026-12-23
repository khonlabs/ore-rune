use super::*;

/// "ทดสอบ 12" in TIS-620.
const TIS620: [u8; 8] = [0xB7, 0xB4, 0xCA, 0xCD, 0xBA, 0x20, 0x31, 0x32];

#[test]
fn labels_are_read_as_browsers_read_them() {
    assert_eq!(decode(&TIS620[..5], Some("TIS-620")), "ทดสอบ");
    assert_eq!(decode(&TIS620[..5], Some("\"windows-874\"")), "ทดสอบ");
    assert_eq!(decode(&TIS620[..5], Some("iso-8859-11")), "ทดสอบ");
    // Mail labeled Latin-1 uses windows-1252's curly quotes and euro sign.
    assert_eq!(decode(&[0x93, 0x68, 0x69, 0x94, 0x20, 0x80], Some("iso-8859-1")), "\u{201C}hi\u{201D} \u{20AC}");
    assert_eq!(decode("สวัสดี".as_bytes(), Some("UTF-8")), "สวัสดี");
}

#[test]
fn thai_mislabeled_or_unlabeled_reads_as_thai() {
    for label in [Some("us-ascii"), None, Some("utf-8"), Some("x-unknown")] {
        assert_eq!(decode(&TIS620, label), "ทดสอบ 12", "{label:?}");
    }
}

/// Text cut anywhere reads up to the last character the cut left whole, in any charset.
#[test]
fn text_cut_short_leaves_out_the_character_it_halved() {
    let thai = "สวัสดี".as_bytes();
    for cut in 1..thai.len() {
        let start = decode_start(&thai[..cut], Some("utf-8"));
        assert!("สวัสดี".starts_with(&start) && start.len() + 3 > cut, "cut {cut}: {start:?}");
        assert_eq!(decode_start(&thai[..cut], None), start, "cut {cut} unlabeled");
    }
    let shift_jis = [0x82, 0xa0, 0x82, 0xa2]; // あい
    assert_eq!(decode_start(&shift_jis[..3], Some("shift_jis")), "あ");
    let windows_874 = [0xCA, 0xC7, 0xD1, 0xCA, 0xB4, 0xD5]; // สวัสดี, one byte a character
    assert_eq!(decode_start(&windows_874[..5], Some("tis-620")), "สวัสด");
    assert_eq!(decode_start(&windows_874[..5], None), "สวัสด");
    assert_eq!(decode_start(b"", Some("utf-8")), "");
}

/// windows-874 has the curly quotes, dashes and "…" of windows-1252 at the same bytes, and Word
/// types them into Thai.
#[test]
fn thai_with_typographic_marks_reads_as_thai() {
    // รายงาน – สรุป…
    let bytes = [0xC3, 0xD2, 0xC2, 0xA7, 0xD2, 0xB9, 0x20, 0x96, 0x20, 0xCA, 0xC3, 0xD8, 0xBB, 0x85];
    for label in [Some("windows-874"), None, Some("us-ascii"), Some("cp874"), Some("x-windows-874"), Some("MS874")] {
        assert_eq!(decode(&bytes, label), "รายงาน – สรุป…", "{label:?}");
    }
}

/// "utf-16" alone says neither order, and browsers read it as the one Windows writes (RFC 2781
/// leaves it to the mark).
#[test]
fn a_byte_order_mark_says_more_than_the_label() {
    let big_endian: Vec<u8> = "\u{FEFF}สวัสดี".encode_utf16().flat_map(u16::to_be_bytes).collect();
    assert_eq!(decode(&big_endian, Some("utf-16")), "สวัสดี");
    assert_eq!(decode("\u{FEFF}สวัสดี".as_bytes(), Some("iso-8859-1")), "สวัสดี");
}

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

/// A letter the label's charset hasn't, a vendor's own or a byte gone wrong, costs that letter alone.
#[test]
fn a_bad_byte_in_labeled_text_keeps_the_rest() {
    let shift_jis = [0x82, 0xa0].repeat(20); // あ
    let text = [&shift_jis[..], &[0xFF], &shift_jis[..]].concat();
    let read = decode(&text, Some("shift_jis"));
    assert_eq!(read.matches('あ').count(), 40, "{read}");
    // Text that is something else altogether is read as that.
    assert_eq!(decode("สวัสดีครับ".as_bytes(), Some("shift_jis")), "สวัสดีครับ");
    assert_eq!(decode("สวัสดีครับ".as_bytes(), Some("iso-8859-1")), "สวัสดีครับ");
}

/// Each encoded word in ISO-2022-JP ends back in ASCII (RFC 2047 §3), so joined they switch there and
/// away with nothing said between, which a browser's decoder takes for an error.
#[test]
fn japanese_reads_whatever_switches_it_makes() {
    let word = |text: &[u8]| [b"\x1b$B", text, b"\x1b(B"].concat();
    let joined = [word(b";3EDB@"), word(b"O:")].concat();
    assert_eq!(decode(&joined, Some("ISO-2022-JP")), "山田太郎");
    assert_eq!(decode_start(&joined[..joined.len() - 4], Some("ISO-2022-JP")), "山田太");
    let odd = [&joined[..], b" \x1b$(D0!\x1b(B ok"].concat(); // JIS X 0212, which browsers don't read
    assert!(decode(&odd, Some("ISO-2022-JP")).starts_with("山田太郎 "));
    // The label is wrong: the text is UTF-8.
    assert_eq!(decode("山田".as_bytes(), Some("ISO-2022-JP")), "山田");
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
        assert_eq!(decode_start(&thai[..cut], Some("iso-8859-1")), start, "cut {cut} mislabeled");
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

use super::*;

#[test]
fn a_byte_order_mark_says_what_the_text_is() {
    let utf16 = |unit: fn(u16) -> [u8; 2]| "\u{FEFF}ยอด".encode_utf16().flat_map(unit).collect::<Vec<u8>>();
    for marked in [utf16(u16::to_le_bytes), utf16(u16::to_be_bytes), "\u{FEFF}ยอด".as_bytes().to_vec()] {
        assert_eq!(decode_unlabeled(&marked), "ยอด", "without the mark: {marked:X?}");
    }
}

#[test]
fn a_stray_bad_byte_in_utf8_keeps_the_rest() {
    let bytes = ["สวัสดี ".as_bytes(), &[0xFF], " ครับ".as_bytes()].concat();
    assert_eq!(decode_unlabeled(&bytes), "สวัสดี \u{FFFD} ครับ");
}

#[test]
fn utf8_with_a_few_bad_bytes_stays_utf8() {
    let thai = "สวัสดีครับ".as_bytes();
    assert!(reads_as_utf8(&[&thai[..6], &[0xFF], &thai[6..]].concat()));
    assert!(reads_as_utf8(&thai[..thai.len() - 2]));
}

#[test]
fn western_text_with_accents_is_not_taken_for_thai() {
    let latin1 = |text: &str| text.chars().map(|c| u8::try_from(u32::from(c)).unwrap()).collect::<Vec<_>>();
    for text in [
        "café Müller",
        "Confirmação de inscrição",
        "Informações",
        "Ações e informações",
        "INFORMAÇÃO",
        "São Paulo",
        "Gemäß",
        "Größe",
        "créée",
        "Ça va",
        "CAFÉ",
        "Malmö",
        "Señor",
        "naïve",
        "Ærø",
    ] {
        let bytes = latin1(text);
        assert!(!looks_thai(&bytes), "{text}");
        assert_eq!(decode_unlabeled(&bytes), text);
    }
}

/// TIS-620 bytes can pair into valid two-byte UTF-8 ("ҡ", "Ԩ"), which must not outnumber the bad
/// bytes.
#[test]
fn short_thai_reads_as_thai_not_utf8() {
    for tis620 in [
        &[0xC5, 0xD2, 0xA1, 0xD4, 0xA8][..],               // ลากิจ
        &[0xCA, 0xD3, 0xB9, 0xD1, 0xA1, 0xA7, 0xD2, 0xB9], // สำนักงาน
        &[0xCA, 0xD3, 0xA4, 0xD1, 0xAD],                   // สำคัญ
        &[0xCD, 0xD1, 0xBB, 0xE0, 0xB4, 0xB5],             // อัปเดต
        &[0xB7, 0xB4, 0xCA, 0xCD, 0xBA, 0x20, 0x31, 0x32], // ทดสอบ 12
    ] {
        assert!(!reads_as_utf8(tis620), "{tis620:X?}");
        assert!(looks_thai(tis620), "{tis620:X?}");
    }
    assert_eq!(decode_unlabeled(&[0xC5, 0xD2, 0xA1, 0xD4, 0xA8]), "ลากิจ");
}

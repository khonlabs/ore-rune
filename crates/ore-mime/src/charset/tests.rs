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

#[test]
fn a_stray_bad_byte_in_utf8_keeps_the_rest() {
    let bytes = ["สวัสดี ".as_bytes(), &[0xFF], " ครับ".as_bytes()].concat();
    assert_eq!(decode(&bytes, Some("utf-8")), "สวัสดี \u{FFFD} ครับ");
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
        assert_eq!(decode(&bytes, None), text);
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
        &TIS620,
    ] {
        assert!(!reads_as_utf8(tis620), "{tis620:X?}");
        assert!(looks_thai(tis620), "{tis620:X?}");
    }
    assert_eq!(decode(&[0xC5, 0xD2, 0xA1, 0xD4, 0xA8], None), "ลากิจ");
}

use super::*;

const THAI: &str = "xn--72c1a1bt4awk9o.xn--o3cw4h";

#[test]
fn a_domain_in_any_script_goes_out_as_a_labels() {
    assert_eq!(to_ascii("ตัวอย่าง.ไทย").as_deref(), Some(THAI));
    assert_eq!(to_ascii("bücher.example").as_deref(), Some("xn--bcher-kva.example"));
    assert_eq!(to_ascii("пример.рф").as_deref(), Some("xn--e1afmkfd.xn--p1ai"));
    assert_eq!(to_ascii("😀.example").as_deref(), Some("xn--e28h.example"), "as browsers take it");
}

#[test]
fn a_typed_domain_is_mapped_as_browsers_map_it() {
    assert_eq!(to_ascii("Bücher.Example").as_deref(), Some("xn--bcher-kva.example"), "case folded");
    assert_eq!(
        to_ascii("ｂüｃｈｅｒ．example").as_deref(),
        Some("xn--bcher-kva.example"),
        "full-width letters and dot"
    );
    assert_eq!(to_ascii("bu\u{308}cher.example").as_deref(), Some("xn--bcher-kva.example"), "composed");
    assert_eq!(to_ascii("ตัวอย่าง。ไทย").as_deref(), Some(THAI), "an ideographic full stop");
    assert_eq!(to_ascii("ตัว\u{AD}อย่าง.ไทย").as_deref(), Some(THAI), "a soft hyphen is ignored");
    assert_eq!(to_ascii("straße.de").as_deref(), Some("xn--strae-oqa.de"), "ß stays itself, non-transitional");
    assert_eq!(to_ascii("ΑΣ.gr"), to_ascii("ασ.gr"), "a capital sigma is σ wherever it stands");
}

#[test]
fn an_a_label_typed_as_one_is_held_to_the_same_rules() {
    assert_eq!(to_ascii("xn--72c1a1bt4awk9o.ไทย").as_deref(), Some(THAI));
    assert_eq!(to_ascii("XN--72C1A1BT4AWK9O.ไทย").as_deref(), Some(THAI), "case folded first");
    for domain in [
        "xn--.ไทย",
        "xn--abc-.ไทย",
        "xn--a.ไทย",
        "xn--ab_c.ไทย",
        "xn--ตัว.ไทย",
        "xn--zzzzzzzzzzzz.ไทย",
        "xn--bcher-kva-.ไทย",
    ] {
        assert_eq!(to_ascii(domain), None, "{domain}");
    }
    let capital = format!("xn--{}.ไทย", punycode::encode("Übung", 59).unwrap_or_default());
    assert_eq!(to_ascii(&capital), None, "a code point that maps to another, Ü to ü");
    let decomposed = format!("xn--{}.ไทย", punycode::encode("u\u{308}bung", 59).unwrap_or_default());
    assert_eq!(to_ascii(&decomposed), None, "not in NFC");
}

#[test]
fn a_code_point_the_mapping_table_disallows_is_no_domain() {
    for domain in [
        "\u{E000}.ไทย",
        "ตัว\u{378}.ไทย",
        "ตัว\u{FFFF}.ไทย",
        "ตัว\u{FFFD}.ไทย",
        "ตัว_อย่าง.ไทย",
        "ตัว อย่าง.ไทย",
        "ตัว\u{A0}อย่าง.ไทย",
        "ตัว\u{2474}.ไทย",
        "a_b.ไทย",
    ] {
        assert_eq!(to_ascii(domain), None, "{domain:?}");
    }
}

#[test]
fn hyphens_and_marks_stand_only_where_a_label_allows() {
    for domain in ["-ตัวอย่าง.ไทย", "ตัวอย่าง-.ไทย", "ab--ตัวอย่าง.ไทย", "\u{301}ตัวอย่าง.ไทย", "\u{E31}ไทย.com"]
    {
        assert_eq!(to_ascii(domain), None, "{domain:?}");
    }
    assert!(to_ascii("ตัว-อย่าง.ไทย").is_some());
}

#[test]
fn joiners_stand_only_where_rfc_5892_lets_them() {
    assert_eq!(to_ascii("نامه\u{200C}ای.com").as_deref(), Some("xn--mgba3gch31f060k.com"), "between joining letters");
    assert_eq!(to_ascii("क्\u{200D}ष.com").as_deref(), Some("xn--11b2ezcw70k.com"), "after a virama");
    for domain in ["a\u{200C}b.ไทย", "क\u{200D}ष.com", "\u{200C}ไทย.com", "نامه\u{200C}.com"] {
        assert_eq!(to_ascii(domain), None, "{domain:?}");
    }
}

#[test]
fn every_label_of_a_bidi_name_keeps_the_bidi_rule() {
    assert_eq!(to_ascii("ישראל.com").as_deref(), Some("xn--4dbrk0ce.com"));
    assert_eq!(to_ascii("\u{5D0}1.com").as_deref(), Some("xn--1-zhc.com"), "a digit may end it");
    for domain in ["1\u{5D0}.com", "a\u{5D0}.com", "ישראל.1com", "\u{5D0}\u{661}1.com", "ישראל.c-"] {
        assert_eq!(to_ascii(domain), None, "{domain:?}");
    }
    assert!(to_ascii("1ไทย.com").is_some(), "no right-to-left label: no bidi rule");
}

#[test]
fn a_name_dns_couldnt_hold_is_no_domain() {
    assert_eq!(to_ascii(&"ก".repeat(60)), None, "a label past 63 octets once in ASCII");
    assert_eq!(to_ascii(&vec!["ไทย"; 30].join(".")), None, "a name past 253 octets");
    for domain in ["ตัวอย่าง..ไทย", ".ตัวอย่าง.ไทย", "ตัวอย่าง.ไทย.", ""]
    {
        assert_eq!(to_ascii(domain), None, "{domain:?}");
    }
}

#[test]
fn only_the_domain_of_an_address_changes() {
    assert_eq!(ascii_domain("Ploy@ตัวอย่าง.ไทย"), format!("Ploy@{THAI}"));
    assert_eq!(ascii_domain("พลอย@ตัวอย่าง.ไทย"), format!("พลอย@{THAI}"), "the mailbox's own name stays");
    assert_eq!(ascii_domain("\"a@b\"@bücher.example"), "\"a@b\"@xn--bcher-kva.example", "the last @ starts the domain");
    assert!(matches!(ascii_domain("Ploy@Example.COM"), Cow::Borrowed("Ploy@Example.COM")), "ASCII as it was typed");
    assert!(matches!(ascii_domain("พลอย@example.com"), Cow::Borrowed(_)));
    assert!(matches!(ascii_domain("no-domain"), Cow::Borrowed("no-domain")));
    assert!(matches!(ascii_domain("ploy@ตัวอย่าง..ไทย"), Cow::Borrowed("ploy@ตัวอย่าง..ไทย")));
}

use super::*;

#[test]
fn punycode_writes_rfc_3492s_samples() {
    let samples = [
        // (A) Arabic (Egyptian)
        (
            "\u{644}\u{64A}\u{647}\u{645}\u{627}\u{628}\u{62A}\u{643}\u{644}\u{645}\u{648}\u{634}\u{639}\u{631}\u{628}\u{64A}\u{61F}",
            "egbpdaj6bu4bxfgehfvwxn",
        ),
        // (B) Chinese (simplified)
        ("\u{4ED6}\u{4EEC}\u{4E3A}\u{4EC0}\u{4E48}\u{4E0D}\u{8BF4}\u{4E2D}\u{6587}", "ihqwcrb4cv8a8dqg056pqjye"),
        // (L) Japanese, with ASCII kept as it is
        ("3\u{5E74}B\u{7D44}\u{91D1}\u{516B}\u{5148}\u{751F}", "3B-ww4c5e180e575a65lsy2b"),
        ("ตัวอย่าง", "72c1a1bt4awk9o"),
        ("münchen", "mnchen-3ya"),
    ];
    for (label, encoded) in samples {
        assert_eq!(punycode(label).as_deref(), Some(encoded), "{label}");
    }
}

#[test]
fn a_domain_in_any_script_goes_out_as_a_labels() {
    assert_eq!(to_ascii("ตัวอย่าง.ไทย").as_deref(), Some("xn--72c1a1bt4awk9o.xn--o3cw4h"));
    assert_eq!(to_ascii("bücher.example").as_deref(), Some("xn--bcher-kva.example"));
    assert_eq!(to_ascii("пример.рф").as_deref(), Some("xn--e1afmkfd.xn--p1ai"));
}

#[test]
fn a_typed_domain_is_mapped_as_browsers_map_it() {
    assert_eq!(to_ascii("Bücher.Example").as_deref(), Some("xn--bcher-kva.example"), "lower case");
    assert_eq!(
        to_ascii("ｂüｃｈｅｒ．example").as_deref(),
        Some("xn--bcher-kva.example"),
        "full-width letters and dot"
    );
    assert_eq!(to_ascii("bu\u{308}cher.example").as_deref(), Some("xn--bcher-kva.example"), "composed");
    assert_eq!(to_ascii("例え。テスト").as_deref(), to_ascii("例え.テスト").as_deref(), "an ideographic full stop");
    assert_eq!(to_ascii("straße.de").as_deref(), Some("xn--strae-oqa.de"), "ß stays itself, as IDNA2008 has it");
    assert_eq!(to_ascii("ΑΣ.gr"), to_ascii("ασ.gr"), "a capital sigma is σ wherever it stands");
}

#[test]
fn what_cant_be_a_domain_name_is_left_alone() {
    let long = "ก".repeat(60);
    for domain in [
        "ตัวอย่าง..ไทย",
        "ตัวอย่าง.ไทย.",
        "-ตัวอย่าง.ไทย",
        "ตัวอย่าง-.ไทย",
        "ab--ตัวอย่าง.ไทย",
        "ตัว_อย่าง.ไทย",
        "ตัว อย่าง.ไทย",
        long.as_str(),
    ] {
        assert_eq!(to_ascii(domain), None, "{domain}");
    }
    let many = vec!["ไทย"; 30].join(".");
    assert_eq!(to_ascii(&many), None, "past 253 octets once in ASCII");
}

#[test]
fn only_the_domain_of_an_address_changes() {
    assert_eq!(ascii_domain("Ploy@ตัวอย่าง.ไทย"), "Ploy@xn--72c1a1bt4awk9o.xn--o3cw4h");
    assert_eq!(ascii_domain("พลอย@ตัวอย่าง.ไทย"), "พลอย@xn--72c1a1bt4awk9o.xn--o3cw4h", "the mailbox's own name stays");
    assert_eq!(ascii_domain("\"a@b\"@bücher.example"), "\"a@b\"@xn--bcher-kva.example", "the last @ starts the domain");
    assert!(matches!(ascii_domain("Ploy@Example.COM"), Cow::Borrowed("Ploy@Example.COM")), "ASCII as it was typed");
    assert!(matches!(ascii_domain("พลอย@example.com"), Cow::Borrowed(_)));
    assert!(matches!(ascii_domain("no-domain"), Cow::Borrowed("no-domain")));
    assert!(matches!(ascii_domain("ploy@ตัวอย่าง..ไทย"), Cow::Borrowed("ploy@ตัวอย่าง..ไทย")), "for the server to refuse");
}

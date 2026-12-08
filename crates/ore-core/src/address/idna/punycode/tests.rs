use super::*;

/// RFC 3492 §7.1's samples, and a few in the scripts Ore's people write.
const SAMPLES: [(&str, &str); 7] = [
    // (A) Arabic (Egyptian)
    (
        "\u{644}\u{64A}\u{647}\u{645}\u{627}\u{628}\u{62A}\u{643}\u{644}\u{645}\u{648}\u{634}\u{639}\u{631}\u{628}\u{64A}\u{61F}",
        "egbpdaj6bu4bxfgehfvwxn",
    ),
    // (B) Chinese (simplified)
    ("\u{4ED6}\u{4EEC}\u{4E3A}\u{4EC0}\u{4E48}\u{4E0D}\u{8BF4}\u{4E2D}\u{6587}", "ihqwcrb4cv8a8dqg056pqjye"),
    // (L) Japanese, its ASCII kept as it is
    ("3\u{5E74}B\u{7D44}\u{91D1}\u{516B}\u{5148}\u{751F}", "3B-ww4c5e180e575a65lsy2b"),
    // (S) ASCII alone
    ("-> $1.00 <-", "-> $1.00 <--"),
    ("ตัวอย่าง", "72c1a1bt4awk9o"),
    ("münchen", "mnchen-3ya"),
    ("😀", "e28h"),
];

#[test]
fn encodes_rfc_3492s_samples() {
    for (label, encoded) in SAMPLES {
        assert_eq!(encode(label, 63).as_deref(), Some(encoded), "{label}");
    }
}

#[test]
fn decodes_them_back() {
    for (label, encoded) in SAMPLES {
        assert_eq!(decode(encoded).as_deref(), Some(label), "{encoded}");
    }
    assert_eq!(decode("72C1A1BT4AWK9O").as_deref(), Some("ตัวอย่าง"), "digits in either case");
}

#[test]
fn what_is_no_punycode_decodes_to_nothing() {
    for encoded in ["ab_c", "a-b!", "ü-a", "99999999999", "zzzzzzzzzzzz"] {
        assert_eq!(decode(encoded), None, "{encoded}");
    }
}

#[test]
fn a_label_too_long_to_fit_isnt_encoded() {
    assert_eq!(encode(&"ก".repeat(60), 59), None);
    assert!(encode(&"ก".repeat(20), 59).is_some());
}

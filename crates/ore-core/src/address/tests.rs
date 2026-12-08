use super::*;

#[test]
fn display_name_falls_back_to_the_address() {
    assert_eq!(Address::new("  Ploy ", "ploy@x.com").display_name(), "Ploy");
    assert_eq!(Address::email("ploy@x.com").display_name(), "ploy@x.com");
    assert!(Address::email("Ploy@X.com").is(" ploy@x.com "));
    assert!(Address::email("ploy@ตัวอย่าง.ไทย").is("Ploy@xn--72c1a1bt4awk9o.xn--o3cw4h"), "a domain as it went out");
    assert!(!Address::email("ploy@ตัวอย่าง.ไทย").is("ploy@ไทย"));
}

#[test]
fn envelope_paths_that_could_change_a_command_are_refused() {
    assert!(is_envelope_path("a@b.com"));
    assert!(is_envelope_path("ploy@ตัวอย่าง.th"));
    assert!(is_envelope_path("\"odd\"@b.com"));
    for path in
        ["a@b.com\rRCPT TO:<spy@evil.com", "x@y.com> NOTIFY=NEVER", "a@b.com\0", "@b.com", "a@", "a b@c.com", ""]
    {
        assert!(!is_envelope_path(path), "{path:?}");
    }
    assert!(!is_envelope_path(&format!("{}@x.com", "a".repeat(250))));
}

#[test]
fn a_domain_beyond_ascii_must_be_one_idna_can_write() {
    assert!(is_envelope_path("พลอย@ตัวอย่าง.ไทย"));
    assert!(is_envelope_path("ploy@xn--zz.com"), "ASCII is the server's to judge");
    for path in ["ploy@ตัว_อย่าง.ไทย", "ploy@ตัวอย่าง..ไทย", "ploy@-ไทย.com", "ploy@a\u{200C}ไทย.com", "ploy@1\u{5D0}.com"]
    {
        assert!(!is_envelope_path(path), "{path:?}");
    }
}

#[test]
fn initials_are_the_first_letters_of_the_first_and_last_names() {
    let named = |name: &str| Address::new(name, "x@y.com").initials();
    assert_eq!(named("Ploy Srisuk"), "PS");
    assert_eq!(named("Mary Jane Watson"), "MW");
    assert_eq!(named("nok chaiyo"), "NC");
    assert_eq!(named("Build Bot"), "BB");
    assert_eq!(named("  \"Anan\" (Work) "), "AW", "past quotes and brackets");
    assert_eq!(named("🦀 Rust Weekly"), "RW", "an emoji is no letter");
    assert_eq!(named("พลอย ศรีสุข"), "พศ");
    assert_eq!(named("เมษา ใจดี"), "มจ", "past the vowels written before their consonant");
    assert_eq!(named("ສົມ ໄຊ"), "ສຊ", "Lao's too");
    assert_eq!(named("山田太郎"), "山");
    assert_eq!(named("straße"), "S");
}

#[test]
fn without_a_name_the_initials_come_from_the_address() {
    let bare = |email: &str| Address::email(email).initials();
    assert_eq!(bare("billing@example.net"), "B");
    assert_eq!(bare("mika.lindqvist@ore.example"), "ML");
    assert_eq!(bare("no_reply@x.com"), "NR");
    assert_eq!(bare("nok+ore@x.com"), "N", "a tag after + is no part of whose it is");
    assert_eq!(bare("\"a@b\"@x.com"), "A", "the domain follows the last @");
    assert_eq!(Address::new(" — ", "ploy@x.com").initials(), "P", "a name with no letters is passed over");
    assert_eq!(Address::default().initials(), "");
}

#[test]
fn single_line_turns_every_break_into_a_space() {
    assert_eq!(single_line("a\r\nb\0c\u{85}d\u{2028}e\u{2029}f\tg"), "a  b c d e f g");
    assert_eq!(single_line("พลอย ใจดี"), "พลอย ใจดี");
}

#[test]
fn addr_specs_lose_what_ends_a_command() {
    assert_eq!(addr_spec(" a@b.com\r\n"), "a@b.com");
    assert_eq!(addr_spec("x@y.com> NOTIFY=NEVER"), "x@y.com NOTIFY=NEVER");
}

#[test]
fn an_address_reads_as_a_person_writes_it() {
    let thai = Address::new("พลอย ใจดี", "ploy@x.com");
    assert_eq!(thai.to_string(), "พลอย ใจดี <ploy@x.com>");
    assert_eq!(Address::email("a@b.com").to_string(), "a@b.com");
    assert_eq!(Address::new("  ", "a@b.com").to_string(), "a@b.com");
    assert_eq!(Address::new("Doe, Jane", "jane@x.com").to_string(), r#""Doe, Jane" <jane@x.com>"#);
    assert_eq!(Address::new(r#"Ploy "P" \ Co."#, "p@x.com").to_string(), r#""Ploy \"P\" \\ Co." <p@x.com>"#);
    let injected = Address::new("x\r\nBcc: spy@evil.com", "a@b.com\r\n").to_string();
    assert!(!injected.contains('\n') && !injected.contains('\r'), "{injected:?}");
}

#[test]
fn lines_pasted_into_a_one_line_field_keep_their_words_apart() {
    assert_eq!(joined_lines("Q3 report\r\nfor review"), "Q3 report for review");
    assert_eq!(joined_lines("Hello\nBcc: spy@evil.com"), "Hello Bcc: spy@evil.com");
    assert_eq!(joined_lines("\n  Lunch\t on Friday \n\n\u{2028}  at noon\r"), "Lunch  on Friday at noon");
    assert_eq!(joined_lines("\r\n\n"), "");
}

#[test]
fn lines_pasted_into_an_address_field_are_an_entry_each() {
    assert_eq!(pasted_entries("ploy@x.com\nanan@y.com\r\n"), "ploy@x.com, anan@y.com");
    assert_eq!(
        pasted_entries("Ploy Srisuk <ploy@x.com>,\nanan@y.com;\n\nnok@z.com"),
        "Ploy Srisuk <ploy@x.com>, anan@y.com; nok@z.com"
    );
    assert_eq!(pasted_entries("Team:\na@b.com;"), "Team: a@b.com;", "a group goes on");
    assert_eq!(
        pasted_entries("Ploy Srisuk\tploy@x.com\nanan@y.com"),
        "Ploy Srisuk ploy@x.com, anan@y.com",
        "a tab is no line"
    );
    assert_eq!(parse_typed(&pasted_entries("ploy@x.com\nanan@y.com")).len(), 2);
}

#[test]
fn lines_join_the_entries_an_address_field_holds() {
    assert_eq!(with_entries("ploy@x.com", "anan@y.com\nnok@z.com"), "ploy@x.com, anan@y.com, nok@z.com");
    assert_eq!(with_entries("ploy@x.com,  ", "anan@y.com"), "ploy@x.com, anan@y.com");
    assert_eq!(with_entries("  ", "anan@y.com"), "anan@y.com");
    assert_eq!(with_entries("ploy@x.com", "\n \n"), "ploy@x.com");
}

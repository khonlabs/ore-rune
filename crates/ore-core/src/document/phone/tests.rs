use super::*;

/// The numbers `phone_numbers` finds in `text`.
fn found(text: &str) -> Vec<&str> {
    phone_numbers(text).map(|range| &text[range]).collect()
}

#[test]
fn international_numbers_are_found_however_their_digits_are_grouped() {
    for number in [
        "+66 2 123 4567",
        "+66 81 234 5678",
        "+6621234567",
        "+1 513-516-2459",
        "+1 (800) 555-0199",
        "+44 (0)20 7946 0958",
        "+44 20 7946 0958",
        "+49 30.1234.5678",
        "+290 1234",
    ] {
        assert_eq!(found(&format!("Call {number} now")), [number], "{number}");
    }
}

#[test]
fn national_numbers_are_found_from_their_trunk_prefix() {
    for number in [
        "02-123-4567",
        "081-234-5678",
        "081 234 5678",
        "0812345678",
        "(02) 123 4567",
        "020 7946 0958",
        "01 23 45 67 89",
    ] {
        assert_eq!(found(&format!("โทร {number} ได้เลย")), [number], "{number}");
    }
}

#[test]
fn north_american_numbers_are_found_in_their_usual_shapes() {
    for number in
        ["415-555-0123", "415.555.0123", "(415) 555-0123", "(415)555-0123", "1-800-555-0199", "1 (800) 555-0199"]
    {
        assert_eq!(found(&format!("Call {number}.")), [number], "{number}");
    }
}

#[test]
fn digits_that_are_no_number_to_call_stay_words() {
    for text in [
        "On 2026-12-07 at 09.00-12.00",
        "07.12.2026, 07-12-2026, 07/12/2026",
        "From 08:30 to 17:30, or 0830-1730",
        "Meeting ID: 845 1234 5678",
        "Meeting ID: 845 123 4567",
        "PIN: 520 437 117#",
        "Account 012-3-45678-9",
        "ID 1-2345-67890-12-3",
        "Card 4111 1111 1111 1111",
        "Version 1.2.3, 192.168.1.1",
        "Total 1,000,000 or +5 points, 20% off",
        "555-0123",
        "4155550123",
        "+66",
        "+1234567890123456",
        "0012345678",
    ] {
        assert!(found(text).is_empty(), "{text}: {:?}", found(text));
    }
}

#[test]
fn a_number_stands_apart_from_the_words_around_it() {
    for text in [
        "ID0812345678",
        "0812345678abc",
        "0812345678@example.com",
        "https://x.example/0812345678/",
        "a_0812345678",
        "#0812345678",
        "0812345678#",
        "x-081-234-5678",
        "081-234-5678-9",
        "฿0812345678",
        "๑0812345678",
    ] {
        assert!(found(text).is_empty(), "{text}: {:?}", found(text));
    }
    // What a sentence puts around a number leaves it one, as does a script written without spaces.
    assert_eq!(found("(081-234-5678)"), ["081-234-5678"]);
    assert_eq!(found("“0812345678”, or"), ["0812345678"]);
    assert_eq!(found("Tel:+66 2 123 4567"), ["+66 2 123 4567"]);
    assert_eq!(found("Tel.02-123-4567"), ["02-123-4567"]);
    assert_eq!(found("โทร081-234-5678ค่ะ"), ["081-234-5678"]);
    assert_eq!(found("(0812345678)"), ["0812345678"]);
}

#[test]
fn numbers_side_by_side_are_found_apart() {
    assert_eq!(found("081-234-5678 02-123-4567"), ["081-234-5678", "02-123-4567"]);
    assert_eq!(found("(1) 081-234-5678"), ["081-234-5678"]);
    assert_eq!(found("(1)081-234-5678"), ["081-234-5678"]);
    assert_eq!(found("Room 12 081-234-5678"), ["081-234-5678"]);
    assert_eq!(found("2026-12-07 081-234-5678"), ["081-234-5678"]);
    assert_eq!(found("Call 02-123-4567 2-4pm"), ["02-123-4567"]);
}

#[test]
fn a_number_grouped_by_dashes_ends_at_a_space() {
    // A PIN after a number, as calls write them.
    assert_eq!(found("+1 513-516-2459 520 437 117"), ["+1 513-516-2459"]);
    assert_eq!(found("+16699006833,,84512345678# US"), ["+16699006833"]);
}

#[test]
fn hostile_text_is_read_in_one_pass() {
    for text in [
        "1 ".repeat(200_000),
        "(1) ".repeat(100_000),
        "+".repeat(200_000),
        "0-".repeat(200_000),
        "(02".repeat(100_000),
        "081 ".repeat(100_000),
    ] {
        let _ = found(&text);
    }
}

#[test]
fn a_tel_link_holds_a_number_and_what_is_dialled_after_it() {
    for number in ["+6621234567", "+66-2-123-4567", "021234567", "+1(800)555-0199", "911", "+16699006833,,84512345678#"]
    {
        assert!(is_dialable(number), "{number}");
    }
    assert!(is_dialable("+1-800-555-0199;ext=12"));
    assert!(is_dialable("+1-800-555-0199;phone-context=example.com"));
    for number in ["", "12", "+", "*123#", "+66 2", "1234567890123456", "+66;", "abc", "+66%202", "+66,a"] {
        assert!(!is_dialable(number), "{number}");
    }
}

#[test]
fn a_number_is_dialled_by_its_digits() {
    assert_eq!(dialled("+66 2 123 4567"), "+6621234567");
    assert_eq!(dialled("+44 (0)20 7946 0958"), "+442079460958");
    assert_eq!(dialled("(02) 123 4567"), "021234567");
    assert_eq!(dialled("1-800-555-0199"), "18005550199");
}

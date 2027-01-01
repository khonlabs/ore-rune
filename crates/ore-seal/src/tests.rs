use super::*;

const TEXT: &str = r#"{"installed":{"client_id":"1-a.apps.googleusercontent.com","client_secret":"shh"}}"#;

fn code(code: &str) -> Secret {
    Secret::new(code)
}

#[test]
fn text_opens_with_the_code_it_was_sealed_with_and_no_other() {
    let sealed = Sealed::new(TEXT, &code("Open Sesame"));
    assert_eq!(sealed.open(&code("Open Sesame")), Some(Secret::new(TEXT)));
    for wrong in ["open sesame", "Open Sesame ", "", TEXT] {
        assert_eq!(sealed.open(&code(wrong)), None, "{wrong:?}");
    }
}

#[test]
fn sealed_text_is_carried_as_a_word_that_gives_nothing_away() {
    let sealed = Sealed::new(TEXT, &code("Open Sesame"));
    let written = sealed.to_string();
    assert!(written.starts_with("v1.") && written.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)));
    let bytes = URL_SAFE_NO_PAD.decode(&written["v1.".len()..]).unwrap();
    for told in ["client", "google", "shh", "Sesame"] {
        assert!(!bytes.windows(told.len()).any(|window| window == told.as_bytes()), "{told}");
    }
    assert_eq!(written.parse(), Ok(sealed));
    assert_ne!(Sealed::new(TEXT, &code("Open Sesame")).to_string(), written, "sealed differently each time");
}

#[test]
fn what_was_changed_on_the_way_never_opens() {
    let mut sealed = Sealed::new(TEXT, &code("Open Sesame"));
    sealed.encrypted[0] ^= 1;
    assert_eq!(sealed.open(&code("Open Sesame")), None);
    for no_seal in
        ["", "v1.", "v1.AAAA", "v2.AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA", "v1.!!!"]
    {
        assert_eq!(no_seal.parse::<Sealed>(), Err(NotSealed), "{no_seal:?}");
    }
}

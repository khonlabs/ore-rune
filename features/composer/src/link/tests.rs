use super::*;

#[test]
fn an_address_goes_to_the_web_unless_it_says_otherwise_or_names_a_mailbox() {
    assert_eq!(href("ore.example/plan").as_deref(), Some("https://ore.example/plan"));
    assert_eq!(href(" https://ore.example ").as_deref(), Some("https://ore.example"));
    assert_eq!(href("http://ore.example").as_deref(), Some("http://ore.example"));
    assert_eq!(href("nok@ore.example").as_deref(), Some("mailto:nok@ore.example"));
    assert_eq!(href("mailto:nok@ore.example").as_deref(), Some("mailto:nok@ore.example"));
    assert_eq!(href("localhost:8080").as_deref(), Some("https://localhost:8080"));
    assert_eq!(href(""), None);
    assert_eq!(href("not an address"), None);
}

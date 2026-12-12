use super::Unsubscribe;

const BOTH: &str = "<mailto:leave@list.example?subject=unsubscribe>, <https://list.example/u/42>";

#[test]
fn a_list_that_takes_a_one_click_post_is_left_in_one_click() {
    let one_click = Some("List-Unsubscribe=One-Click");
    assert_eq!(Unsubscribe::read(BOTH, one_click), Some(Unsubscribe::OneClick("https://list.example/u/42".into())));
}

#[test]
fn without_one_click_a_message_is_sent_before_a_page_is_opened() {
    let mail = Unsubscribe::Mail("mailto:leave@list.example?subject=unsubscribe".into());
    assert_eq!(Unsubscribe::read(BOTH, None), Some(mail));
    let page = "<https://list.example/u/42>";
    assert_eq!(Unsubscribe::read(page, None), Some(Unsubscribe::Page("https://list.example/u/42".into())));
    assert_eq!(
        Unsubscribe::read(page, Some("something else")),
        Some(Unsubscribe::Page("https://list.example/u/42".into()))
    );
}

#[test]
fn only_addresses_in_angle_brackets_that_are_private_on_the_way_are_taken() {
    assert_eq!(Unsubscribe::read("<http://list.example/u>", Some("List-Unsubscribe=One-Click")), None);
    assert_eq!(Unsubscribe::read("https://list.example/u", None), None, "no angle brackets");
    assert_eq!(Unsubscribe::read("", None), None);
    let spaced = " < HTTPS://list.example/u > (comment), <MAILTO:x@list.example>";
    assert_eq!(
        Unsubscribe::read(spaced, Some(" list-unsubscribe=one-click ")).unwrap().link(),
        "HTTPS://list.example/u"
    );
}

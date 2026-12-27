use super::*;

const PAGE: PageId = PageId(12);

/// What the page [`PAGE`] saying `message` tells Ore.
fn heard(message: &str) -> Option<PageEvent> {
    super::heard(&HERE.page(PAGE), message).map(|(page, event)| {
        assert_eq!(page, PAGE);
        event
    })
}

#[test]
fn the_page_says_how_tall_it_is_and_whether_it_scrolls_across() {
    assert_eq!(
        heard(r#"{"kind":"laid","height":2157,"spills":false}"#),
        Some(PageEvent::Laid { height: 2157.0, spills: false })
    );
    assert_eq!(
        heard(r#"{"kind":"laid","height":1e12,"spills":true}"#),
        Some(PageEvent::Laid { height: MOST, spills: true })
    );
    for unread in [
        r#"{"kind":"laid","height":0,"spills":false}"#,
        r#"{"kind":"laid","height":-1,"spills":false}"#,
        r#"{"kind":"laid","height":null,"spills":false}"#,
        r#"{"kind":"laid","height":"600","spills":false}"#,
        r#"{"kind":"laid","height":10}"#,
    ] {
        assert_eq!(heard(unread), None, "{unread}");
    }
}

#[test]
fn a_page_says_once_it_is_drawn() {
    assert_eq!(heard(r#"{"kind":"drawn"}"#), Some(PageEvent::Drawn));
}

#[test]
fn only_a_page_tells_ore_anything() {
    let drawn = r#"{"kind":"drawn"}"#;
    assert_eq!(super::heard(&HERE.page(PageId(3)), drawn), Some((PageId(3), PageEvent::Drawn)));
    for elsewhere in [HERE.blank(), HERE.picture(PAGE, SourceId(1)), "https://shop.example/page/12".to_owned()] {
        assert_eq!(super::heard(&elsewhere, drawn), None, "{elsewhere}");
    }
}

#[test]
fn the_wheel_and_the_keys_over_a_page_come_to_ore() {
    assert_eq!(
        heard(r#"{"kind":"wheel","by":-100,"notched":true}"#),
        Some(PageEvent::Wheel { by: -100.0, notched: true })
    );
    assert_eq!(
        heard(r#"{"kind":"key","key":"ำ","code":"KeyE","shift":false,"ctrl":true,"alt":false}"#),
        Some(PageEvent::Key(KeyPress {
            key: "ำ".to_owned(),
            code: "KeyE".to_owned(),
            shift: false,
            ctrl: true,
            alt: false
        }))
    );
    assert_eq!(heard(r#"{"kind":"released"}"#), Some(PageEvent::Released));
}

#[test]
fn the_person_asks_for_a_menu_over_the_page_or_a_picture_ore_serves() {
    let over = |picture: &str| match heard(&format!(r#"{{"kind":"menu","x":12.5,"y":40,"picture":{picture}}}"#)) {
        Some(PageEvent::Menu { x: 12.5, y: 40.0, picture }) => picture,
        other => panic!("{other:?}"),
    };
    assert_eq!(over("null"), None);
    assert_eq!(over(&format!(r#""{}""#, crate::picture_address(PAGE, SourceId(3)))), Some(SourceId(3)));
    let another = crate::picture_address(PageId(11), SourceId(3));
    for elsewhere in ["", "https://shop.example/hero.png", "data:image/png;base64,AAAA", &another] {
        assert_eq!(over(&format!(r#""{elsewhere}""#)), None, "{elsewhere}");
    }
}

#[test]
fn anything_else_says_nothing() {
    for unread in ["", "laid:600", "{}", r#"{"kind":"navigate","to":"https://evil.example"}"#, "[1,2]", "null"] {
        assert_eq!(heard(unread), None, "{unread}");
    }
}

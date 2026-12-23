use ore_core::document::SourceId;

use super::*;

#[test]
fn the_page_says_how_big_it_is() {
    assert_eq!(
        heard(r#"{"kind":"size","width":600,"height":2157}"#),
        Some(PageEvent::Measured { needed_width: 600.0, height: 2157.0 })
    );
    assert_eq!(
        heard(r#"{"kind":"size","width":0,"height":1e12}"#),
        Some(PageEvent::Measured { needed_width: 0.0, height: MOST })
    );
    for unread in [
        r#"{"kind":"size","width":-1,"height":10}"#,
        r#"{"kind":"size","width":null,"height":10}"#,
        r#"{"kind":"size","width":"600","height":10}"#,
        r#"{"kind":"size","height":10}"#,
    ] {
        assert_eq!(heard(unread), None, "{unread}");
    }
}

#[test]
fn the_person_asks_for_a_menu_over_a_link_or_words() {
    let link = Href::parse("https://shop.example/order").expect("a link");
    assert_eq!(
        heard(r#"{"kind":"menu","x":12.5,"y":40,"link":"https://shop.example/order","selection":""}"#),
        Some(PageEvent::Menu { x: 12.5, y: 40.0, link: Some(link), picture: None, selection: String::new() })
    );
    assert_eq!(
        heard(r#"{"kind":"menu","x":1,"y":2,"link":null,"selection":"Order 123"}"#),
        Some(PageEvent::Menu { x: 1.0, y: 2.0, link: None, picture: None, selection: "Order 123".to_owned() })
    );
    assert_eq!(
        heard(r#"{"kind":"menu","x":1,"y":2,"link":"javascript:steal()","selection":""}"#),
        Some(PageEvent::Menu { x: 1.0, y: 2.0, link: None, picture: None, selection: String::new() }),
        "a link a message may not hold is none"
    );
}

#[test]
fn the_person_asks_for_a_menu_over_a_picture_ore_serves() {
    let over = |address: &str| {
        let said = format!(r#"{{"kind":"menu","x":1,"y":2,"link":null,"picture":"{address}","selection":""}}"#);
        match heard(&said) {
            Some(PageEvent::Menu { picture, .. }) => picture,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(over(&crate::picture_address(SourceId(3))), Some(SourceId(3)));
    for elsewhere in ["", "https://shop.example/hero.png", "data:image/png;base64,AAAA"] {
        assert_eq!(over(elsewhere), None, "{elsewhere}");
    }
}

#[test]
fn anything_else_says_nothing() {
    for unread in ["", "size:600,2157", "{}", r#"{"kind":"navigate","to":"https://evil.example"}"#, "[1,2]", "null"] {
        assert_eq!(heard(unread), None, "{unread}");
    }
}

#[test]
fn the_script_says_what_ore_hears() {
    for said in
        ["kind: 'size', width, height", "kind: 'menu', x: event.clientX, y: event.clientY, link, picture, selection"]
    {
        assert!(SCRIPT.contains(said), "{said}");
    }
    assert!(SCRIPT.contains("event.preventDefault()"), "the web view's own menu never opens");
}

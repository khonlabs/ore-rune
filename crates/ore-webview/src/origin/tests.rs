use super::*;

#[test]
fn each_web_view_asks_for_the_page_and_its_pictures_under_ores_own_scheme() {
    assert_eq!(WEBKIT.page(), "ore-mail://localhost/page");
    assert_eq!(WEBKIT.picture(SourceId(7)), "ore-mail://localhost/picture/7");
    assert_eq!(WEBVIEW2.page(), "https://ore-mail.localhost/page");
    assert_eq!(WEBVIEW2.picture(SourceId(0)), "https://ore-mail.localhost/picture/0");
    for origin in [WEBKIT, WEBVIEW2] {
        assert!(origin.page().contains(SCHEME), "{origin:?}");
    }
    assert_eq!(HERE, if cfg!(target_os = "windows") { WEBVIEW2 } else { WEBKIT });
    assert_eq!(crate::picture_address(SourceId(3)), HERE.picture(SourceId(3)));
}

#[test]
fn the_page_and_each_picture_are_found_and_nothing_else_is() {
    assert_eq!(route("GET", "/page"), Some(Route::Page));
    assert_eq!(route("GET", "/picture/0"), Some(Route::Picture(SourceId(0))));
    assert_eq!(route("GET", "/picture/42"), Some(Route::Picture(SourceId(42))));
    for (method, path) in [
        ("POST", "/page"),
        ("HEAD", "/picture/1"),
        ("GET", "/"),
        ("GET", "/page/"),
        ("GET", "/Page"),
        ("GET", "/picture/"),
        ("GET", "/picture/01"),
        ("GET", "/picture/+1"),
        ("GET", "/picture/-1"),
        ("GET", "/picture/1/2"),
        ("GET", "/picture/1.png"),
        ("GET", "/picture/99999999999"),
        ("GET", "/../page"),
    ] {
        assert_eq!(route(method, path), None, "{method} {path}");
    }
}

#[test]
fn a_picture_is_known_by_the_address_it_was_given() {
    for origin in [WEBKIT, WEBVIEW2] {
        assert_eq!(origin.pictured(&origin.picture(SourceId(7))), Some(SourceId(7)), "{origin:?}");
        for elsewhere in [origin.page(), "https://shop.example/picture/7".to_owned(), "/picture/7".to_owned()] {
            assert_eq!(origin.pictured(&elsewhere), None, "{elsewhere}");
        }
    }
}

#[test]
fn the_page_loads_pictures_only_from_ore_and_nothing_else_at_all() {
    for (origin, source) in [(WEBKIT, "ore-mail:"), (WEBVIEW2, "https://ore-mail.localhost")] {
        let policy = origin.policy();
        assert!(policy.starts_with("default-src 'none';"), "{policy}");
        assert!(policy.contains(&format!("img-src {source};")), "{policy}");
        for denied in ["base-uri 'none'", "form-action 'none'", "frame-src 'none'"] {
            assert!(policy.contains(denied), "{denied} in {policy}");
        }
        assert!(!policy.contains("script-src") && !policy.contains("*"), "{policy}");
    }
}

#[test]
fn only_the_page_itself_loads_and_a_link_is_followed_by_ore() {
    assert_eq!(WEBKIT.navigation("ore-mail://localhost/page"), Navigation::Load);
    assert_eq!(WEBVIEW2.navigation("https://ore-mail.localhost/page"), Navigation::Load);
    let shop = Href::parse("https://shop.example/order?id=1").expect("a web link");
    assert_eq!(WEBKIT.navigation("https://shop.example/order?id=1"), Navigation::Follow(shop));
    let mail = Href::parse("mailto:help@shop.example").expect("a mail link");
    assert_eq!(WEBVIEW2.navigation("mailto:help@shop.example"), Navigation::Follow(mail));
    for elsewhere in [
        "about:blank",
        "ore-mail://localhost/picture/1",
        "ore-mail://localhost/page?x",
        "https://ore-mail.localhost/page",
        "javascript:steal()",
        "file:///etc/passwd",
        "data:text/html,<p>hi",
        "ms-settings:",
    ] {
        assert_ne!(WEBKIT.navigation(elsewhere), Navigation::Load, "{elsewhere}");
    }
    for refused in ["about:blank", "javascript:steal()", "file:///etc/passwd", "data:text/html,x", "ms-settings:"] {
        assert_eq!(WEBKIT.navigation(refused), Navigation::Refuse, "{refused}");
    }
}

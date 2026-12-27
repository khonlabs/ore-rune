use super::*;

const PAGE: PageId = PageId(12);

#[test]
fn each_web_view_asks_for_a_page_and_its_pictures_under_ores_own_scheme() {
    assert_eq!(WEBKIT.blank(), "ore-mail://localhost/blank");
    assert_eq!(WEBKIT.page(PAGE), "ore-mail://localhost/page/12");
    assert_eq!(WEBKIT.picture(PAGE, SourceId(7)), "ore-mail://localhost/page/12/picture/7");
    assert_eq!(WEBVIEW2.blank(), "https://ore-mail.localhost/blank");
    assert_eq!(WEBVIEW2.page(PageId(0)), "https://ore-mail.localhost/page/0");
    assert_eq!(WEBVIEW2.picture(PAGE, SourceId(0)), "https://ore-mail.localhost/page/12/picture/0");
    for origin in [WEBKIT, WEBVIEW2] {
        assert!(origin.page(PAGE).contains(SCHEME), "{origin:?}");
    }
    assert_eq!(HERE, if cfg!(target_os = "windows") { WEBVIEW2 } else { WEBKIT });
    assert_eq!(crate::picture_address(PAGE, SourceId(3)), HERE.picture(PAGE, SourceId(3)));
}

#[test]
fn a_page_and_each_picture_of_it_are_found_and_nothing_else_is() {
    assert_eq!(route("GET", "/blank"), Some(Route::Blank));
    assert_eq!(route("GET", "/page/0"), Some(Route::Page(PageId(0))));
    assert_eq!(route("GET", "/page/12"), Some(Route::Page(PAGE)));
    assert_eq!(route("GET", "/page/12/picture/0"), Some(Route::Picture(PAGE, SourceId(0))));
    assert_eq!(route("GET", "/page/12/picture/42"), Some(Route::Picture(PAGE, SourceId(42))));
    for (method, path) in [
        ("POST", "/page/12"),
        ("HEAD", "/page/12/picture/1"),
        ("GET", "/"),
        ("GET", "/blank/"),
        ("GET", "/page"),
        ("GET", "/page/"),
        ("GET", "/page/12/"),
        ("GET", "/page/012"),
        ("GET", "/Page/12"),
        ("GET", "/picture/1"),
        ("GET", "/page/picture/1"),
        ("GET", "/page//picture/1"),
        ("GET", "/page/12/picture/"),
        ("GET", "/page/12/picture/01"),
        ("GET", "/page/12/picture/+1"),
        ("GET", "/page/12/picture/-1"),
        ("GET", "/page/12/picture/1/2"),
        ("GET", "/page/12/picture/1.png"),
        ("GET", "/page/12/picture/99999999999"),
        ("GET", "/page/99999999999999999999"),
        ("GET", "/../page/12"),
    ] {
        assert_eq!(route(method, path), None, "{method} {path}");
    }
}

#[test]
fn what_is_at_an_address_is_known_by_it() {
    for origin in [WEBKIT, WEBVIEW2] {
        assert_eq!(origin.at(&origin.blank()), Some(Route::Blank), "{origin:?}");
        assert_eq!(origin.at(&origin.page(PAGE)), Some(Route::Page(PAGE)), "{origin:?}");
        let picture = origin.picture(PAGE, SourceId(7));
        assert_eq!(origin.at(&picture), Some(Route::Picture(PAGE, SourceId(7))), "{origin:?}");
        for elsewhere in ["https://shop.example/page/12", "/page/12", "about:blank", ""] {
            assert_eq!(origin.at(elsewhere), None, "{elsewhere}");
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
fn a_view_goes_only_to_its_own_page_and_a_link_is_followed_by_ore() {
    let on_page = |origin: Origin, url: &str| origin.navigation(Some(PAGE), url);
    for origin in [WEBKIT, WEBVIEW2] {
        assert_eq!(on_page(origin, &origin.page(PAGE)), Navigation::Load);
        assert_eq!(origin.navigation(None, &origin.blank()), Navigation::Load);
        for refused in [origin.page(PageId(11)), origin.picture(PAGE, SourceId(1))] {
            assert_eq!(on_page(origin, &refused), Navigation::Refuse, "{refused}");
        }
        assert_eq!(origin.navigation(None, &origin.page(PAGE)), Navigation::Refuse, "given none yet");
    }
    let shop = Href::parse("https://shop.example/order?id=1").expect("a web link");
    assert_eq!(on_page(WEBKIT, "https://shop.example/order?id=1"), Navigation::Follow(shop));
    let mail = Href::parse("mailto:help@shop.example").expect("a mail link");
    assert_eq!(on_page(WEBVIEW2, "mailto:help@shop.example"), Navigation::Follow(mail));
    for elsewhere in ["ore-mail://localhost/page/12?x", "https://ore-mail.localhost/page/12"] {
        assert_ne!(on_page(WEBKIT, elsewhere), Navigation::Load, "{elsewhere}");
    }
    for refused in ["about:blank", "javascript:steal()", "file:///etc/passwd", "data:text/html,x", "ms-settings:"] {
        assert_eq!(on_page(WEBKIT, refused), Navigation::Refuse, "{refused}");
    }
}

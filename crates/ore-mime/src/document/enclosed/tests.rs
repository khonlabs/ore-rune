use super::*;

/// `html` set in an element of class `page`, no picture of its own among what it shows.
fn page(html: &str) -> Enclosed {
    enclosed(html, "page", &HashSet::new(), |_| None).expect("a page read whole")
}

#[test]
fn a_page_says_of_itself_what_its_elements_said_it_with() {
    let body = "<body text=333333 bgcolor='#EEF' background=https://x.example/a.png link=red onload=evil() \
                class=mail style='padding: 8px; color: teal'>Hi</body>";
    assert_eq!(
        page(body).page,
        "<div class=\"mail\" style=\"color: rgb(51, 51, 51); background-color: rgb(238, 238, 255); \
         background-image: url(&quot;https://x.example/a.png&quot;); padding: 8px; color: teal\">Hi</div>"
    );
    assert_eq!(page("<html lang=th class=no-js><body>Hi").page, "<div lang=\"th\" class=\"no-js\">Hi</div>");
}

#[test]
fn a_page_with_styles_is_in_elements_that_stand_for_its_own() {
    let styled = page("<html class=x dir=rtl><style>body.mail > p { color: red }</style><body class=mail><p>Hi");
    assert_eq!(styled.sheets, [".page > div.mail > p { color: red }\n"]);
    assert_eq!(styled.page, "<div class=\"page\" dir=\"rtl\"><div class=\"mail\"><p>Hi</p></div></div>");
}

#[test]
fn a_picture_that_goes_without_goes_from_its_styles_too() {
    let html = "<style>td { background: url(cid:a) red; color: blue }</style><img src=cid:a><table background=cid:a>";
    let enclosed = page(html);
    assert_eq!(enclosed.sheets, [".page td { color: blue }\n"]);
    assert_eq!(enclosed.page, "<div class=\"page\"><div><table></table></div></div>");
}

#[test]
fn what_an_element_shows_where_it_cannot_play_stays() {
    let html = "<video controls><source src=a.mp4><a href=https://x.example>Watch</a></video><iframe src=x>no</iframe>";
    assert_eq!(page(html).page, "<a href=\"https://x.example\">Watch</a>");
}

#[test]
fn an_address_runs_however_its_scheme_is_written() {
    for address in ["javascript:x", " JavaScript:x", "java\nscript:x", "\u{1}vbscript :x"] {
        assert!(runs(address), "{address:?}");
    }
    for address in ["https://javascript:80/", "javascripts:x", "/javascript", "mailto:a@b.example", ""] {
        assert!(!runs(address), "{address:?}");
    }
}

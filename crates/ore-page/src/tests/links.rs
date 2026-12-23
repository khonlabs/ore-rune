//! Links: words, pictures and boxes that go somewhere.

use super::*;

const PAGE: &str = "<p>See <a href=\"https://x.example/a\">the plan</a> first.</p>\
    <table><tr><td style=\"background:#0066cc\"><a href=\"https://x.example/b\" \
    style=\"display:block;padding:12px;color:#fff;text-decoration:none\">Open</a></td></tr></table>\
    <a href=\"https://x.example/c\"><img src=\"https://x.example/logo.png\" width=40 height=20 alt=Logo></a>";

#[test]
fn pressing_a_link_of_any_kind_follows_it() {
    let mut rt = Host::of(PAGE).with_picture(0, [40, 20]).open(600.0);
    rt.click("https://x.example/a");
    // Anywhere in the button, not only on its words.
    let [x, y, _, height] = words(&rt, "Open").rect;
    let at = (x - 6.0, y + height / 2.0);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.pointer_up(at.0, at.1);
    rt.frame(1.0 / 60.0);
    rt.click("picture-0");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.followed, ["https://x.example/a", "https://x.example/b", "https://x.example/c"]);
}

#[test]
fn a_page_whose_links_are_only_read_follows_none() {
    let rt = Host { follows: false, ..Host::of(PAGE) }.open(600.0);
    assert!(rt.find("https://x.example/a").is_none());
    assert!(find(&rt, |element| element.role == "link").is_none());
}

//! A page's drawing is kept as long as nothing it was drawn from changes, and no longer.

use super::*;

/// A page with something of all that a drawing comes from.
const PAGE: &str = "<style>@media (max-width:350px){.wide{display:none}}</style>\
    <p class=wide>In a wide window</p><p>Hello <a href=\"https://a.example\">there</a></p>\
    <img src=\"cid:one\" width=40 height=40 alt=One><div class=gmail_quote><blockquote>Earlier</blockquote></div>";

#[test]
fn a_page_is_laid_out_once_for_as_long_as_it_stays_as_it_is() {
    let mut rt = Host::of(PAGE).with_picture(0, [40, 40]).window(600.0);
    rt.frame(0.0);
    let looks = |rt: &Runtime<Host>| rt.state.looks.replace(0);
    assert!(looks(&rt) > 1, "drawing a page looks at its picture, to know whether it came and to draw it");
    for _ in 0..3 {
        rt.update(|_, _| ());
        rt.frame(1.0 / 60.0);
        assert_eq!(looks(&rt), 1, "a page kept only asks whether its picture is the same");
    }
}

#[test]
fn a_page_is_drawn_anew_as_soon_as_anything_it_shows_changes() {
    let mut rt = Host { settled: false, ..Host::of(PAGE) }.open(600.0);
    let body = |rt: &Runtime<Host>| keyed(rt, "body").rect;
    let label = |rt: &Runtime<Host>| keyed(rt, "picture-0").label;
    assert_eq!(label(&rt), None, "its picture is on its way");
    rt.update(|host, _| host.settled = true);
    settle(&mut rt);
    assert!(shows(&rt, "One"), "words stand in for a picture that isn't there");
    rt.update(|host, _| host.pictures = std::mem::take(&mut Host::of("").with_picture(0, [40, 40]).pictures));
    settle(&mut rt);
    assert_eq!(label(&rt).as_deref(), Some("One"), "it came");

    assert!(!shows(&rt, "Earlier"));
    rt.update(|host, _| host.shows_trimmed = true);
    settle(&mut rt);
    assert!(shows(&rt, "Earlier"), "the person asked for what it quotes");

    let ink = words(&rt, "Earlier").text_color;
    rt.update(|host, _| host.dark = true);
    settle(&mut rt);
    assert_ne!(words(&rt, "Earlier").text_color, ink, "the window went dark");

    let [.., small] = body(&rt);
    rt.update(|host, _| host.scale = TextScale::nearest(150));
    settle(&mut rt);
    assert!(body(&rt)[3] > small, "the person reads larger");

    assert!(shows(&rt, "In a wide window"));
    rt.update(|host, _| host.room = Room::Within(300.0));
    settle(&mut rt);
    assert!(!shows(&rt, "In a wide window"), "its room is narrow");

    rt.update(|host, _| host.document = Host::of("<p>Another message").document);
    settle(&mut rt);
    assert!(shows(&rt, "Another message") && !shows(&rt, "Earlier"));
}

//! What stands for a picture as far as it has come.

use super::*;

#[test]
fn a_picture_here_is_drawn_at_the_size_its_page_gave_it() {
    let rt =
        Host::of("<img src=\"https://x.example/a.png\" width=60 alt=Chart>").with_picture(0, [120, 40]).open(600.0);
    let picture = keyed(&rt, "picture-0");
    assert_eq!((picture.role, picture.label.as_deref()), ("img", Some("Chart")));
    assert_eq!([picture.rect[2], picture.rect[3]], [60.0, 20.0], "as tall as its shape has it");
    assert!(!shows(&rt, "Chart"));
}

#[test]
fn a_picture_that_isnt_shown_has_its_words_stand_in_where_it_has_any() {
    let html = "<p>News</p><img src=\"https://x.example/a.png\" width=200 height=80 alt=\"Summer sale\">\
                <img src=\"https://x.example/b.png\" width=1 height=1><p>End</p>";
    let withheld = Host { loads_web: false, ..Host::of(html) }.open(600.0);
    let missing = open(html);
    for rt in [&withheld, &missing] {
        assert!(shows(rt, "Summer sale"));
        let framed = keyed(rt, "picture-0").rect;
        assert_eq!([framed[2], framed[3]], [200.0, 80.0]);
        assert!(find(rt, |element| element.key.as_deref() == Some("picture-1")).is_none(), "nothing says nothing");
    }
}

#[test]
fn a_picture_on_its_way_keeps_the_room_its_page_gives_it() {
    let html = |size: &str| format!("<p>News</p><img src=\"https://x.example/a.png\" {size}><p>End</p>");
    let end = |size: &str, settled: bool| {
        let rt = Host { settled, ..Host::of(&html(size)) }.open(600.0);
        words(&rt, "End").rect[1]
    };
    let sized = "width=200 height=80";
    assert_eq!(end(sized, false), end(sized, true), "nothing below it moves as it comes");
    assert!(end("", false) < end(sized, false) - 60.0, "of no size, it takes none until it is here");
}

#[test]
fn words_standing_in_keep_within_their_frame_and_show_whole_when_cut() {
    let sentence = "Celebrate the season with forty percent off";
    let html = format!(
        "<img src=\"https://x.example/a.png\" width=26 height=44 alt=One><br>\
         <img src=\"https://x.example/b.png\" width=120 height=60 alt=\"{sentence}\"><br>\
         <img src=\"https://x.example/c.png\" width=200 height=20 alt=\"{sentence}\">"
    );
    let rt = open(&html);
    let small = rt.state.scheme().kit.ty.small;
    let line = small.line_height;
    let stand_in = |n: usize| {
        let frame = keyed(&rt, &format!("picture-{n}")).rect;
        let inside =
            |[x, y, ..]: [f32; 4]| x >= frame[0] && x < frame[0] + frame[2] && y >= frame[1] && y < frame[1] + frame[3];
        let is_small =
            |element: &ElementInfo| element.text_style.as_ref().is_some_and(|style| style.size == small.size);
        let words = find(&rt, |element| is_small(element) && inside(element.rect)).expect("words in its frame");
        assert!(words.rect[0] + words.rect[2] <= frame[0] + frame[2] + 0.5, "{:?} within {frame:?}", words.rect);
        let tall = words.text_size.expect("laid out")[1];
        (words.text_cut, words.help, tall)
    };
    assert_eq!(stand_in(0), (true, Some("One".to_owned()), line), "a word wider than its line is cut short");
    let (is_cut, help, tall) = stand_in(1);
    assert!(!is_cut && help.is_none() && tall > line, "words that fit show whole, on lines: {tall}");
    assert_eq!(stand_in(2), (true, Some(sentence.to_owned()), line), "no more lines than its height holds");
}

#[test]
fn a_picture_the_message_carries_has_a_menu_and_one_on_the_web_none() {
    let html = "<img src=\"cid:chart@x\" width=90 height=80 alt=Chart><img src=\"https://x.example/b.png\" width=90 height=80 alt=Web>";
    let mut rt = Host::of(html).with_picture(0, [90, 80]).with_picture(1, [90, 80]).open(600.0);
    for n in 0..2 {
        let [x, y, width, height] = keyed(&rt, &format!("picture-{n}")).rect;
        rt.secondary_down(x + width / 2.0, y + height / 2.0);
        rt.secondary_up(x + width / 2.0, y + height / 2.0);
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.asked, [ImageSource::Attached("chart@x".into())]);
}

#[test]
fn what_a_reply_quotes_shows_under_three_dots_and_hides_again() {
    let html = "<p>Thanks!</p><div class=gmail_quote>On Fri, 4 Dec 2026, Ann &lt;ann@x.example&gt; wrote:<br>\
                <blockquote class=gmail_quote>Congratulations.</blockquote></div>";
    let mut rt = open(html);
    assert!(shows(&rt, "Thanks!") && !shows(&rt, "Congratulations."));
    let dots = keyed(&rt, "trimmed").rect;
    rt.click("trimmed");
    settle(&mut rt);
    assert_eq!(keyed(&rt, "trimmed").rect, dots, "nothing above it moves");
    let content = keyed(&rt, "trimmed-content").rect;
    assert!(content[1] >= dots[1] + dots[3] && words(&rt, "Congratulations.").rect[1] > content[1]);
    rt.click("trimmed");
    settle(&mut rt);
    assert!(!shows(&rt, "Congratulations."));
}

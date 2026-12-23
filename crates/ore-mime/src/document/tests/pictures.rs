//! How pictures are read, wherever they stand.

use super::*;

#[test]
fn pictures_come_from_the_message_its_page_or_the_web() {
    assert_eq!(
        outline(
            "<img src=\"cid:Logo%40Example.COM\" alt=\" The\nlogo \"><img src=\"data:image/png;base64,iVBORw0KGgo=\">\
             <img src=\"http://x.example/a.png\" width=\"600\" height=\"200\">"
        ),
        "p: {img cid:logo@example.com \"The logo\"}{img image/png of 8 bytes}{img https://x.example/a.png{w 600, h 200}}"
    );
    for dropped in [
        "<img src=\"/relative.png\">",
        "<img src=\"file:///etc/passwd\">",
        "<img src=\"data:text/html,<script>\">",
        "<img src=\"javascript:x\">",
        "<img>",
        // Tracking pixels.
        "<img src=\"https://t.example/o.gif\" width=\"1\" height=\"1\">",
        "<img src=\"https://t.example/o.gif\" style=\"width:0;height:0\">",
        "<img src=\"https://t.example/o.gif\" style=\"display:none\">",
    ] {
        assert_eq!(outline(dropped), "", "{dropped}");
    }
}

#[test]
fn pictures_side_by_side_share_a_line() {
    assert_eq!(outline("<img src=\"cid:a\"> <img src=\"cid:b\">"), "p: {img cid:a} {img cid:b}");
    assert_eq!(outline("<img src=\"cid:a\"><br><img src=\"cid:b\">"), "p: {img cid:a}⏎{img cid:b}");
    assert_eq!(outline("<div><img src=\"cid:a\"></div><div><img src=\"cid:b\"></div>"), "p: {img cid:a}⏎{img cid:b}");
    // Among words, a picture stands where it is in their line.
    assert_eq!(outline("Text <img src=\"cid:a\"> more"), "p: Text {img cid:a} more");
    assert_eq!(outline("<a href=\"https://x.example\"><img src=\"cid:a\"></a>"), "p: {img cid:a -> https://x.example}");
}

#[test]
fn a_picture_shown_twice_loads_once() {
    let document = from_html("<img src=\"cid:a\"><p>x</p><img src=\"CID:A\" alt=\"again\"><img src=\"cid:b\">");
    assert_eq!(document.sources(), [ImageSource::Attached("a".into()), ImageSource::Attached("b".into())]);
    let ids: Vec<SourceId> = document.images().iter().map(|image| image.source).collect();
    assert_eq!(ids, [SourceId(0), SourceId(0), SourceId(1)]);
}

#[test]
fn pictures_from_too_many_sources_are_left_out() {
    let html: String = (0..MAX_IMAGES + 10).map(|n| format!("<img src=\"cid:{n}\">")).collect();
    let document = from_html(&(html + "<img src=\"cid:0\">"));
    assert_eq!(document.sources().len(), MAX_IMAGES);
    assert_eq!(document.images().len(), MAX_IMAGES + 1, "a source already loaded still shows");
}

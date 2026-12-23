use super::*;

fn shown(img: &str) -> Shows {
    let pictures = copied_pictures(&format!("<p>Words {img} and more</p>"));
    let [picture] = pictures.as_slice() else { panic!("one picture in {img}, not {pictures:?}") };
    picture.shows.clone()
}

fn picture(name: Option<&str>, width: Option<u32>, height: Option<u32>) -> Shows {
    Shows::Picture { name: name.map(str::to_owned), width, height }
}

#[test]
fn a_copied_picture_is_as_large_as_its_page_shows_it() {
    let src = "src=\"https://ore.example/cat.png?a=1&amp;b=2\"";
    assert_eq!(shown(&format!("<img {src}>")), picture(None, None, None));
    let sized = format!("<img {src} alt=\" Our\ncat \" width=\"320\" height=\"200\">");
    assert_eq!(shown(&sized), picture(Some("Our cat"), Some(320), Some(200)));
    let styled = format!("<img {src} width=\"640\" style=\"width: 24pt; height: auto\">");
    assert_eq!(shown(&styled), picture(None, Some(32), None), "its style over its attribute");
    assert_eq!(shown(&format!("<img {src} width=\"100%\">")), picture(None, None, None), "a share says no size");
    let named = copied_pictures(&format!("<img {src}>"));
    assert_eq!(named[0].address, "https://ore.example/cat.png?a=1&b=2", "its address as a browser reads it");
}

#[test]
fn an_emoji_drawn_as_a_picture_is_the_emoji() {
    let drawn = "<img src=\"https://fonts.example/1f600.png\" alt=\"😀\" width=\"20\">";
    assert_eq!(shown(drawn), Shows::Emoji("😀".to_owned()));
}

#[test]
fn what_nobody_saw_shows_nothing() {
    for hidden in ["width=\"1\" height=\"1\"", "style=\"display:none\"", "height=\"2\"", "style=\"width:0\""] {
        assert_eq!(shown(&format!("<img src=\"https://t.example/o.gif\" {hidden}>")), Shows::Nothing, "{hidden}");
    }
}

#[test]
fn a_picture_without_an_address_is_none() {
    assert_eq!(copied_pictures("<p><img alt=\"x\"><img src=\"  \">words</p>"), []);
    assert!(picture_source("file:///C:/Users/me/clip_image001.png").is_none());
    assert!(picture_source("cat.png").is_none(), "nor one relative to a page nobody names");
    assert!(matches!(picture_source("data:image/png;base64,iVBORw0KGgo="), Some(ImageSource::Embedded { .. })));
    assert!(matches!(picture_source("https://ore.example/cat.png"), Some(ImageSource::Remote(_))));
}

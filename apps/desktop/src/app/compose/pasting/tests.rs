use ore_core::fixture;
use ore_mime::builder::{Purpose, build};
use ore_mime::message::ParsedMessage;
use rune::ClipboardContent;

use super::*;
use crate::app::fake_web::FakeWeb;
use crate::testing::{click, demo_window, settle, shows, texts, type_text};

const CAT: &str = "https://ore.example/cat.png";
const DRAWING: &str =
    "<svg xmlns='http://www.w3.org/2000/svg' width='90' height='60'><rect width='90' height='60'/></svg>";

/// A picture 2 pixels wide and 1 tall.
fn png() -> Vec<u8> {
    encode_png_rgba8(2, 1, &[255; 8]).unwrap()
}

#[test]
fn a_picture_on_the_web_comes_as_it_is() {
    let web = FakeWeb::with(CAT, &png());
    let picture = got(&web, CAT).unwrap();
    assert_eq!((picture.mime_type.as_str(), &picture.data[..]), ("image/png", &png()[..]));
    assert_eq!(got(&web, "https://ore.example/dog.png"), None, "behind a sign-in, say");
}

#[test]
fn a_drawing_is_drawn_for_mail_which_shows_none() {
    let picture = got(&FakeWeb::with(CAT, DRAWING.as_bytes()), CAT).unwrap();
    assert_eq!(picture.mime_type, "image/png");
    let size = rune::probe_raster(&picture.data, ImageLimits::new()).unwrap().encoded_size;
    assert_eq!(size, [180, 120], "at twice its size, for a dense display");
}

#[test]
fn what_is_no_picture_or_nowhere_to_be_had_never_comes() {
    let web = FakeWeb::with(CAT, b"<html>Sign in</html>");
    for address in [
        CAT,
        "cid:cat@ore.example",
        "file:///C:/Users/nok/clip_image001.png",
        "blob:https://ore.example/1",
        "data:image/png;base64,AAAA",
        "cat.png",
        "",
    ] {
        assert_eq!(got(&web, address), None, "{address:?}");
    }
}

#[test]
fn words_copied_off_a_page_go_with_its_pictures_as_it_showed_them() {
    let web = Arc::new(FakeWeb::with(CAT, &png()));
    let (mut rt, woken) = demo_window(web.clone());
    click(&mut rt, &woken, "new-message");
    type_text(&mut rt, "ploy@ore.example");
    click(&mut rt, &woken, "composer-1-body");
    let html = format!(
        "<p>Our <b>cat</b>: <img src=\"{CAT}\" alt=\"Mali\" width=\"40\"><img src=\"https://t.example/o.gif\" width=\"1\"></p>\
         <p>and <img src=\"cid:dog@ore.example\" alt=\"Dam\"></p>"
    );
    rt.paste_content(ClipboardContent::new("Our cat:\nand").with_html(html));
    settle(&mut rt, &woken);
    assert_eq!(web.asked(), [CAT], "nothing tells a tracker of it");
    assert!(shows(&rt, "Couldn’t Paste Pictures"), "the other was in a message elsewhere: {:?}", texts(&rt));

    rt.update(|app, tx| app.close(tx));
    let kept = rt.state.store.messages_in(ore_core::Scope::Mailbox(fixture::PERSONAL_DRAFTS));
    let draft = kept.iter().find_map(|&id| rt.state.store.draft(id)).expect("kept as the window closed");
    let account = rt.state.store.account(fixture::PERSONAL).unwrap();
    let sent = build(&draft.outgoing(account).unwrap(), Purpose::Transmission, fixture::stamp(fixture::DAY0));
    let body = ParsedMessage::parse(&sent.bytes()).content().body;
    let text = body.text.unwrap_or_default();
    assert!(text.starts_with("Our cat: [image: Mali]\r\nand [image: Dam]"), "{text:?}");
    let [picture] = body.images.as_slice() else { panic!("the picture goes, not {:?}", body.images) };
    let html = body.html.unwrap_or_default();
    let shown = format!("<img src=\"cid:{}\" alt=\"Mali\" width=\"40\"", picture.content_id);
    assert!(html.contains(&shown) && html.contains("<b>cat</b>") && html.contains("and [image: Dam]"), "{html}");
}

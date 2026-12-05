use super::*;

#[test]
fn the_reader_shows_the_html_else_the_text_else_the_plain_words() {
    let both = Body { html: Some("<p>Hi</p>".into()), ..Body::text("Hi") };
    assert_eq!(both.content(), Content::Html("<p>Hi</p>"));
    assert_eq!(Body::text("Hi").content(), Content::Text("Hi"));
    let words = Body { plain: "Hi".into(), ..Body::default() };
    assert_eq!(words.content(), Content::Text("Hi"));
    assert_eq!(both.content().len(), "<p>Hi</p>".len());
    assert!(Body::default().content().is_empty());
}

#[test]
fn a_picture_is_found_by_its_content_id() {
    let image = InlineImage { content_id: "logo@x".into(), mime_type: "image/png".into(), data: Arc::from(&[1u8][..]) };
    let body = Body { images: vec![image.clone()], ..Body::text("Hi") };
    assert_eq!(body.image("logo@x"), Some(&image));
    assert_eq!(body.image("other@x"), None);
}

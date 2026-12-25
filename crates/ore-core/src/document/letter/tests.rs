use super::super::look::{Border, Look};
use super::super::{ColorScheme, Document, Href, Image, ImageSource, LinkSpan, SourceId, Styled, Text};
use super::*;

fn ink(color: Color) -> Style {
    Style { color: Some(color), ..Style::default() }
}

fn words(text: &str, style: Style) -> Block {
    let styles = vec![Styled { range: 0..text.len(), style }];
    Block::Paragraph(Text::new(text.to_owned(), styles, Vec::new()))
}

fn link(style: Style) -> Block {
    let href = Href::parse("https://ore.example/").expect("a link");
    let styles = vec![Styled { range: 4..9, style }];
    Block::Paragraph(Text::new("See this one".to_owned(), styles, vec![LinkSpan { range: 4..9, href }]))
}

fn boxed(look: Look, blocks: Vec<Block>) -> Block {
    Block::Frame(Frame { look, blocks, ..Frame::default() })
}

fn read(blocks: Vec<Block>) -> Document {
    Document::new(blocks, Vec::new()).or_letter()
}

#[test]
fn the_black_a_mail_program_writes_in_is_the_readers_own() {
    let bold = Style { weight: super::super::Weight::BOLD, ..Style::default() };
    for black in [Color::BLACK, Color::rgb(0x22, 0x22, 0x22), Color::rgb(0x26, 0x28, 0x2a)] {
        let pasted = Style { background: Some(Color::WHITE), color: Some(black), ..bold };
        let letter = read(vec![boxed(Look::default(), vec![words("Hi", ink(black)), words("Nok", pasted)])]);
        assert_eq!(
            letter,
            read(vec![boxed(Look::default(), vec![Block::Paragraph(Text::plain("Hi")), words("Nok", bold)])])
        );
        assert_eq!(letter.color_scheme(), None);
    }
}

#[test]
fn black_words_stay_black_beside_a_colour_the_sender_chose() {
    let light = Some(ColorScheme::Light);
    let red = Color::rgb(192, 0, 0);
    let filled = Look { fill: Some(Color::rgb(250, 240, 200)), ..Look::default() };
    for blocks in [
        vec![words("Hi", ink(Color::BLACK)), words("Late", ink(red))],
        vec![boxed(filled, vec![words("Hi", ink(Color::BLACK))])],
        vec![words("Hi", Style { background: Some(Color::rgb(255, 255, 0)), ..ink(Color::BLACK) })],
        vec![words("Hi", ink(Color::rgba(0, 0, 0, 20)))],
    ] {
        let page = read(blocks.clone());
        assert_eq!((page.color_scheme(), &page.blocks), (light, &blocks));
    }
}

#[test]
fn outlooks_own_blue_is_of_links_alone() {
    let blue = Color::rgb(0x05, 0x63, 0xc1);
    let letter = read(vec![words("Hi", ink(Color::BLACK)), link(ink(blue))]);
    assert_eq!(letter.color_scheme(), None);
    assert_eq!(letter.blocks[1], link(Style::default()));
    assert_eq!(read(vec![words("Hi", ink(blue))]).color_scheme(), Some(ColorScheme::Light), "words someone coloured");
    assert_eq!(read(vec![link(ink(Color::rgb(255, 90, 0)))]).color_scheme(), Some(ColorScheme::Light));
}

#[test]
fn the_line_over_the_message_answered_is_the_readers_own() {
    let line = |ink| Border::solid(1.0, LineInk::Of(ink));
    let over = |ink| Look { border: Sides { top: line(ink), ..Sides::default() }, ..Look::default() };
    let header = |look| vec![boxed(look, vec![words("From: Ploy", ink(Color::BLACK))])];
    for grey in OVER_HEADER {
        let letter = read(header(over(grey)));
        assert_eq!(letter.color_scheme(), None);
        assert_eq!(letter.blocks[0].look().map(|look| look.border.top.ink), Some(LineInk::Reader));
    }
    let framed = Look { border: Sides::all(line(OVER_HEADER[1])), ..Look::default() };
    for look in [framed, over(Color::rgb(255, 90, 0))] {
        assert_eq!(read(header(look)).color_scheme(), Some(ColorScheme::Light));
    }
}

#[test]
fn the_white_page_under_a_letter_is_the_readers_own_but_not_under_pictures() {
    let white = Canvas { fill: Some(Color::WHITE), ..Canvas::default() };
    let on = |blocks, canvas| Document::new(blocks, Vec::new()).on(canvas).or_letter();
    let letter = on(vec![words("Hi", ink(Color::BLACK))], white.clone());
    assert_eq!((letter.color_scheme(), letter.canvas), (None, Canvas::default()));
    let logo = Block::Image(Image { source: SourceId(0), ..Image::default() });
    let pictured = Document::new(vec![logo], vec![ImageSource::Attached("logo@x".into())]).on(white).or_letter();
    assert_eq!(pictured.color_scheme(), Some(ColorScheme::Light));
    let cream = Canvas { fill: Some(Color::rgb(255, 250, 235)), ..Canvas::default() };
    assert_eq!(on(vec![words("Hi", ink(Color::BLACK))], cream).color_scheme(), Some(ColorScheme::Light));
}

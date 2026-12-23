use std::ops::Range;

use super::super::{
    Atom, Border, Cell, Flex, Frame, Heading, Item, Length, LineInk, LinkSpan, List, Look, Style, Styled, Table, Text,
    TextAtom,
};
use super::*;

fn href(raw: &str) -> Href {
    Href::parse(raw).unwrap_or_else(|| panic!("{raw} is a link"))
}

fn link(range: Range<usize>, to: &str) -> LinkSpan {
    LinkSpan { range, href: href(to) }
}

fn image(source: u32) -> Image {
    Image { source: SourceId(source), ..Image::default() }
}

/// A line of `atoms` alone.
fn line(atoms: Vec<Atom>) -> Block {
    Block::Paragraph(Text::of_atoms(atoms))
}

#[test]
fn finds_every_picture_and_whether_one_is_on_the_web() {
    let (attached, remote) = (image(0), image(1));
    let sources = vec![ImageSource::Attached("logo@x".into()), ImageSource::Remote(href("https://x.example/a.png"))];
    let document = Document::new(
        vec![
            Block::Image(attached.clone()),
            Block::quote(vec![Block::List(List {
                items: vec![Item::new(vec![Block::Table(Table {
                    rows: vec![vec![Cell::new(vec![line(vec![Atom::Image(remote.clone())])])]],
                    ..Table::default()
                })])],
                ..List::default()
            })]),
        ],
        sources.clone(),
    );
    assert_eq!(document.images(), [&attached, &remote]);
    assert_eq!(document.source(remote.source), Some(&sources[1]));
    assert_eq!(document.source(SourceId(2)), None, "a picture with no source can't be shown");
    let ids: Vec<_> = document.sources_with_ids().collect();
    assert_eq!(ids, [(SourceId(0), &sources[0]), (SourceId(1), &sources[1])]);
    assert!(document.has_remote_images());
    let local = Document::new(vec![Block::Image(attached)], sources[..1].to_vec());
    assert!(!local.has_remote_images());
}

#[test]
fn pictures_are_listed_in_the_order_they_stand_in_a_line() {
    let in_box = Frame { blocks: vec![Block::Image(image(1))], ..Frame::default() };
    let across = line(vec![Atom::Image(image(0)), Atom::Frame(in_box), Atom::Image(image(2))]);
    let row = Block::Flex(Flex {
        items: vec![Frame { blocks: vec![Block::Image(image(3))], ..Frame::default() }],
        ..Flex::default()
    });
    let among_words = Block::Paragraph(Text::plain("Notice Support").with_atoms(vec![
        TextAtom { at: 14, atom: Atom::Image(image(5)) },
        TextAtom { at: 7, atom: Atom::Image(image(4)) },
    ]));
    let document = Document::new(vec![across, row, among_words], Vec::new());
    let order: Vec<u32> = document.images().iter().map(|image| image.source.0).collect();
    assert_eq!(order, [0, 1, 2, 3, 4, 5]);
}

#[test]
fn a_page_that_sets_colours_anywhere_is_drawn_on_the_light_page_it_was_designed_on() {
    let light = Some(ColorScheme::Light);
    let plain = Document::new(vec![Block::Paragraph(Text::plain("Hi"))], Vec::new());
    assert_eq!(plain.color_scheme(), None, "the reader's colours");
    let framed = |look: Look| {
        Document::new(vec![Block::quote(vec![Block::Frame(Frame { look, ..Frame::default() })])], Vec::new())
    };
    assert_eq!(framed(Look { fill: Some(Color::WHITE), ..Look::default() }).color_scheme(), light);
    let line = Border::solid(1.0, LineInk::Of(Color::rgb(218, 220, 224)));
    assert_eq!(framed(Look { border: Sides::all(line), ..Look::default() }).color_scheme(), light);
    let roomy = Look { padding: Sides::all(Length::px(16.0)), ..Look::default() };
    assert_eq!(framed(roomy).color_scheme(), None, "room alone sets no colour");
    let ink = Style { color: Some(Color::rgb(60, 64, 67)), ..Style::default() };
    let text = Text::new("Hi".to_owned(), vec![Styled { range: 0..2, style: ink }], Vec::new());
    assert_eq!(Document::new(vec![Block::Paragraph(text)], Vec::new()).color_scheme(), light);
}

#[test]
fn a_page_is_drawn_in_the_scheme_it_says_it_reads_in_else_light_where_it_sets_colours() {
    let words = || vec![Block::Paragraph(Text::plain("Hi"))];
    let filled = || {
        let look = Look { fill: Some(Color::WHITE), ..Look::default() };
        vec![Block::Frame(Frame { look, blocks: words(), ..Frame::default() })]
    };
    assert_eq!(Document::new(words(), Vec::new()).color_scheme(), None, "the reader's own");
    assert_eq!(Document::new(filled(), Vec::new()).color_scheme(), Some(ColorScheme::Light), "designed on white");
    let said = Document::new(words(), Vec::new()).drawn_in(ColorScheme::Dark);
    assert_eq!(said.color_scheme(), Some(ColorScheme::Dark), "on its canvas, colours or not");
}

#[test]
fn each_window_reads_a_page_the_way_the_page_says_it_does() {
    let logo = ImageSource::Remote(href("https://x.example/logo.png"));
    let dark_logo = ImageSource::Remote(href("https://x.example/logo-dark.png"));
    let small_logo = ImageSource::Remote(href("https://x.example/logo-small.png"));
    let sources = [logo, dark_logo, small_logo];
    let reading = |shown: u32, known: usize| Document::new(vec![Block::Image(image(shown))], sources[..known].to_vec());
    let windows = |scheme, to| Windows { scheme: Some(scheme), from: Px::ZERO, to };
    let page = reading(0, 1).drawn_in(ColorScheme::Light).with_readings(vec![
        (windows(ColorScheme::Dark, None), reading(1, 2).drawn_in(ColorScheme::Dark)),
        (windows(ColorScheme::Light, Some(Px::new(600.0))), reading(2, 3).drawn_in(ColorScheme::Light)),
    ]);
    let read = |scheme, width| {
        let read = page.in_window(Window { scheme, width: Px::new(width) });
        // Every reading names pictures from the one list, so each loads once whichever shows.
        assert_eq!(read.sources(), sources);
        (read.images()[0].source.0, read.color_scheme())
    };
    let (light, dark) = (ColorScheme::Light, ColorScheme::Dark);
    assert_eq!(read(light, 1200.0), (0, Some(light)));
    assert_eq!(read(light, 600.0), (0, Some(light)), "the first width past the narrow ones");
    assert_eq!(read(light, 599.9), (2, Some(light)));
    assert_eq!(read(dark, 1200.0), (1, Some(dark)));
    assert_eq!(read(dark, 320.0), (1, Some(dark)));
    assert_eq!(page.in_window(Window::wide(light)), &page);

    let narrow = Windows { scheme: None, from: Px::ZERO, to: Some(Px::new(600.0)) };
    let either = reading(0, 1).with_readings(vec![(narrow, reading(1, 2))]);
    for scheme in [light, dark] {
        let shown = |width| either.in_window(Window { scheme, width: Px::new(width) }).images()[0].source.0;
        assert_eq!((shown(400.0), shown(800.0)), (1, 0), "narrow windows of either scheme");
    }

    let alike = Document::new(vec![Block::Image(image(0))], Vec::new());
    assert_eq!(alike.in_window(Window::wide(dark)), &alike, "a page that reads alike has one reading");
}

#[test]
fn a_page_with_a_colour_of_its_own_behind_it_is_drawn_on_the_light_page() {
    let words = || Document::new(vec![Block::Paragraph(Text::plain("Hi"))], Vec::new());
    let margin = Sides::all(Some(Px::ZERO));
    assert_eq!(words().on(Canvas { margin, ..Canvas::default() }).color_scheme(), None, "room alone sets no colour");
    let grey = Canvas { fill: Some(Color::rgb(244, 244, 244)), ..Canvas::default() };
    assert_eq!(words().on(grey).color_scheme(), Some(ColorScheme::Light));
}

#[test]
fn reads_how_each_link_to_an_address_shows() {
    let paragraph = Text::new(
        "Sign in at paypal.com".to_owned(),
        Vec::new(),
        vec![link(0..7, "https://evil.example"), link(11..21, "https://evil.example")],
    );
    let heading = Text::new("Other".to_owned(), Vec::new(), vec![link(0..5, "https://other.example")]);
    let document = Document::new(
        vec![Block::Heading(Heading { level: 1, text: heading }), Block::quote(vec![Block::Paragraph(paragraph)])],
        Vec::new(),
    );
    assert_eq!(document.link_texts(&href("https://evil.example")), ["Sign in", "paypal.com"]);
    assert_eq!(document.link_texts(&href("https://other.example")), ["Other"]);
    assert!(document.link_texts(&href("https://none.example")).is_empty());
}

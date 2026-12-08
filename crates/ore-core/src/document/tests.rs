use super::*;

fn href(raw: &str) -> Href {
    Href::parse(raw).unwrap_or_else(|| panic!("{raw} is a link"))
}

fn bold(range: Range<usize>) -> Styled {
    Styled { range, style: Style { bold: true, ..Style::default() } }
}

fn link(range: Range<usize>, to: &str) -> LinkSpan {
    LinkSpan { range, href: href(to) }
}

fn image(source: u32) -> Image {
    Image { source: SourceId(source), ..Image::default() }
}

#[test]
fn text_keeps_only_ranges_it_can_show() {
    let text = Text::new(
        "สวัสดี world".to_owned(),
        vec![
            bold(7..9),                                      // starts inside a Thai character
            bold(0..0),                                      // empty
            bold(19..40),                                    // past the end
            Styled { range: 0..3, style: Style::default() }, // plain is no style
            bold(19..24),
        ],
        vec![link(19..24, "https://b.example"), link(0..3, "https://a.example"), link(1..21, "https://c.example")],
    );
    assert_eq!(text.styles(), [bold(19..24)]);
    // Sorted by where they start; the link overlapping the one before it is dropped.
    assert_eq!(text.links(), [link(0..3, "https://a.example"), link(19..24, "https://b.example")]);
    assert_eq!(&text.content()[text.links()[1].range.clone()], "world");
}

#[test]
fn finds_every_picture_and_whether_one_is_on_the_web() {
    let (attached, remote) = (image(0), image(1));
    let sources = vec![ImageSource::Attached("logo@x".into()), ImageSource::Remote(href("https://x.example/a.png"))];
    let document = Document::new(
        vec![
            Block::Image(attached.clone()),
            Block::Quote(vec![Block::List(List {
                kind: ListKind::Bullets,
                items: vec![vec![Block::Table(Table {
                    rows: vec![vec![Cell::new(vec![Block::Inline(vec![Atom::Image(remote.clone())])])]],
                    ..Table::default()
                })]],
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
    let line = Block::Inline(vec![Atom::Image(image(0)), Atom::Frame(in_box), Atom::Image(image(2))]);
    let row = Block::Row(Row {
        items: vec![Frame { blocks: vec![Block::Image(image(3))], ..Frame::default() }],
        ..Row::default()
    });
    let document = Document::new(vec![line, row], Vec::new());
    let order: Vec<u32> = document.images().iter().map(|image| image.source.0).collect();
    assert_eq!(order, [0, 1, 2, 3]);
}

#[test]
fn a_page_that_sets_colours_anywhere_is_drawn_on_the_light_page_it_was_designed_on() {
    let light = Some(ColorScheme::Light);
    let plain = Document::new(vec![Block::Paragraph(Text::plain("Hi"))], Vec::new());
    assert_eq!(plain.color_scheme(), None, "the reader's colours");
    let framed = |look: Look| {
        Document::new(vec![Block::Quote(vec![Block::Frame(Frame { look, ..Frame::default() })])], Vec::new())
    };
    assert_eq!(framed(Look { fill: Some(Color::WHITE), ..Look::default() }).color_scheme(), light);
    let line = Border { width: Px::new(1.0), color: Some(Color::rgb(218, 220, 224)) };
    assert_eq!(framed(Look { border: Sides::all(line), ..Look::default() }).color_scheme(), light);
    let roomy = Look { padding: Sides::all(Px::new(16.0)), ..Look::default() };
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
        vec![Block::Frame(Frame { look, blocks: words(), link: None })]
    };
    assert_eq!(Document::new(words(), Vec::new()).color_scheme(), None, "the reader's own");
    assert_eq!(Document::new(filled(), Vec::new()).color_scheme(), Some(ColorScheme::Light), "designed on white");
    let said = Document::new(words(), Vec::new()).drawn_in(ColorScheme::Dark);
    assert_eq!(said.color_scheme(), Some(ColorScheme::Dark), "on its canvas, colours or not");
}

#[test]
fn a_dark_window_reads_a_page_that_reads_in_both_schemes_its_own_way() {
    let logo = ImageSource::Remote(href("https://x.example/logo.png"));
    let dark_logo = ImageSource::Remote(href("https://x.example/logo-dark.png"));
    let light = Document::new(vec![Block::Image(image(0))], vec![logo.clone()]).drawn_in(ColorScheme::Light);
    let night =
        Document::new(vec![Block::Image(image(1))], vec![logo.clone(), dark_logo.clone()]).drawn_in(ColorScheme::Dark);
    let page = light.with_dark(night.clone());
    assert_eq!(page.in_window(ColorScheme::Light).blocks, [Block::Image(image(0))]);
    assert_eq!(page.in_window(ColorScheme::Light).color_scheme(), Some(ColorScheme::Light));
    assert_eq!(page.in_window(ColorScheme::Dark), &night);
    // Every reading names pictures from the one list, so each loads once whichever shows.
    assert_eq!(page.sources(), [logo, dark_logo]);
    assert_eq!(page.in_window(ColorScheme::Dark).sources(), page.sources());

    let alike = Document::new(vec![Block::Image(image(0))], Vec::new());
    assert_eq!(alike.in_window(ColorScheme::Dark), &alike, "a page that reads alike has one reading");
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
        vec![Block::Heading(Heading { level: 1, text: heading }), Block::Quote(vec![Block::Paragraph(paragraph)])],
        Vec::new(),
    );
    assert_eq!(document.link_texts(&href("https://evil.example")), ["Sign in", "paypal.com"]);
    assert_eq!(document.link_texts(&href("https://other.example")), ["Other"]);
    assert!(document.link_texts(&href("https://none.example")).is_empty());
}

#[test]
fn pictures_on_the_web_load_unasked_only_when_chosen_and_never_in_junk() {
    assert_eq!(RemoteContent::default(), RemoteContent::Ask);
    assert!(!RemoteContent::Ask.loads_unasked(false));
    assert!(!RemoteContent::Ask.loads_unasked(true));
    assert!(RemoteContent::Load.loads_unasked(false));
    assert!(!RemoteContent::Load.loads_unasked(true));
}

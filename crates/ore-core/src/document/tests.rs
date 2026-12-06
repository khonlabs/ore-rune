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
    Image { source: SourceId(source), alt: String::new(), width: None, height: None, link: None }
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
            Block::Images(vec![attached.clone()]),
            Block::Quote(vec![Block::List(List {
                kind: ListKind::Bullets,
                items: vec![vec![Block::Table(Table {
                    rows: vec![vec![Cell {
                        blocks: vec![Block::Images(vec![remote.clone()])],
                        header: false,
                        span: 1,
                    }]],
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
    let local = Document::new(vec![Block::Images(vec![attached])], sources[..1].to_vec());
    assert!(!local.has_remote_images());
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
fn a_table_is_as_wide_as_its_widest_row() {
    let cell = |span| Cell { blocks: Vec::new(), header: false, span };
    let table = Table { rows: vec![vec![cell(1), cell(1)], vec![cell(3)], vec![cell(1)]] };
    assert_eq!(table.columns(), 3);
    assert_eq!(Table::default().columns(), 0);
}

#[test]
fn pictures_on_the_web_load_unasked_only_when_chosen_and_never_in_junk() {
    assert_eq!(RemoteContent::default(), RemoteContent::Ask);
    assert!(!RemoteContent::Ask.loads_unasked(false));
    assert!(!RemoteContent::Ask.loads_unasked(true));
    assert!(RemoteContent::Load.loads_unasked(false));
    assert!(!RemoteContent::Load.loads_unasked(true));
}

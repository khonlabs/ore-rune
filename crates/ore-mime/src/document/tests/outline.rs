//! A document as an outline, for tests to read: a block a line, nested blocks indented, emphasis as
//! `**bold**`, `_italic_`, `__underline__`, `~~strike~~` and `` `code` ``, and links as
//! `[text](href)`. A box's look follows its name in braces; a picture or a box in a line stands in it
//! as `{img …}` or `[box …]`, and a box drawn round words of it is `<{look}words>`. A paragraph's own
//! room is `¶`, with its size where that isn't the reader's, and room the page set `space <px>`. The
//! room above the page's first block and below its last, which nearly every page has, is left out.

use ore_core::Document;
use ore_core::document::{
    Anchor, Atom, Axis, Block, Clear, Color, Columns, Cross, Extent, Flex, Frame, Gap, Grid, Image, ImageSource, Item,
    Justify, Layer, Length, LineInk, List, ListKind, Look, Margin, Marker, Overflow, Paint, READING, Side, Sizing,
    Space, Style, Table, Text, Track, TrackSize, Tracks, VerticalAlign,
};

use super::super::from_html;

/// `html` as a wide light window reads it.
pub fn outline(html: &str) -> String {
    written(&from_html(html))
}

pub fn written(document: &Document) -> String {
    let mut lines = Vec::new();
    let is_room = |block: &Block| matches!(block, Block::Space(_));
    let blocks = &document.blocks;
    let start = blocks.iter().take_while(|block| is_room(block)).count();
    let end = blocks.iter().rposition(|block| !is_room(block)).map_or(start, |last| last + 1);
    write_blocks(document, &blocks[start..end], 0, &mut lines);
    lines.join("\n")
}

fn write_blocks(document: &Document, blocks: &[Block], depth: usize, lines: &mut Vec<String>) {
    let indent = "  ".repeat(depth);
    for block in blocks {
        match block {
            Block::Paragraph(text) => lines.push(format!("{indent}p{}: {}", set(text), inline(document, text))),
            Block::Heading(heading) => {
                let text = &heading.text;
                lines.push(format!("{indent}h{}{}: {}", heading.level, set(text), inline(document, text)));
            }
            Block::Preformatted(text) => lines.push(format!("{indent}pre{}: {}", set(text), inline(document, text))),
            Block::Rule => lines.push(format!("{indent}rule")),
            Block::Space(space) => lines.push(format!("{indent}{}", room(*space))),
            Block::Quote(frame) => write_frame(document, "quote", frame, depth, lines),
            Block::Frame(frame) => write_frame(document, "box", frame, depth, lines),
            Block::List(list) => write_list(document, list, depth, lines),
            Block::Table(table) => write_table(document, table, depth, lines),
            Block::Image(image) => lines.push(format!("{indent}image: {}", describe(document, image))),
            Block::Flex(flex) => {
                lines.push(format!("{indent}row{}{}", look(&flex.look), row_setting(flex)));
                flex.items.iter().for_each(|item| write_frame(document, "item", item, depth + 1, lines));
            }
            Block::Grid(grid) => {
                lines.push(format!("{indent}grid{} [{}]", look(&grid.look), grid_setting(grid)));
                grid.items.iter().for_each(|item| write_frame(document, "item", item, depth + 1, lines));
            }
        }
    }
}

fn write_frame(document: &Document, name: &str, frame: &Frame, depth: usize, lines: &mut Vec<String>) {
    let link = frame.link.as_ref().map(|link| format!(" -> {link}")).unwrap_or_default();
    lines.push(format!("{}{name}{}{link}", "  ".repeat(depth), look(&frame.look)));
    write_blocks(document, &frame.blocks, depth + 1, lines);
}

fn write_list(document: &Document, list: &List, depth: usize, lines: &mut Vec<String>) {
    let indent = "  ".repeat(depth);
    let kind = match list.kind {
        ListKind::Bullets => "bullets".to_owned(),
        ListKind::Numbers { start } => format!("numbers from {start}"),
    };
    let room = list.indent.map(|room| format!(" indent {}", length(room))).unwrap_or_default();
    lines.push(format!("{indent}{kind}{}{room}", look(&list.look)));
    for Item { above, below, look: own, marker, inside, number, blocks } in &list.items {
        let mut says = String::new();
        for (name, space) in [("above", above), ("below", below)] {
            if !space.is_none() {
                says.push_str(&format!(" {name} {}", self::room(*space)));
            }
        }
        if *marker != Marker::Own {
            says.push_str(&format!(" {marker:?}"));
        }
        if let Some(number) = number {
            says.push_str(&format!(" no. {number}"));
        }
        if *inside {
            says.push_str(" inside");
        }
        lines.push(format!("{indent}  item{}{says}", look(own)));
        write_blocks(document, blocks, depth + 2, lines);
    }
}

fn write_table(document: &Document, table: &Table, depth: usize, lines: &mut Vec<String>) {
    let indent = "  ".repeat(depth);
    let mut says = String::new();
    if table.spacing != Gap::default() {
        says.push_str(&format!(" apart {}", gap(table.spacing)));
    }
    for (is, word) in [(table.collapse, " collapsed"), (table.fixed, " fixed")] {
        if is {
            says.push_str(word);
        }
    }
    if table.columns.iter().any(Option::is_some) {
        let columns = table.columns.iter().map(|width| width.map_or("auto".to_owned(), length));
        says.push_str(&format!(" columns {}", columns.collect::<Vec<_>>().join(" ")));
    }
    lines.push(format!("{indent}table of {}{}{says}", table.width(), look(&table.look)));
    if !table.caption.is_empty() {
        lines.push(format!("{indent}  caption({})", on_a_line(document, &table.caption)));
    }
    for row in &table.rows {
        let cells = row.iter().map(|cell| {
            let mark = if cell.header { "th" } else { "td" };
            let span = if cell.span > 1 { format!("*{}", cell.span) } else { String::new() };
            let rows = if cell.rows > 1 { format!("^{}", cell.rows) } else { String::new() };
            let vertical = match cell.vertical {
                VerticalAlign::Middle => String::new(),
                other => format!(" {other:?}").to_lowercase(),
            };
            format!("{mark}{span}{rows}{}{vertical}({})", look(&cell.look), on_a_line(document, &cell.blocks))
        });
        lines.push(format!("{indent}  {}", cells.collect::<Vec<_>>().join(" | ")));
    }
}

fn on_a_line(document: &Document, blocks: &[Block]) -> String {
    let mut inner = Vec::new();
    write_blocks(document, blocks, 0, &mut inner);
    inner.join("; ")
}

fn row_setting(flex: &Flex) -> String {
    let mut setting = Vec::new();
    if flex.axis == Axis::Down {
        setting.push("down".to_owned());
    }
    if flex.reversed {
        setting.push("reversed".to_owned());
    }
    if flex.justify != Justify::default() {
        setting.push(format!("{:?}", flex.justify).to_lowercase());
    }
    if flex.cross != Cross::default() {
        setting.push(format!("cross {:?}", flex.cross).to_lowercase());
    }
    if flex.gap != Gap::default() {
        setting.push(format!("gap {}", gap(flex.gap)));
    }
    if flex.wrap {
        setting.push("wrap".to_owned());
    }
    if setting.is_empty() { String::new() } else { format!(" [{}]", setting.join(", ")) }
}

fn grid_setting(grid: &Grid) -> String {
    let named = |tracks: &[Track]| tracks.iter().map(track).collect::<Vec<_>>().join(" ");
    let mut setting = vec![match &grid.columns {
        Columns::Named(tracks) => named(tracks),
        Columns::Repeated { track, fit } => format!("{}×{}", if *fit { "fit" } else { "fill" }, self::track(track)),
    }];
    if !grid.rows.is_empty() {
        setting.push(format!("rows {}", named(&grid.rows)));
    }
    if grid.gap != Gap::default() {
        setting.push(format!("gap {}", gap(grid.gap)));
    }
    for (way, cross) in [("across", grid.across), ("down", grid.down)] {
        if cross != Cross::default() {
            setting.push(format!("{way} {cross:?}").to_lowercase());
        }
    }
    setting.join(", ")
}

fn track(track: &Track) -> String {
    let size = |size: TrackSize| match size {
        TrackSize::Content => "auto".to_owned(),
        TrackSize::Length(size) => length(size),
        TrackSize::Share(share) => format!("{}fr", f32::from(share) / 100.0),
        TrackSize::Least => "min".to_owned(),
        TrackSize::Most => "max".to_owned(),
    };
    let own = Track::from(track.most) == *track;
    if own { size(track.most) } else { format!("{}..{}", size(track.least), size(track.most)) }
}

fn gap(gap: Gap) -> String {
    let (across, down) = (gap.across.get(), gap.down.get());
    if across == down { across.to_string() } else { format!("{across} {down}") }
}

/// What a paragraph says of itself besides its words: the room before its first line.
fn set(text: &Text) -> String {
    if text.indent().is_zero() { String::new() } else { format!(" indent {}", length(text.indent())) }
}

fn room(space: Space) -> String {
    let mut words = Vec::new();
    if !space.most.is_zero() {
        words.push(format!("space {}", space.most.get()));
    }
    if !space.pull.is_zero() {
        words.push(format!("pull {}", -space.pull.get()));
    }
    if !space.own.is_zero() {
        let own = space.own.get();
        words.push(if own == READING { "¶".to_owned() } else { format!("¶{own}") });
    }
    words.join(" ")
}

/// A look in braces, what it sets in a few words; nothing when it sets nothing.
fn look(look: &Look) -> String {
    let mut words = Vec::new();
    if let Some(alignment) = look.alignment {
        words.push(format!("align {}{}", side(alignment.side), if alignment.boxes { "+boxes" } else { "" }));
    }
    if let Some(direction) = look.direction {
        words.push(format!("{direction:?}").to_lowercase());
    }
    words.extend(look.fill.map(|fill| format!("fill {}", hex(fill))));
    words.extend(look.layers.iter().map(layer));
    let border = look.border.to_array();
    if border.iter().any(|side| !side.width.is_zero()) {
        let widths = border.iter().map(|side| side.width.get().to_string()).collect::<Vec<_>>();
        let drawn = border.iter().find(|side| !side.width.is_zero());
        let color = match drawn.map(|side| side.ink).unwrap_or_default() {
            LineInk::Text => "text".to_owned(),
            LineInk::Reader => "reader".to_owned(),
            LineInk::Of(color) => hex(color),
        };
        words.push(format!("border {} {color}", widths.join(" ")));
    }
    if look.radius.iter().any(|corner| !corner.is_zero()) {
        words.push(format!("radius {}", length(look.radius[0])));
    }
    if !look.shadows.is_empty() {
        words.push(format!("shadows {}", look.shadows.len()));
    }
    if look.opacity.get() < 1.0 {
        words.push(format!("opacity {:.2}", look.opacity.get()));
    }
    if look.overflow != Overflow::Shows {
        words.push(format!("overflow {:?}", look.overflow).to_lowercase());
    }
    let padding = look.padding.to_array();
    if padding.iter().any(|side| !side.is_zero()) {
        words.push(format!("pad {}", padding.map(length).join(" ")));
    }
    let margin = look.margin.to_array();
    if margin.iter().any(|side| *side != Margin::NONE) {
        let margin = margin.map(|margin| match margin {
            Margin::Length(length) => self::length(length),
            Margin::Auto => "auto".to_owned(),
        });
        words.push(format!("margin {}", margin.join(" ")));
    }
    let extent = |extent: Extent| match extent {
        Extent::Length(length) => self::length(length),
        other => format!("{other:?}").to_lowercase(),
    };
    words.extend(look.width.map(|width| format!("w {}", extent(width))));
    let bounds = [
        ("min", look.min_width),
        ("max", look.max_width),
        ("h", look.height),
        ("min h", look.min_height),
        ("max h", look.max_height),
    ];
    words.extend(bounds.into_iter().filter_map(|(name, bound)| Some(format!("{name} {}", length(bound?)))));
    if look.sizing == Sizing::Border {
        words.push("whole".to_owned());
    }
    words.extend(look.float.map(|float| format!("float {float:?}").to_lowercase()));
    if look.clear != Clear::Nothing {
        words.push(format!("clear {:?}", look.clear).to_lowercase());
    }
    if let Some(position) = look.position {
        let mut placed = if position.from == Anchor::Around { "placed".to_owned() } else { "moved".to_owned() };
        for (name, inset) in ["top", "right", "bottom", "left"].into_iter().zip(position.inset.to_array()) {
            if let Some(inset) = inset {
                placed.push_str(&format!(" {name} {}", length(inset)));
            }
        }
        if let Some(layer) = position.layer {
            placed.push_str(&format!(" layer {layer}"));
        }
        words.push(placed);
    }
    let share = look.share;
    if share.grow > 0 {
        words.push(format!("grow {}", f32::from(share.grow) / 100.0));
    }
    if share.shrink != 100 {
        words.push(format!("shrink {}", f32::from(share.shrink) / 100.0));
    }
    words.extend(share.basis.map(|basis| format!("basis {}", length(basis))));
    words.extend(share.cross.map(|cross| format!("self {cross:?}").to_lowercase()));
    if share.order != 0 {
        words.push(format!("order {}", share.order));
    }
    for (name, tracks) in [("column", share.column), ("row", share.row)] {
        if tracks != Tracks::default() {
            let from = tracks.from.map_or("auto".to_owned(), |from| from.to_string());
            words.push(format!("{name} {from}+{}", tracks.span));
        }
    }
    if words.is_empty() { String::new() } else { format!("{{{}}}", words.join(", ")) }
}

fn side(side: Side) -> &'static str {
    match side {
        Side::Start => "start",
        Side::Left => "left",
        Side::Center => "center",
        Side::Right => "right",
        Side::Both => "both",
    }
}

fn layer(layer: &Layer) -> String {
    let paint = match &layer.paint {
        Paint::Picture(source) => format!("picture {}", source.0),
        Paint::Blend(blend) => {
            let stops = blend.stops.iter().map(|stop| hex(stop.color)).collect::<Vec<_>>();
            format!("blend {}", stops.join(" "))
        }
    };
    let size = match layer.size {
        ore_core::document::LayerSize::Own => String::new(),
        size => format!(" {size:?}").to_lowercase(),
    };
    format!("{paint}{size}")
}

pub fn length(length: Length) -> String {
    let (px, percent) = (length.of(0.0), (length.fraction() * 100_000.0).round() / 1000.0);
    match (px == 0.0, percent == 0.0) {
        (_, true) => px.to_string(),
        (true, false) => format!("{percent}%"),
        (false, false) => format!("{percent}%{px:+}"),
    }
}

pub fn hex(color: Color) -> String {
    let alpha = if color.a == 255 { String::new() } else { format!("{:02x}", color.a) };
    format!("#{:02x}{:02x}{:02x}{alpha}", color.r, color.g, color.b)
}

fn describe(document: &Document, image: &Image) -> String {
    let mut description = match document.source(image.source) {
        Some(ImageSource::Attached(id)) => format!("cid:{id}"),
        Some(ImageSource::Embedded { mime_type, data }) => format!("{mime_type} of {} bytes", data.len()),
        Some(ImageSource::Remote(href)) => href.to_string(),
        None => "no source".to_owned(),
    };
    if !image.alt.is_empty() {
        description.push_str(&format!(" \"{}\"", image.alt));
    }
    description.push_str(&look(&image.look));
    if let Some(vertical) = image.vertical {
        description.push_str(&format!(" {vertical:?}").to_lowercase());
    }
    if let Some(link) = &image.link {
        description.push_str(&format!(" -> {link}"));
    }
    description
}

/// The text with its styles, links, atoms and boxes marked.
fn inline(document: &Document, text: &Text) -> String {
    const CLOSES: u8 = 0;
    const ATOM: u8 = 1;
    const OPENS: u8 = 2;
    let content = text.content();
    // (position, atoms before, rank, marker): at one place, closing marks come first, then atoms,
    // then opening marks.
    let mut marks: Vec<(usize, usize, u8, String)> = Vec::new();
    let atoms_before = |at: usize| text.atoms().partition_point(|atom| atom.at <= at);
    for boxed in text.boxes() {
        let over = &boxed.over;
        marks.push((over.bytes.start, over.atoms.start * 2, OPENS, format!("<{}", look(&boxed.look))));
        marks.push((over.bytes.end, over.atoms.end * 2, CLOSES, ">".into()));
    }
    for styled in text.styles() {
        let marker = markers(styled.style);
        marks.push((styled.range.start, atoms_before(styled.range.start) * 2, OPENS, marker.clone()));
        let end = text.atoms().partition_point(|atom| atom.at < styled.range.end);
        marks.push((styled.range.end, end * 2, CLOSES, marker.chars().rev().collect()));
    }
    for link in text.links() {
        marks.push((link.range.start, atoms_before(link.range.start) * 2, OPENS, "[".into()));
        let end = text.atoms().partition_point(|atom| atom.at < link.range.end);
        marks.push((link.range.end, end * 2, CLOSES, format!("]({})", link.href)));
    }
    for (place, standing) in text.atoms().iter().enumerate() {
        let marker = match &standing.atom {
            Atom::Image(image) => format!("{{img {}}}", describe(document, image)),
            Atom::Frame(frame) => {
                let link = frame.link.as_ref().map(|link| format!(" -> {link}")).unwrap_or_default();
                let vertical = frame.vertical.map(|at| format!(" {at:?}").to_lowercase()).unwrap_or_default();
                format!("[box{}{vertical}({}){link}]", look(&frame.look), on_a_line(document, &frame.blocks))
            }
        };
        marks.push((standing.at, place * 2 + 1, ATOM, marker));
    }
    marks.sort_by_key(|(position, atoms, rank, _)| (*position, *atoms, *rank));
    let mut out = String::new();
    let mut copied = 0;
    for (position, _, _, marker) in marks {
        out.push_str(&content[copied..position]);
        out.push_str(&marker);
        copied = position;
    }
    out.push_str(&content[copied..]);
    out.replace('\n', "⏎")
}

fn markers(style: Style) -> String {
    [(style.is_bold(), "**"), (style.italic, "_"), (style.underline, "__"), (style.strike, "~~"), (style.code, "`")]
        .into_iter()
        .filter(|(on, _)| *on)
        .map(|(_, marker)| marker)
        .collect()
}

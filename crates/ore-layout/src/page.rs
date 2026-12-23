//! What a page is laid out in, and as what.

use ore_core::document::{Block, Px, Sides, Space, Weight};

use crate::boxes::{Edges, in_order};
use crate::engine::{Engine, NEAR, Room, Setting};
use crate::floats::Floats;
use crate::reach::reach;
use crate::wide::Wide;
use crate::{Layout, Measure};

/// The room a page is laid out in, and how.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Page {
    /// How wide its room is.
    pub width: f32,
    /// The room it leaves at its edges: its margins, which meet the room above its first block and
    /// below its last, and its padding inside them.
    pub margin: Sides<f32>,
    pub padding: Sides<f32>,
    pub fit: Fit,
    pub manner: Manner,
}

/// How wide a page is in its room.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Fit {
    /// As wide as its room.
    #[default]
    Fill,
    /// As wide as what it holds, and no wider than its room, as a chat's bubble is.
    Hug,
}

/// Who sets what a page leaves unset: the size of its text, how tall its lines are, the room between
/// its paragraphs, and how its lists and quotes look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Manner {
    /// A browser's own style sheet, as the page's designer had it.
    Designed,
    /// The reader.
    Read(Reading),
}

/// How the reader sets words with no design of their own.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    /// How much larger the person reads than text is written: sizes the page sets grow with it.
    pub scale: f32,
    pub body: Type,
    /// By level, from 1.
    pub headings: [Type; 6],
    pub code: Type,
    /// How heavy text in bold is.
    pub bold: Weight,
    /// The room between paragraphs, and between a list's items.
    pub paragraph: f32,
    pub item: f32,
    /// How wide the line beside a quote is, and how far in what it quotes stands.
    pub quote_line: f32,
    pub quote_indent: f32,
    /// The least room a list's markers stand in, and the room between them and its items.
    pub marker: f32,
    pub marker_gap: f32,
}

/// How large text is, and how tall its lines are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Type {
    pub size: f32,
    pub line: f32,
}

/// `blocks` laid out on `page`, their text measured by `measure`.
///
/// As their sender's page has them first. One that comes out wider than its room is laid out once
/// more with what can give way doing so: the widths it sets, its pictures, and the lines it keeps
/// whole. [`Layout::size`] says where that isn't enough.
pub fn layout<'d>(blocks: &[&'d Block], page: &Page, measure: &dyn Measure) -> Layout<'d> {
    let laid = lay(blocks, page, &Engine::new(measure, page.manner, false));
    if laid.size[0] <= page.width + NEAR {
        return laid;
    }
    lay(blocks, page, &Engine::new(measure, page.manner, true))
}

fn lay<'d>(blocks: &[&'d Block], page: &Page, engine: &Engine<'d, '_>) -> Layout<'d> {
    let (margin, padding) = (page.margin, page.padding);
    let [left, right] = [margin.left + padding.left, margin.right + padding.right];
    // A page's own margins meet those of what is in it, as any box's do.
    let meet = |edge: f32, space: Space| engine.space(space.meet(Space::px(Px::new(edge))));
    let (above, blocks) = match blocks {
        [Block::Space(space), rest @ ..] => (*space, rest),
        blocks => (Space::default(), blocks),
    };
    let (below, blocks) = match blocks {
        [rest @ .., Block::Space(space)] => (*space, rest),
        blocks => (Space::default(), blocks),
    };
    let [top, bottom] = match page.manner {
        Manner::Designed => {
            let edge = |margin: f32, padding: f32, space: Space| match padding {
                0.0 => meet(margin, space),
                _ => margin + padding + engine.space(space),
            };
            [edge(margin.top, padding.top, above), edge(margin.bottom, padding.bottom, below)]
        }
        // Words nobody designed start with the first and end with the last.
        Manner::Read(_) => [margin.top + padding.top, margin.bottom + padding.bottom],
    };
    let free = (page.width - left - right).max(0.0);
    let width = match page.fit {
        Fit::Fill => free,
        Fit::Hug => blocks
            .iter()
            .fold(Wide::default(), |wide, block| wide.over(engine.asks_blocks(std::slice::from_ref(*block))))
            .within(free)
            .min(free)
            .ceil(),
    };
    let mut floats = Floats::default();
    let room = Room { width, height: None };
    let mut content = engine.flow(blocks.iter().copied(), room, Setting::default(), &mut floats.beside());
    let height = content.size[1];
    // Boxes set to a side are in the page's own margin, as in any box that doesn't keep them in.
    let floats = floats.bottom();
    // The page places what nothing in it does.
    engine.settle(&mut content, &Edges::default(), [width, height.max(floats)]);
    in_order(&mut content.fragments);
    content.shift([left, top]);
    let whole = width + left + right;
    let [right, down] = reach(&content.fragments);
    Layout {
        size: [whole.max(right), (top + height + bottom).max(top + floats).max(down)],
        fragments: content.fragments,
    }
}

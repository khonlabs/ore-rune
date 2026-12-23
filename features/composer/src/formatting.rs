//! Formatting the message's text, as Gmail's formatting bar does: bold, italic, underline and
//! strikethrough, a text colour, numbered and bulleted lists nested a level more or less, a quote,
//! a link ([`link`](crate::link)) and taking formatting off. The bar shows under the message, above
//! its buttons, until the person hides it with Formatting Options beside Send (`<id>-formatting`);
//! each of its buttons is keyed `<id>-format-<name>`, the colours `<id>-color-<name>`. ⌘B, ⌘I and
//! ⌘U work in the message whether it shows or not, as do the keys Gmail gives the rest
//! ([`keys`](crate::keys)).
//!
//! The message is edited with Rune's rich text, which keeps the formatting beside the text; the
//! draft keeps it as the mail domain's [`Formatting`], what the message's HTML is drawn from
//! ([`edit`], [`of`]). Only what mail carries is taken: what can't go in a message, such as code,
//! is pasted as plain text.

use std::ops::Range;

use ore_core::Formatting;
use ore_core::formatting::{Line, Mark, Marked};
use ore_ui::{icons, space};
use rune::{Block, El, Icon, MarkRange, TextEdit, Tx, el, row};
use rune_kit::{IconButton, IconButtonVariant, Kit, Menu, MenuItem};

use crate::ComposerHost;
use crate::asking::{Asking, ask, stop_asking};
use crate::dock::ComposerId;
use crate::writing::{Field, Writing};

/// What the bar or a key does to the message's text: to what is selected, or what is typed next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Bold,
    Italic,
    Underline,
    Strike,
    Numbered,
    Bulleted,
    IndentLess,
    IndentMore,
    Quote,
    /// Takes every mark off what is selected, and makes its lines paragraphs again.
    Clear,
}

impl Format {
    /// What it does, as a button's label and the menu bar name it.
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Bold => "Bold",
            Self::Italic => "Italic",
            Self::Underline => "Underline",
            Self::Strike => "Strikethrough",
            Self::Numbered => "Numbered List",
            Self::Bulleted => "Bulleted List",
            Self::IndentLess => "Indent Less",
            Self::IndentMore => "Indent More",
            Self::Quote => "Quote",
            Self::Clear => "Remove Formatting",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Bold => "bold",
            Self::Italic => "italic",
            Self::Underline => "underline",
            Self::Strike => "strike",
            Self::Numbered => "numbered",
            Self::Bulleted => "bulleted",
            Self::IndentLess => "indent-less",
            Self::IndentMore => "indent-more",
            Self::Quote => "quote",
            Self::Clear => "clear",
        }
    }

    fn icon(self) -> &'static Icon {
        match self {
            Self::Bold => &icons::BOLD,
            Self::Italic => &icons::ITALIC,
            Self::Underline => &icons::UNDERLINE,
            Self::Strike => &icons::STRIKETHROUGH,
            Self::Numbered => &icons::NUMBERED_LIST,
            Self::Bulleted => &icons::BULLETED_LIST,
            Self::IndentLess => &icons::INDENT_LESS,
            Self::IndentMore => &icons::INDENT_MORE,
            Self::Quote => &icons::QUOTE,
            Self::Clear => &icons::REMOVE_FORMATTING,
        }
    }

    /// The mark it toggles, for one that marks text.
    fn mark(self) -> Option<rune::Mark> {
        match self {
            Self::Bold => Some(rune::Mark::Bold),
            Self::Italic => Some(rune::Mark::Italic),
            Self::Underline => Some(rune::Mark::Underline),
            Self::Strike => Some(rune::Mark::Strike),
            _ => None,
        }
    }

    /// Whether it is on where the caret is: the button shows pressed.
    fn is_on(self, body: &TextEdit) -> bool {
        match (self.mark(), self) {
            (Some(mark), _) => body.has_mark(&mark),
            (None, Self::Numbered) => matches!(body.current_block(), Block::Numbered(_)),
            (None, Self::Bulleted) => matches!(body.current_block(), Block::Bullet(_)),
            (None, Self::Quote) => body.current_block() == Block::Quote,
            (None, _) => false,
        }
    }

    /// Whether it would do anything where the caret is: lists nest only inside a list.
    fn applies(self, body: &TextEdit) -> bool {
        match self {
            Self::IndentLess => matches!(body.current_block().list_level(), Some(level) if level > 0),
            Self::IndentMore => body.selection_in_list(),
            _ => true,
        }
    }

    /// Does it to `body`.
    fn apply(self, body: &mut TextEdit) {
        match self {
            Self::Bold | Self::Italic | Self::Underline | Self::Strike => {
                if let Some(mark) = self.mark() {
                    body.toggle_mark(mark);
                }
            }
            Self::Numbered => body.toggle_block(Block::Numbered(0)),
            Self::Bulleted => body.toggle_block(Block::Bullet(0)),
            Self::Quote => body.toggle_block(Block::Quote),
            Self::IndentLess => {
                body.outdent_list();
            }
            Self::IndentMore => {
                body.indent_list();
            }
            Self::Clear => body.undo_group(|body| {
                for mark in KEPT_MARKS {
                    body.remove_mark(&mark);
                }
                body.set_block(Block::Paragraph);
            }),
        }
    }
}

/// The bar's buttons in the order Gmail lays them, a gap between each group.
const BAR: [&[Format]; 4] = [
    &[Format::Bold, Format::Italic, Format::Underline],
    &[Format::Numbered, Format::Bulleted, Format::IndentLess, Format::IndentMore],
    &[Format::Quote, Format::Strike],
    &[Format::Clear],
];

/// The marks a message keeps: what mail's HTML carries.
const KEPT_MARKS: [rune::Mark; 6] = [
    rune::Mark::Bold,
    rune::Mark::Italic,
    rune::Mark::Underline,
    rune::Mark::Strike,
    rune::Mark::Link(String::new()),
    rune::Mark::Color(String::new()),
];

/// A colour text can take, as Gmail's palette names it, readable on a light page and a dark one.
struct Colour {
    name: &'static str,
    hex: &'static str,
    swatch: Icon,
}

const fn colour(name: &'static str, hex: &'static str, swatch: &'static str) -> Colour {
    Colour { name, hex, swatch: Icon { name: hex, view: 16.0, body: swatch } }
}

/// The colours the bar offers. Each is the message's own, not the window's: it goes with the mail.
static COLOURS: [Colour; 6] = [
    colour("Grey", "#5f6368", r##"<rect x="2" y="2" width="12" height="12" rx="3" fill="#5f6368"/>"##),
    colour("Red", "#d93025", r##"<rect x="2" y="2" width="12" height="12" rx="3" fill="#d93025"/>"##),
    colour("Orange", "#e37400", r##"<rect x="2" y="2" width="12" height="12" rx="3" fill="#e37400"/>"##),
    colour("Green", "#188038", r##"<rect x="2" y="2" width="12" height="12" rx="3" fill="#188038"/>"##),
    colour("Blue", "#1a73e8", r##"<rect x="2" y="2" width="12" height="12" rx="3" fill="#1a73e8"/>"##),
    colour("Purple", "#9334e6", r##"<rect x="2" y="2" width="12" height="12" rx="3" fill="#9334e6"/>"##),
];

/// The message's editor for `text`, formatted as `formatting` says, taking only what mail carries.
pub(crate) fn edit(text: &str, formatting: &Formatting) -> TextEdit {
    let marks = formatting.marks.iter().map(|marked| MarkRange::new(marked.range.clone(), rune_mark(&marked.mark)));
    let (blocks, breaks) = blocks(formatting, text.split('\n').count(), 0, Block::Paragraph);
    TextEdit::from_parts(text, marks.collect(), blocks).with_soft_breaks(breaks).allow_marks(KEPT_MARKS).allow_blocks([
        Block::Bullet(0),
        Block::Numbered(0),
        Block::Quote,
    ])
}

/// What each of the `count` lines `formatting` formats is in the editor, where they start at line `first`, and
/// which of the editor's lines go on after a break in the item before them: `before`, for the first.
fn blocks(formatting: &Formatting, count: usize, first: usize, before: Block) -> (Vec<Block>, Vec<u32>) {
    let (mut blocks, mut breaks) = (Vec::with_capacity(count), Vec::new());
    for index in 0..count {
        // What goes on after a break in an item is a line of the item.
        let item = Some(blocks.last().copied().unwrap_or(before)).filter(|block: &Block| block.list_level().is_some());
        match (formatting.line(index), item, u32::try_from(first + index)) {
            (Line::Continued, Some(item), Ok(at)) => {
                blocks.push(item);
                breaks.push(at);
            }
            (line, ..) => blocks.push(block(line)),
        }
    }
    (blocks, breaks)
}

/// How `body` is formatted, as the draft keeps it.
pub(crate) fn of(body: &TextEdit) -> Formatting {
    let marks = body
        .marks()
        .iter()
        .filter_map(|marked| Some(Marked { range: marked.range(), mark: mark(&marked.mark)? }))
        .collect();
    let breaks = body.soft_breaks();
    let continues = |index: usize| u32::try_from(index).is_ok_and(|at| breaks.binary_search(&at).is_ok());
    let lines = body.blocks().iter().enumerate().map(|(index, &block)| match block.list_level() {
        Some(_) if continues(index) => Line::Continued,
        _ => line(block),
    });
    let mut formatting = Formatting { marks, lines: lines.collect() };
    while formatting.lines.last() == Some(&Line::Paragraph) {
        formatting.lines.pop();
    }
    formatting
}

/// Puts `text`, formatted as `formatted` says, over `target` of `body`, as one step to take back, and selects
/// it. A line it shares with words around it stays what that line is.
pub(crate) fn put_over(body: &mut TextEdit, target: Range<usize>, text: &str, formatted: &Formatting) {
    let starts = body.text[..target.start].chars().next_back().is_none_or(|c| c == '\n');
    let ends = body.text[target.end..].chars().next().is_none_or(|c| c == '\n');
    let start = target.start;
    let (first, count) = (body.text[..start].matches('\n').count(), text.split('\n').count());
    let (lines, breaks) = blocks(formatted, count, first, body.blocks().get(first).copied().unwrap_or_default());
    body.undo_group(|body| {
        body.set_selection(target.start, target.end);
        body.insert(text);
        body.set_selection(start, start + text.len());
        for mark in KEPT_MARKS {
            body.remove_mark(&mark);
        }
        let mut at = start;
        for (index, (words, line)) in text.split('\n').zip(lines).enumerate() {
            if (index > 0 || starts) && (index + 1 < count || ends) {
                body.set_selection(at, at + words.len());
                body.set_block(line);
            }
            at += words.len() + 1;
        }
        let mut breaks = [body.soft_breaks(), &breaks].concat();
        breaks.sort_unstable();
        breaks.dedup();
        body.set_soft_breaks(breaks);
        for Marked { range, mark } in &formatted.marks {
            let range = start + range.start..start + range.end;
            match rune_mark(mark) {
                rune::Mark::Pill(id) => {
                    let label = body.text[range.clone()].to_owned();
                    body.replace_with_pill(range, id, &label);
                }
                mark => {
                    body.set_selection(range.start, range.end);
                    body.set_mark(mark);
                }
            }
        }
    });
    body.set_selection(start, start + text.len());
}

/// What a picture's pill is called in the editor: [`PICTURE`], its Content-ID and, where it doesn't show at
/// its own size, how wide it does, [`WIDE`] before that.
pub(crate) fn picture_pill(content_id: &str, width: Option<u32>) -> String {
    match width {
        Some(width) => format!("{PICTURE}{content_id}{WIDE}{width}"),
        None => format!("{PICTURE}{content_id}"),
    }
}

/// The Content-ID of the picture pill `pill` is, if it is one, and how wide it shows.
pub(crate) fn pictured(pill: &str) -> Option<(&str, Option<u32>)> {
    let picture = pill.strip_prefix(PICTURE)?;
    let sized = picture.rsplit_once(WIDE).and_then(|(id, width)| Some((id, Some(width.parse().ok()?))));
    Some(sized.unwrap_or((picture, None)))
}

/// What a pill standing for a picture is called before its Content-ID.
const PICTURE: &str = "picture:";

/// What stands between a picture's Content-ID and how wide it shows: no Content-ID Ore makes has one.
const WIDE: char = '*';

fn rune_mark(mark: &Mark) -> rune::Mark {
    match mark {
        Mark::Picture { id, width } => rune::Mark::Pill(picture_pill(id, *width)),
        Mark::Bold => rune::Mark::Bold,
        Mark::Italic => rune::Mark::Italic,
        Mark::Underline => rune::Mark::Underline,
        Mark::Strike => rune::Mark::Strike,
        Mark::Link(href) => rune::Mark::Link(href.clone()),
        Mark::Color(color) => rune::Mark::Color(color.clone()),
    }
}

fn mark(mark: &rune::Mark) -> Option<Mark> {
    Some(match mark {
        rune::Mark::Bold => Mark::Bold,
        rune::Mark::Italic => Mark::Italic,
        rune::Mark::Underline => Mark::Underline,
        rune::Mark::Strike => Mark::Strike,
        rune::Mark::Link(href) => Mark::Link(href.clone()),
        rune::Mark::Color(color) => Mark::Color(color.clone()),
        rune::Mark::Pill(pill) => {
            let (id, width) = pictured(pill)?;
            Mark::Picture { id: id.to_owned(), width }
        }
        _ => return None,
    })
}

fn block(line: Line) -> Block {
    match line {
        Line::Paragraph | Line::Continued => Block::Paragraph,
        Line::Bullet(level) => Block::Bullet(level),
        Line::Numbered(level) => Block::Numbered(level),
        Line::Quote => Block::Quote,
    }
}

fn line(block: Block) -> Line {
    match block {
        Block::Bullet(level) => Line::Bullet(level),
        Block::Numbered(level) => Line::Numbered(level),
        Block::Quote => Line::Quote,
        _ => Line::Paragraph,
    }
}

/// Does `format` to composer `id`'s message at `now`, the keyboard going to it.
pub(crate) fn apply<H: ComposerHost>(host: &mut H, id: ComposerId, format: Format, now: f64) {
    change(host, id, now, |body| format.apply(body));
}

/// Gives what is selected in composer `id`'s message, or what is typed next, `colour` at `now`:
/// none takes the colour off.
pub(crate) fn colour_with<H: ComposerHost>(host: &mut H, id: ComposerId, colour: Option<&str>, now: f64) {
    stop_asking(host, id);
    change(host, id, now, |body| body.set_color(colour));
}

/// Changes composer `id`'s message with `change` at `now`, as the person did: the draft takes it,
/// and the keyboard goes back to the message.
pub(crate) fn change<H: ComposerHost>(host: &mut H, id: ComposerId, now: f64, change: impl FnOnce(&mut TextEdit)) {
    let Some(writing) = host.dock_mut().writing_mut(id) else { return };
    if writing.assist.is_working() {
        return;
    }
    change(writing.edit_mut(Field::Body));
    writing.typed(Field::Body, now);
    writing.focus(Field::Body);
}

/// The formatting bar under composer `id`'s message, its colour menu laid in `layer`; nothing
/// while the person hides it.
pub(crate) fn bar<H: ComposerHost>(
    host: &H,
    id: ComposerId,
    writing: &Writing,
    k: &Kit,
    layer: &mut Vec<El>,
) -> Option<El> {
    if !writing.shows_formatting {
        return None;
    }
    let body = writing.edit(Field::Body);
    let button = |format: Format| {
        let mut button = IconButton::new(format.icon())
            .variant(IconButtonVariant::GhostMuted)
            .label(format.title())
            .pressed(format.is_on(body))
            .on_press(move |host: &mut H, tx: &mut Tx| apply(host, id, format, tx.clock()));
        if !format.applies(body) || writing.assist.is_working() {
            button = button.state(rune_kit::State::Disabled);
        }
        button.build(k).key(id.key(&format!("format-{}", format.name())))
    };
    let mut bar = row().key(id.key("format-bar")).w_full().px(space::MD).center_y();
    for (index, group) in BAR.iter().enumerate() {
        if index > 0 {
            bar = bar.child(el().w(1.0).h(space::MD).fill(k.c.border_muted).mx(space::XS));
        }
        bar = bar.children(group.iter().map(|&format| button(format)));
        if index == 0 {
            bar = bar.child(colours(host, id, body, k, layer));
        }
    }
    Some(bar.child(crate::link::button(host, id, body, k)))
}

/// The text colour button and the menu of colours it opens.
fn colours<H: ComposerHost>(host: &H, id: ComposerId, body: &TextEdit, k: &Kit, layer: &mut Vec<El>) -> El {
    let open = matches!(host.dock().composer(id).and_then(|c| c.questions.asked()), Some(Asking::Colour));
    let active = body.active_color().map(str::to_owned);
    let trigger = IconButton::new(&icons::TEXT_COLOR)
        .variant(IconButtonVariant::GhostMuted)
        .label("Text Colour")
        .expanded(open)
        .pressed(active.is_some())
        .on_press(move |host: &mut H| if open { stop_asking(host, id) } else { ask(host, id, Asking::Colour) });
    let default = MenuItem::new("Default")
        .key(id.key("color-default"))
        .checked(active.is_none())
        .on_select_tx(move |host: &mut H, tx: &mut Tx| colour_with(host, id, None, tx.clock()));
    let offered = COLOURS.iter().map(|colour| {
        let hex = colour.hex;
        MenuItem::new(colour.name)
            .key(id.key(&format!("color-{}", colour.name.to_lowercase())))
            .icon(&colour.swatch)
            .checked(active.as_deref() == Some(hex))
            .on_select_tx(move |host: &mut H, tx: &mut Tx| colour_with(host, id, Some(hex), tx.clock()))
    });
    let menu = Menu::new(id.key("color-menu"))
        .label("Text Colour")
        .trigger(trigger.build(k).key(id.key("format-color")))
        .open(open)
        .on_close(move |host: &mut H| stop_asking(host, id));
    offered.fold(menu.item(default).separator(), Menu::item).build(k, layer)
}

#[cfg(test)]
mod tests;

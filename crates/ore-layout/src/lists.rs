//! Lists: their items one under another, each beside its marker.

use ore_core::document::{Block, Item, List, ListKind, Marker, READING, Space, Style};

use crate::boxes::{Case, Edges, Size};
use crate::engine::{Engine, Laid, Room, Setting};
use crate::floats::{Beside, Floats};
use crate::text::plain_font;
use crate::{Font, Fragment, Manner, Marked, Shown};

/// The room a browser keeps for a list's markers.
const INDENT: f32 = 40.0;

/// How far from its item a browser draws a dot, by the size of the item's text.
const DOT: f32 = 18.0 / 14.0;

/// How far after a dot in its first line an item's words start, the same way.
const AFTER_DOT: f32 = 11.0 / 14.0;

impl<'d> Engine<'d, '_> {
    /// How much room the markers of `list` stand in, in a room `width` wide.
    pub fn markers_room(&self, list: &List, width: f32) -> f32 {
        match (&self.manner, list.indent) {
            (_, Some(indent)) => indent.of(width).max(0.0),
            (Manner::Designed, None) => INDENT,
            (Manner::Read(reading), None) => {
                let font = plain_font(reading.body.size);
                let widths = markers(list, 0).map(|marker| self.measure.advance(&marker, &font));
                widths.fold(reading.marker, f32::max) + reading.marker_gap
            }
        }
    }

    pub fn list(
        &self,
        list: &'d List,
        size: Size,
        room: Room,
        setting: Setting,
        beside: Option<Beside<'_>>,
    ) -> Laid<'d> {
        let look = &list.look;
        let case = Case::of(look, size, room);
        let inner = case.room();
        let indent = self.markers_room(list, room.width);
        let left = if setting.is_right_to_left() { 0.0 } else { indent };
        let within = Room { width: (inner.width - indent).max(0.0), height: inner.height };

        let mut own = Floats::default();
        let is_apart = beside.is_none() || crate::thing::Thing::List(list).is_apart();
        let mut around = match beside {
            Some(beside) if !is_apart => beside,
            _ => own.beside(),
        };
        let mut beside = around.moved([case.edges.left() + left, case.edges.top()]);
        let inside = Setting { lists: setting.lists.saturating_add(1), ..setting };

        let mut content = Laid::default();
        let mut down = 0.0;
        let mut below = Space::default();
        for (item, marker) in list.items.iter().zip(markers(list, setting.lists)) {
            down += self.between(below.meet(item.above), content.fragments.is_empty());
            below = item.below;
            down = beside.below(item.look.clear, down);
            let laid = self.item(item, marker, within, inside, &mut beside.moved([0.0, down]));
            let height = laid.size[1];
            content.add(laid, [left, down]);
            down += height;
        }
        content.size = [inner.width, down + self.space(below)];
        if is_apart {
            let bottom = own.bottom() - case.edges.top();
            content.size[1] = content.size[1].max(bottom);
        }
        let height = case.tall(content.size[1]);
        self.enclose(look, None, &case, height, content)
    }

    /// The room between two items, or above the first.
    fn between(&self, space: Space, is_first: bool) -> f32 {
        let height = self.space(space);
        match &self.manner {
            Manner::Read(reading) if !is_first => height.max(reading.item),
            _ => height,
        }
    }

    fn item(&self, item: &'d Item, marker: String, room: Room, setting: Setting, beside: &mut Beside<'_>) -> Laid<'d> {
        let look = &item.look;
        let mut setting = setting.within(look);
        let edges = Edges::of(look, room.width);
        let margin = look.margin.map(|margin| margin.of(room.width));
        let width = (room.width - margin.left - margin.right).max(0.0);
        let case = Case::of(look, Size { width, height: None }, room);
        let style = first_style(&item.blocks);
        let size = style.size.map_or_else(|| self.reading_size(), |size| self.read(size.get()));
        let marked = (!marker.is_empty()).then(|| self.marker(marker, size, style));
        let own = marked.as_ref().map_or(0.0, |marked| marked.size[0]);
        let is_dot = marked.as_ref().is_some_and(|marked| marked.is_dot);
        if item.inside {
            setting.lead = if is_dot { size * AFTER_DOT } else { own };
        }
        let inside = beside.moved([margin.left + edges.left(), edges.top()]);
        let mut content = self.within(look, &item.blocks, case.room(), setting, Some(inside));
        if let Some(marked) = &marked
            && content.first.is_none()
        {
            // One with nothing in it is as tall as its marker.
            content.size[1] = content.size[1].max(marked.size[1]);
        }
        let first = content.first;
        let height = case.tall(content.size[1]);
        let mut laid = self.enclose(look, None, &case, height, content);
        laid.shift([margin.left, 0.0]);
        if let Some(marked) = marked {
            let top = edges.top() + first.map_or(0.0, |first| first - marked.baseline);
            let far = match &self.manner {
                _ if item.inside => -own,
                Manner::Designed if is_dot => size * DOT - own,
                Manner::Designed => 0.0,
                Manner::Read(reading) => reading.marker_gap,
            };
            let from = if item.inside { margin.left + edges.left() } else { margin.left };
            let left = if setting.is_right_to_left() { margin.left + width + far } else { from - far - own };
            let Marking { text, font, size: taken, baseline, .. } = marked;
            let shown = Shown::Marker(Marked { text, font, baseline, color: style.color });
            laid.fragments.insert(0, Fragment::new([left, top], taken, shown));
        }
        laid.size[0] = room.width;
        laid
    }

    /// The marker `text`, as large as the text beside it, a number in its type too.
    fn marker(&self, text: String, size: f32, style: Style) -> Marking {
        let is_dot = !text.starts_with(char::is_alphanumeric);
        let mut font = plain_font(size);
        if !is_dot && self.manner == Manner::Designed {
            (font.family, font.weight, font.italic) = (style.family, style.weight, style.italic);
        }
        let extents = self.measure.extents(&font);
        let height = extents.ascent.round() + extents.descent.round();
        // A number stands a space before its item.
        let space =
            if is_dot || !matches!(self.manner, Manner::Designed) { 0.0 } else { self.measure.advance(" ", &font) };
        let width = self.measure.advance(&text, &font) + space;
        Marking { text, font, size: [width, height], baseline: extents.ascent.round(), is_dot }
    }

    /// How large text is that says nothing of it.
    fn reading_size(&self) -> f32 {
        match &self.manner {
            Manner::Designed => READING,
            Manner::Read(reading) => reading.body.size,
        }
    }
}

/// A marker, measured.
struct Marking {
    text: String,
    font: Font,
    size: [f32; 2],
    baseline: f32,
    is_dot: bool,
}

/// How the first words in `blocks` are set.
fn first_style(blocks: &[Block]) -> Style {
    for block in blocks {
        match block {
            Block::Paragraph(text) | Block::Preformatted(text) => return text.base(),
            Block::Heading(heading) => return heading.text.base(),
            Block::Frame(frame) | Block::Quote(frame) => return first_style(&frame.blocks),
            Block::Space(_) => {}
            _ => break,
        }
    }
    Style::default()
}

/// What stands before each item of `list`, one in so many others.
fn markers(list: &List, depth: u8) -> impl Iterator<Item = String> + '_ {
    let mut next = match list.kind {
        ListKind::Bullets => 1,
        ListKind::Numbers { start } => start,
    };
    list.items.iter().map(move |item| {
        let number = item.number.unwrap_or(next);
        next = number.saturating_add(1);
        let own = match (list.kind, depth) {
            (ListKind::Numbers { .. }, _) => Marker::Decimal,
            (ListKind::Bullets, 0) => Marker::Disc,
            (ListKind::Bullets, 1) => Marker::Circle,
            (ListKind::Bullets, _) => Marker::Square,
        };
        marker(if item.marker == Marker::Own { own } else { item.marker }, number)
    })
}

/// What stands before the item `number` of a list.
fn marker(marker: Marker, number: u32) -> String {
    match marker {
        Marker::Nothing => String::new(),
        Marker::Own | Marker::Disc => "•".to_owned(),
        Marker::Circle => "◦".to_owned(),
        Marker::Square => "▪".to_owned(),
        Marker::Decimal => format!("{number}."),
        Marker::LowerLetter => format!("{}.", letters(number, 'a')),
        Marker::UpperLetter => format!("{}.", letters(number, 'A')),
        Marker::LowerRoman => format!("{}.", roman(number).to_lowercase()),
        Marker::UpperRoman => format!("{}.", roman(number)),
    }
}

/// `number` in letters from `first`: a to z, then aa.
fn letters(number: u32, first: char) -> String {
    let mut left = number;
    let mut letters = Vec::new();
    while left > 0 {
        left -= 1;
        letters.push(char::from(first as u8 + (left % 26) as u8));
        left /= 26;
    }
    if letters.is_empty() { number.to_string() } else { letters.into_iter().rev().collect() }
}

/// `number` as the Romans wrote it, as far as they had letters for.
fn roman(number: u32) -> String {
    const NUMERALS: [(u32, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    if !(1..4000).contains(&number) {
        return number.to_string();
    }
    let mut left = number;
    let mut written = String::new();
    for (value, numeral) in NUMERALS {
        while left >= value {
            written.push_str(numeral);
            left -= value;
        }
    }
    written
}

#[cfg(test)]
mod tests;

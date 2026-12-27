//! The colours a mail program writes into the letter of a person who chose none: black words on a
//! white page, links in its own blue, a pale line over the message answered. A letter that has no
//! others is no design, and reads in the reader's own colours as one that says none does: one from
//! Outlook, which writes `color: rgb(0, 0, 0)` round every word, isn't a white page in a dark
//! window.

use super::look::{Color, LineInk, Sides, Style};
use super::{Atom, Block, Canvas, Document, Flex, Frame, Grid, Heading};

/// The lightest each channel of the ink of plain words is: Outlook writes them in `#000000`, Gmail in
/// `#222222` and Yahoo in `#26282a`.
const INK: u8 = 0x33;
/// What Outlook writes links in, not followed and followed, from its oldest theme to its newest.
const LINKS: [Color; 6] = [
    Color::rgb(0x00, 0x00, 0xff),
    Color::rgb(0x80, 0x00, 0x80),
    Color::rgb(0x05, 0x63, 0xc1),
    Color::rgb(0x95, 0x4f, 0x72),
    Color::rgb(0x46, 0x78, 0x86),
    Color::rgb(0x96, 0x60, 0x7d),
];
/// The line drawn over the header of the message answered: by Outlook in 2007 and 2010, by it since,
/// and by Windows Mail.
const OVER_HEADER: [Color; 3] =
    [Color::rgb(0xb5, 0xc4, 0xdf), Color::rgb(0xe1, 0xe1, 0xe1), Color::rgb(0xe5, 0xe5, 0xe5)];

impl Document {
    /// The page left to its reader's own colours where it is a letter: where it says nothing of the
    /// colour schemes it reads in, and has no colour but those a mail program writes.
    pub fn or_letter(self) -> Self {
        let on_paper = self.canvas.layers.is_empty()
            && match self.canvas.fill {
                None => true,
                // A picture may be drawn for the white around it.
                Some(fill) => fill == Color::WHITE && self.images().is_empty(),
            };
        if self.color_scheme().is_none() || !on_paper {
            return self;
        }
        let mut blocks = self.blocks.clone();
        leave_to_reader(&mut blocks);
        let letter = Self::new(blocks, self.sources().to_vec());
        if letter.color_scheme().is_some() {
            return self;
        }
        let families = self.families().to_vec();
        let is_partial = self.is_partial();
        letter.on(Canvas { fill: None, ..self.canvas }).with_families(families).read_in_part(is_partial)
    }
}

/// Leaves to the reader the colours in `blocks` such as a mail program writes.
fn leave_to_reader(blocks: &mut [Block]) {
    for block in blocks {
        match block {
            Block::Paragraph(text) | Block::Preformatted(text) | Block::Heading(Heading { text, .. }) => {
                text.restyle(leave_style);
                for atom in text.atoms_mut() {
                    if let Atom::Frame(frame) = atom {
                        leave_box(frame);
                    }
                }
            }
            Block::Quote(frame) | Block::Frame(frame) => leave_box(frame),
            Block::List(list) => list.items.iter_mut().for_each(|item| leave_to_reader(&mut item.blocks)),
            Block::Table(table) => {
                leave_to_reader(&mut table.caption);
                table.rows.iter_mut().flatten().for_each(|cell| leave_to_reader(&mut cell.blocks));
            }
            Block::Flex(Flex { items, .. }) | Block::Grid(Grid { items, .. }) => items.iter_mut().for_each(leave_box),
            Block::Image(_) | Block::Rule | Block::Space(_) => {}
        }
    }
}

/// Leaves to the reader the colours of `style`, of words `in_link` or not, where all of them are such
/// as a mail program writes.
fn leave_style(style: &mut Style, in_link: bool) {
    let is_ink = |ink: Color| ink.a == u8::MAX && ink.r.max(ink.g).max(ink.b) <= INK;
    let is_written =
        [style.color, style.rule].into_iter().flatten().all(|ink| is_ink(ink) || in_link && LINKS.contains(&ink));
    if is_written && style.background.is_none_or(|fill| fill == Color::WHITE) {
        (style.color, style.rule, style.background) = (None, None, None);
    }
}

/// Leaves to the reader what is in `frame`, and the line over it where it has no other, as the
/// header of the message answered does.
fn leave_box(frame: &mut Frame) {
    let Sides { top, right, bottom, left } = &mut frame.look.border;
    let is_alone = ![right, bottom, left].into_iter().any(|border| border.shows());
    if is_alone && matches!(top.ink, LineInk::Of(ink) if OVER_HEADER.contains(&ink)) {
        top.ink = LineInk::Reader;
    }
    leave_to_reader(&mut frame.blocks);
}

#[cfg(test)]
mod tests;

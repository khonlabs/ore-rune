//! A block of text: its words, and the pictures, buttons and boxes standing among them, in lines
//! round the boxes set to a side.
//!
//! It is read once into [`Pieces`], each measured and none of which a line breaks in but where a
//! word is longer than its line; lines are then filled with them in whatever width the block comes to
//! have.

mod lines;
mod parts;
mod pieces;

pub(crate) use pieces::{Pieces, plain_font};

use ore_core::document::{Block, Text};

use crate::engine::Engine;
use crate::thing::Thing;
use crate::wide::Wide;

/// The text `block` is, where it is some.
fn text_of(block: &Block) -> Option<&Text> {
    block.text()
}

/// How wide a word is kept whole where a page gives way to its room: a long one, but no address.
const LONGEST_KEPT: f32 = 160.0;

impl<'d> Engine<'d, '_> {
    /// How wide the text `block` is asks to be: as its longest unbreakable run at least, and as its
    /// longest line as written at most.
    pub fn text_asks(&self, block: &'d Block) -> Wide {
        let Some(text) = text_of(block) else { return Wide::default() };
        let set = self.pieces(block, text);
        let atoms: Vec<Option<Wide>> = text
            .atoms()
            .iter()
            .map(|standing| (!standing.atom.look().is_placed()).then(|| self.asks_around(Thing::from(&standing.atom))))
            .collect();
        let floats = |index: usize| text.atoms()[index].atom.look().float.is_some();
        let indent = text.indent().of(0.0);
        // What the run since the last place a line may break comes to, and the line since the last
        // it must, with the spaces that end it apart.
        let (mut run, mut line, mut spaces) = (indent, indent, 0.0);
        let mut beside = 0.0;
        let mut wide = Wide::default();
        for piece in &set.pieces {
            if piece.breaks || self.gives && piece.may_give {
                run = 0.0;
            }
            let own = match piece.kind {
                pieces::Kind::End => {
                    (run, line, spaces) = (0.0, 0.0, 0.0);
                    continue;
                }
                pieces::Kind::Space => {
                    spaces += piece.width;
                    continue;
                }
                pieces::Kind::Atom(index) => match atoms[index] {
                    Some(own) if floats(index) => {
                        beside += own.most;
                        wide = wide.over(Wide { least: own.least, most: line + beside });
                        continue;
                    }
                    Some(own) => own,
                    None => continue,
                },
                pieces::Kind::Word { .. } => {
                    let least = if self.gives { piece.least.min(LONGEST_KEPT) } else { piece.least };
                    Wide { least, most: piece.width }
                }
                _ => Wide { least: piece.width, most: piece.width },
            };
            // Spaces inside a run that no line breaks in are part of it.
            run += if run == 0.0 { 0.0 } else { spaces } + own.least;
            line += spaces + own.most;
            spaces = 0.0;
            wide = wide.over(Wide { least: run, most: line + beside });
        }
        wide
    }
}

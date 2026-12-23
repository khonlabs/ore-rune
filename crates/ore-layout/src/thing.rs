//! What a page sets as a box: everything on it but words, rules and the room between.

use std::sync::LazyLock;

use ore_core::document::{Atom, Block, Flex, Frame, Grid, Image, List, Look, Overflow, Table};

use crate::Manner;

/// The look of a quote the reader draws: whatever its page or its sender's program says of it, such
/// as the room a browser keeps beside one.
static QUOTED: LazyLock<Look> = LazyLock::new(Look::default);

/// A box, whatever it holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Thing<'d> {
    Frame(&'d Frame),
    /// What someone else wrote, as the reader draws it.
    Quote(&'d Frame),
    List(&'d List),
    Table(&'d Table),
    Image(&'d Image),
    Flex(&'d Flex),
    Grid(&'d Grid),
}

impl<'d> Thing<'d> {
    /// The box `block` is, where it is one: a page its sender designed draws its own quotes.
    pub fn of(block: &'d Block, manner: &Manner) -> Option<Self> {
        Some(match block {
            Block::Frame(frame) => Self::Frame(frame),
            Block::Quote(frame) if matches!(manner, Manner::Designed) => Self::Frame(frame),
            Block::Quote(frame) => Self::Quote(frame),
            Block::List(list) => Self::List(list),
            Block::Table(table) => Self::Table(table),
            Block::Image(image) => Self::Image(image),
            Block::Flex(flex) => Self::Flex(flex),
            Block::Grid(grid) => Self::Grid(grid),
            Block::Paragraph(_) | Block::Heading(_) | Block::Preformatted(_) | Block::Rule | Block::Space(_) => {
                return None;
            }
        })
    }

    pub fn look(self) -> &'d Look {
        match self {
            Self::Quote(_) => &QUOTED,
            _ => self.written(),
        }
    }

    /// Its look as the page has it, which no two boxes share.
    pub fn written(self) -> &'d Look {
        match self {
            Self::Frame(frame) | Self::Quote(frame) => &frame.look,
            Self::List(list) => &list.look,
            Self::Table(table) => &table.look,
            Self::Image(image) => &image.look,
            Self::Flex(flex) => &flex.look,
            Self::Grid(grid) => &grid.look,
        }
    }

    /// Whether boxes set to a side stand beside it whole, rather than beside the lines in it.
    pub fn is_apart(self) -> bool {
        match self {
            Self::Table(_) | Self::Image(_) | Self::Flex(_) | Self::Grid(_) => true,
            Self::Frame(_) | Self::Quote(_) | Self::List(_) => self.look().overflow != Overflow::Shows,
        }
    }
}

impl<'d> From<&'d Atom> for Thing<'d> {
    fn from(atom: &'d Atom) -> Self {
        match atom {
            Atom::Image(image) => Self::Image(image),
            Atom::Frame(frame) => Self::Frame(frame),
        }
    }
}

//! Where everything on a mail page stands: a document's blocks laid out in a given width as a
//! browser lays a page out, before anything is drawn.
//!
//! What comes in is an [`ore_core::document::Document`]'s blocks, the width they have and how text
//! measures ([`Measure`]); what comes out is a tree of [`Fragment`]s: boxes, lines of text and
//! pictures, each at its place and size in points. Nothing here draws, loads or knows Rune, so a
//! layout is tested against a browser's in numbers alone (`tests/`).
//!
//! A page its sender designed is laid out as CSS says ([`Manner::Designed`]): blocks and the boxes
//! set to a side that lines flow round, lines of text with the pictures, badges and boxes in them,
//! tables, flexible rows, grids and placed boxes. Words with no design of their own are laid out as
//! the reader sets them ([`Manner::Read`]), by the same rules.
//!
//! A page wider than its room is laid out again with its widths and pictures giving way
//! ([`layout`]), as a page written for a phone lets them.

#![forbid(unsafe_code)]

mod along;
mod boxes;
mod engine;
mod face;
mod flex;
mod floats;
mod flow;
mod fragment;
mod grid;
mod lists;
mod measure;
mod page;
mod pictures;
mod placed;
mod reach;
mod tables;
mod text;
mod thing;
mod wide;

pub use face::Face;
pub use fragment::{Boxed, Edge, Fragment, Layout, Line, Lines, Marked, Pictured, Shown, Slot};
pub use measure::{Extents, Font, Measure, Own};
pub use page::{Fit, Manner, Page, Reading, Type, layout};

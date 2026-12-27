//! A page read once for each of the windows it tells apart: by their colour scheme, where it says it
//! reads in both, and by their width, where its sheets have rules for narrower ones
//! (`@media (max-width: 600px)`).
//!
//! Its tree and its sheets are read once, and each reading goes through them again, so how many
//! there are is bounded: of the widths a page names, only those its rules use most and a window
//! could be are told apart ([`MAX_WIDTHS`]), fewer the larger the page ([`MAX_READ`]), and windows
//! its sheets come to the same in share a reading.

use ore_core::document::{ColorScheme, Document, Px, Window, Windows};

use super::super::css::{Budget, View, just_under};
use super::super::tree::Tree;
use super::{Builder, Head, Names};

/// The most widths a page's readings tell windows apart at.
const MAX_WIDTHS: usize = 6;

/// The most elements and texts read for the widths of a page, over all its readings.
const MAX_READ: usize = 200_000;

/// The narrowest and widest a page's window is, of any a page tells apart.
const WIDTHS: (f32, f32) = (280.0, 1600.0);

/// How wide the room for a page usually is, where its sheets don't say otherwise.
const USUAL: f32 = 700.0;

/// How wide most mail is designed to be, near which its sheets tell windows apart.
const TYPICAL: f32 = 600.0;

/// How a page is read in some windows.
struct Reading<'s> {
    /// The scheme it says it reads in there.
    scheme: Option<ColorScheme>,
    view: View<'s>,
    /// One of the windows.
    window: Window,
    windows: Vec<Windows>,
}

/// `tree` as a document: as a wide light window reads it, and as others do where that differs.
pub(super) fn read(tree: &Tree, head: &Head<'_>) -> Document {
    let mut readings = told_apart(head, most_widths(tree)).into_iter();
    let read = |reading: &Reading<'_>, names: Names, budget: &mut Budget| {
        let mut builder = Builder::new(reading.view.clone(), reading.window, names, budget);
        tree.read(&mut builder);
        let document = builder.finish();
        match reading.scheme {
            Some(scheme) => document.drawn_in(scheme),
            None => document.or_letter(),
        }
    };
    let Some(first) = readings.next() else { return Document::default() };
    let widest = read(&first, Names::default(), &mut Budget::default());
    // The others share what matching one page spends, whatever the first did.
    let mut budget = Budget::default();
    let mut is_partial = widest.is_partial();
    let mut others: Vec<(Vec<Windows>, Document)> = Vec::new();
    for reading in readings {
        let last = others.last().map_or(&widest, |(_, document)| document);
        let document = read(&reading, Names::on_from(last), &mut budget);
        is_partial |= document.is_partial();
        if is_alike(&document, &widest) {
            continue;
        }
        match others.iter_mut().find(|(_, other)| is_alike(other, &document)) {
            Some((windows, _)) => windows.extend(reading.windows),
            None => others.push((reading.windows, document)),
        }
    }
    let each = others.into_iter().flat_map(|(windows, document)| {
        let windows = joined(windows);
        let documents = std::iter::repeat_n(document, windows.len());
        windows.into_iter().zip(documents)
    });
    widest.with_readings(each.collect()).read_in_part(is_partial)
}

/// Whether two readings show the same, whichever pictures and typefaces others name.
fn is_alike(a: &Document, b: &Document) -> bool {
    (a.color_scheme(), &a.canvas, &a.blocks) == (b.color_scheme(), &b.canvas, &b.blocks)
}

/// The readings the page asks for, each different, telling windows apart at `most` so many widths:
/// the one of a wide light window first.
fn told_apart<'s>(head: &'s Head<'_>, most: usize) -> Vec<Reading<'s>> {
    let widths = widths(head, most);
    let mut readings: Vec<Reading<'s>> = Vec::new();
    for scheme in [ColorScheme::Light, ColorScheme::Dark] {
        for place in (0..=widths.len()).rev() {
            let from = place.checked_sub(1).map_or(Px::ZERO, |before| widths[before]);
            let to = widths.get(place).copied();
            let width = match to {
                Some(to) => just_under(to),
                None => from.max(Px::new(USUAL)),
            };
            let window = Window { scheme, width };
            let reads = head.read_in(window);
            // A page that says nothing of it is written for a light window.
            let window = Window { scheme: reads.unwrap_or_default(), ..window };
            let view = head.sheet.view(window);
            let windows = Windows { scheme: Some(scheme), from, to };
            match readings.iter_mut().find(|known| known.scheme == reads && known.view == view) {
                Some(known) => known.windows.push(windows),
                None => readings.push(Reading { scheme: reads, view, window, windows: vec![windows] }),
            }
        }
    }
    readings
}

/// How many widths may tell windows apart, each read in both schemes, for all of it to be read in
/// time.
fn most_widths(tree: &Tree) -> usize {
    (MAX_READ / (2 * tree.len().max(1))).saturating_sub(1).min(MAX_WIDTHS)
}

/// The widths to tell windows apart at, `most` of them, from the narrowest: those most rules do,
/// and of those as many do, the nearest a page's own width.
fn widths(head: &Head<'_>, most: usize) -> Vec<Px> {
    let within = |width: Px| (WIDTHS.0..=WIDTHS.1).contains(&width.get());
    let mut widths: Vec<(Px, usize)> = head.sheet.widths().into_iter().filter(|(width, _)| within(*width)).collect();
    let far = |width: Px| (width.get() - TYPICAL).abs();
    widths.sort_by(|(a, uses), (b, others)| others.cmp(uses).then(far(*a).total_cmp(&far(*b))).then(a.cmp(b)));
    let mut widths: Vec<Px> = widths.into_iter().take(most).map(|(width, _)| width).collect();
    widths.sort_unstable();
    widths
}

/// `windows` in as few as they come to: those side by side as one, and those of either scheme.
fn joined(mut windows: Vec<Windows>) -> Vec<Windows> {
    windows.sort_by_key(|windows| (windows.scheme == Some(ColorScheme::Dark), windows.from));
    let mut together: Vec<Windows> = Vec::with_capacity(windows.len());
    for next in windows {
        match together.last_mut() {
            Some(last) if last.scheme == next.scheme && last.to == Some(next.from) => last.to = next.to,
            _ => together.push(next),
        }
    }
    let (light, dark): (Vec<_>, Vec<_>) =
        together.iter().partition(|windows| windows.scheme == Some(ColorScheme::Light));
    let either = |windows: &Windows| Windows { scheme: None, ..*windows };
    if light.iter().map(either).eq(dark.iter().map(either)) { light.iter().map(either).collect() } else { together }
}

#[cfg(test)]
mod tests;

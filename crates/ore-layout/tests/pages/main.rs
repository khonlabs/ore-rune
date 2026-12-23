//! Mail pages laid out by Ore, compared with where a browser puts everything on them.
//!
//! Each `<page>.html` here is a page we wrote, about one thing mail does, and `<page>.<width>.txt`
//! where Chromium shows what is on it in a window that wide: `scripts/layout-reference/measure.js`
//! takes those, and `page.js` beside it says how they read. This lays the same page out in the same
//! width, in the same typeface (`metrics.rs`), and fails for every page with something more than
//! [`TOLERANCE`] pixels from its place there, missing or too many.
//!
//! - `PAGES=table- cargo test -p ore-layout --test pages` compares the pages whose names start with
//!   that alone, and says all that is wrong with each.
//! - `PAGES_REPORT=/tmp/report.txt` writes all that is wrong with every page there.
//!
//! `known.txt` names the pages Ore doesn't lay out as a browser does and why, one to a line. A page
//! in it that comes right fails too, so the list only gets shorter.
//!
//! What no browser says, `reading.rs` tests: words set as the reader sets them, pages that give way
//! to their room, and which texts a page's lines come to. `damaged.rs` lays out what nobody would send.

#![allow(clippy::expect_used, reason = "a page that can't be read is a failure to say, not to get over")]

mod compare;
mod damaged;
mod metrics;
mod reading;
mod shown;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::{env, fs};

use ore_core::document::{Block, ColorScheme, Px, Window};
use ore_layout::{Fit, Manner, Page, layout};

use compare::differences;
use metrics::TestType;
use shown::Shown;

/// How far, in pixels, a thing may stand from its place in a browser: room for rounding, and for
/// nothing else.
const TOLERANCE: f32 = 1.0;

/// How wide a page is laid out where it doesn't say.
const WIDTH: u16 = 640;

/// The room a browser leaves between a page and its edges where the page doesn't say.
const EDGE: f32 = 8.0;

#[test]
fn pages_stand_where_a_browser_puts_them() {
    let chosen = env::var_os("PAGES").unwrap_or_default().to_string_lossy().into_owned();
    let known = known();
    let pages = pages();
    let mut problems: Vec<String> = known
        .keys()
        .filter(|name| !pages.iter().any(|(page, _)| page == *name))
        .map(|name| format!("known.txt names {name}, which is no page here"))
        .collect();
    let mut report = String::new();
    let mut wrong = Vec::new();
    let mut compared = 0;
    for (name, html) in pages.iter().filter(|(name, _)| name.starts_with(&chosen)) {
        let mut right = true;
        for width in widths(html) {
            let file = format!("{name}.{width}.txt");
            let Ok(reference) = fs::read_to_string(folder().join(&file)) else {
                problems.push(format!("{file} is missing: take it with scripts/layout-reference/measure.js {name}"));
                continue;
            };
            let expected = Shown::read(&reference).unwrap_or_else(|line| panic!("{file}: can't read \"{line}\""));
            let found = differences(&expected, &shown(html, f32::from(width)), TOLERANCE);
            compared += 1;
            if !found.is_empty() {
                right = false;
                let shown = expected.things.len() + 1;
                report.push_str(&format!("{name} at {width}: {} of {shown} wrong\n", found.len()));
                found.iter().for_each(|difference| report.push_str(&format!("    {difference}\n")));
                wrong.push((format!("{name} at {width}"), found, known.contains_key(name)));
            }
        }
        if right && known.contains_key(name) {
            problems.push(format!("{name} stands as in a browser now: take it out of known.txt"));
        }
    }
    assert!(compared > 0, "no page's name starts with \"{chosen}\"");

    if let Some(path) = env::var_os("PAGES_REPORT") {
        fs::write(&path, &report).expect("the report can be written where PAGES_REPORT says");
    }
    let unexpected: Vec<_> = wrong.iter().filter(|(_, _, known)| !known).collect();
    if unexpected.is_empty() && problems.is_empty() {
        return;
    }
    let mut message = format!("{} of {compared} layouts stand as in a browser\n", compared - wrong.len());
    problems.iter().for_each(|problem| message.push_str(&format!("{problem}\n")));
    if chosen.is_empty() {
        for (page, found, _) in unexpected {
            message.push_str(&format!("{page}: {} wrong, first {}\n", found.len(), found[0]));
        }
        message.push_str("PAGES=<name> says all that is wrong with a page, PAGES_REPORT=<file> with every one");
    } else {
        message.push_str(&report);
    }
    panic!("{message}");
}

/// What Ore shows of the page `html` in a window `width` pixels wide, and where.
fn shown(html: &str, width: f32) -> Shown {
    let document = ore_mime::document::from_html(html);
    let document = document.in_window(Window { scheme: ColorScheme::Light, width: Px::new(width) });
    let margin = document.canvas.margin.map(|side| side.map_or(EDGE, Px::get));
    let padding = document.canvas.padding.map(Px::get);
    let page = Page { width, margin, padding, fit: Fit::Fill, manner: Manner::Designed };
    let blocks: Vec<&Block> = document.blocks.iter().collect();
    Shown::of(&layout(&blocks, &page, &TestType::new(document)))
}

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/pages")
}

/// Every page's name and HTML, by name.
fn pages() -> Vec<(String, String)> {
    let mut pages: Vec<_> = fs::read_dir(folder())
        .expect("the pages are beside this file")
        .map(|entry| entry.expect("the folder can be read").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "html"))
        .map(|path| {
            let name = path.file_stem().expect("a page has a name").to_string_lossy().into_owned();
            (name, fs::read_to_string(&path).expect("a page is text"))
        })
        .collect();
    pages.sort();
    pages
}

/// The widths a page asks to be laid out at: `<!-- widths: 640 320 -->`.
fn widths(html: &str) -> Vec<u16> {
    let Some((_, rest)) = html.split_once("<!-- widths:") else {
        return vec![WIDTH];
    };
    let (named, _) = rest.split_once("-->").expect("a comment ends");
    named.split_whitespace().map(|width| width.parse().expect("a width is a number of pixels")).collect()
}

/// The pages `known.txt` names, each with its reason.
fn known() -> BTreeMap<String, String> {
    let list = fs::read_to_string(folder().join("known.txt")).expect("known.txt is beside this file");
    list.lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let (name, reason) = line.split_once(' ').unwrap_or_else(|| panic!("known.txt says no reason: {line}"));
            (name.to_owned(), reason.to_owned())
        })
        .collect()
}

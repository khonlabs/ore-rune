//! Draws HTML pages as Ore does, one picture a page and width, to look at beside a browser's:
//!
//! ```sh
//! cargo run -p ore-page --example page -- [--dark] <out directory> <widths, as 480,700> <page.html>…
//! ```
//!
//! `--dark` draws them in a window of the dark appearance. Each is written as `<page>.<width>.ppm`,
//! as far down as [`TALLEST`], and how long its first frame took is said, and one that draws it
//! again. A picture at `https://pictures.example/<W>x<H>.png` is a grey one that large with a dark
//! frame, and any other is missing.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;
use std::{env, error, fs, path::Path};

use ore_core::document::{Document, Href, ImageSource, SourceId};
use ore_page::{Amount, Picture, Room, Source};
use ore_ui::prose::TextScale;
use ore_ui::{Contrast, PaneStyle, Theme};
use rune::{Cx, El, Env, Image, ImageCache, Runtime, Tx};

/// What its pictures are drawn in, and the two pixels at their edges.
const GREY: u8 = 170;
const FRAME: u8 = 60;

/// How far down a page its picture goes, in points: about as tall as Rune takes one.
const TALLEST: f32 = 16_000.0;

/// The key of what is drawn.
const PAGE: &str = "page";

/// The key of the window it is drawn in.
const WINDOW: &str = "window";

struct Host {
    document: Document,
    pictures: HashMap<SourceId, Image>,
    theme: Theme,
    is_dark: bool,
}

#[derive(Clone, Copy)]
struct Drawn;

impl Source<Host> for Drawn {
    fn key(self, part: &str) -> String {
        if part == "body" { PAGE.to_owned() } else { format!("{PAGE}-{part}") }
    }

    fn picture(self, host: &Host, source: SourceId) -> Picture<'_> {
        host.pictures.get(&source).map_or(Picture::Unavailable, Picture::Loaded)
    }

    fn loads_remote_images(self, _: &Host) -> bool {
        true
    }

    fn follows_links(self) -> bool {
        true
    }

    fn follow(self, _: &mut Host, _: &Href, _: &mut Tx) {}
}

fn view(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(host.is_dark, Contrast::Standard, PaneStyle::Separate);
    let page = ore_page::view(host, Drawn, &host.document, Amount::Whole, Room::Across, scheme, TextScale::default());
    rune::col().w_full().key(WINDOW).fill(scheme.kit.c.page).child(page)
}

/// The pictures of `document`, decoded.
fn pictures(document: &Document) -> HashMap<SourceId, Image> {
    let (wake, woken) = mpsc::channel();
    let cache = ImageCache::new(Arc::new(move || wake.send(()).unwrap_or(())));
    let grey = |source: &ImageSource| {
        let ImageSource::Remote(address) = source else { return None };
        let size = address.as_str().strip_prefix("https://pictures.example/")?.strip_suffix(".png")?;
        let (width, height) = size.split_once('x')?;
        let (width, height) = (width.parse::<u32>().ok()?, height.parse::<u32>().ok()?);
        let is_edge = |at: u32, of: u32| at < 2 || at + 2 >= of;
        let shade = |x, y| if is_edge(x, width) || is_edge(y, height) { FRAME } else { GREY };
        let pixels =
            (0..height).flat_map(|y| (0..width).flat_map(move |x| [shade(x, y), shade(x, y), shade(x, y), 255]));
        let pixels: Vec<u8> = pixels.collect();
        Some(cache.rgba(width, height, pixels))
    };
    let sources = document.sources().iter().enumerate();
    let found: HashMap<_, _> = sources.filter_map(|(n, source)| Some((SourceId(n as u32), grey(source)?))).collect();
    while found.values().any(|picture| !picture.is_ready()) {
        if woken.recv_timeout(Duration::from_secs(5)).is_err() {
            break;
        }
    }
    found
}

fn main() -> Result<(), Box<dyn error::Error>> {
    let mut args = env::args().skip(1).peekable();
    let is_dark = args.next_if_eq("--dark").is_some();
    let (Some(out), Some(widths)) = (args.next(), args.next()) else {
        return Err("page [--dark] <out> <widths> <page>…".into());
    };
    let widths = widths.split(',').map(str::parse).collect::<Result<Vec<u32>, _>>()?;
    for path in args {
        let name = Path::new(&path).file_stem().ok_or("a page has a name")?.to_string_lossy().into_owned();
        let html = fs::read_to_string(&path)?;
        for width in &widths {
            let (mut rt, first) = open(&html, is_dark, *width as f32, 600.0);
            let began = rune::time::now();
            rt.update(|_, _| ());
            rt.frame(0.016);
            let again = began.elapsed();
            let page = rt.elements().into_iter().find(|element| element.key.as_deref() == Some(PAGE));
            let [.., height] = page.ok_or("the page is drawn")?.rect;
            println!("{name}.{width}: {height} high, first frame {first:.1?}, next {again:.1?}");
            let (mut rt, _) = open(&html, is_dark, *width as f32, height.ceil().min(TALLEST));
            rt.frame(0.016);
            let pixels = rt.capture_subtree_pixels(WINDOW)?.to_rgba();
            let (across, down, bytes) = pixels.ok_or("the page has pixels")?;
            let mut picture = format!("P6\n{across} {down}\n255\n").into_bytes();
            picture.extend(bytes.as_chunks().0.iter().flat_map(|[red, green, blue, _]| [*red, *green, *blue]));
            fs::write(Path::new(&out).join(format!("{name}.{width}.ppm")), picture)?;
        }
    }
    Ok(())
}

/// The page `html` in a window so large, and how long its first frame took.
fn open(html: &str, is_dark: bool, width: f32, height: f32) -> (Runtime<Host>, Duration) {
    let document = ore_mime::document::from_html(html);
    let host = Host { pictures: pictures(&document), document, theme: Theme::ore(), is_dark };
    let mut rt = Runtime::new(host, view, (width, height.max(1.0)), Env { system_dark: is_dark, scale: 1.0 });
    let began = rune::time::now();
    rt.frame(0.0);
    (rt, began.elapsed())
}

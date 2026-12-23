//! A page laid out, painted: each of its fragments an element at its place, drawn in order.

use std::cell::{Cell, RefCell};

use ore_core::document::{self, Href, Overflow};
use ore_layout::{Boxed, Fragment, Marked, Shown};
use ore_ui::prose;
use rune::{Color, Cursor, El, Tx, el};

use crate::Source;
use crate::boxes::corners;
use crate::page::Page;

/// How much further than a box its content may reach before the box scrolls.
const NEAR: f32 = 0.5;

/// Paints `page`, `times` as large as it is laid out.
pub(crate) struct Painter<'p, 'a, H, S> {
    pub page: &'p Page<'a, H, S>,
    pub times: f32,
    /// How many pictures came before: a picture's place keys it, as one source can show more than
    /// once.
    pub pictures: Cell<usize>,
    /// What stands before the item whose words come next: they copy with it in front.
    pub marker: RefCell<Option<String>>,
}

impl<'p, 'a, H: 'static, S: Source<H>> Painter<'p, 'a, H, S> {
    pub fn new(page: &'p Page<'a, H, S>, times: f32) -> Self {
        Self { page, times, pictures: Cell::new(0), marker: RefCell::default() }
    }

    /// `fragments` of one box, each at its place in it. What the page gives no colour is in `ink`.
    pub fn fragments(&self, fragments: &[Fragment<'_>], ink: Color) -> Vec<El> {
        fragments.iter().filter_map(|fragment| self.fragment(fragment, ink)).collect()
    }

    /// `fragment` at its place, where any of it shows.
    fn fragment(&self, fragment: &Fragment<'_>, ink: Color) -> Option<El> {
        let (at, size, k) = (fragment.at, fragment.size, self.page.k);
        let element = match &fragment.shown {
            Shown::Box(boxed) => Some(self.boxed(boxed, size, ink)),
            Shown::Text(lines) => Some(self.lines(lines, size, ink)),
            Shown::Picture(picture) => self.picture(picture, size, ink),
            Shown::Rule => Some(self.rule(size)),
            Shown::QuoteLine => Some(el().radius(prose::QUOTE_LINE / 2.0).fill(k.c.border_base)),
            Shown::Marker(marked) => Some(self.marker(marked, ink)),
            Shown::Edge(edge) => Some(self.edge(edge.border, size, ink)),
        };
        let [left, top, width, height] = [at[0], at[1], size[0], size[1]].map(|length| length * self.times);
        element.map(|element| element.absolute(left, top).size(width, height))
    }

    /// A box the page drew round what is inside it; pressing it goes where its link does when the
    /// whole box is one.
    fn boxed(&self, boxed: &Boxed<'_>, size: [f32; 2], ink: Color) -> El {
        let look = boxed.look;
        // What someone else wrote is muted.
        let ink = if boxed.quoted { self.page.k.c.text_muted } else { ink };
        let element = self.dressed(look, boxed.border, boxed.ends, size, ink);
        let inside = self.fragments(&boxed.inside, ink);
        let element = match look.overflow {
            Overflow::Shows => element.children(inside),
            Overflow::Hidden => element.child(self.clipped(boxed, size).children(inside)),
            Overflow::Scrolls => element.child(self.scrolling(boxed, size, inside)),
        };
        let element = element.layer_opacity(look.opacity.get());
        match boxed.link {
            Some(href) => self.pressable(element, href.to_string(), href),
            None => element,
        }
    }

    /// The room of a box that shows nothing past its edges, over its whole.
    fn clipped(&self, boxed: &Boxed<'_>, size: [f32; 2]) -> El {
        let [width, height] = size.map(|length| length * self.times);
        el().absolute(0.0, 0.0).size(width, height).clip_corners(corners(
            boxed.look,
            boxed.ends,
            [width, height],
            self.times,
        ))
    }

    /// The room of a box that scrolls what reaches past its edges, `inside` it.
    fn scrolling(&self, boxed: &Boxed<'_>, size: [f32; 2], inside: Vec<El>) -> El {
        let reach = boxed.inside.iter().fold(size, |[width, height], fragment| {
            [width.max(fragment.at[0] + fragment.size[0]), height.max(fragment.at[1] + fragment.size[1])]
        });
        if reach[0] <= size[0] + NEAR && reach[1] <= size[1] + NEAR {
            return self.clipped(boxed, size).children(inside);
        }
        let [width, height] = reach.map(|length| length * self.times);
        let whole = el().size(width, height).children(inside);
        self.clipped(boxed, size).scroll_xy().child(whole)
    }

    /// What stands before a list's item, a number with the room of a space after it. It isn't part of
    /// the selection, but its item copies with it in front.
    fn marker(&self, marked: &Marked, ink: Color) -> El {
        *self.marker.borrow_mut() = Some(format!("{} ", marked.text));
        let ink = match marked.color {
            _ if !self.page.is_designed() => self.page.k.c.text_muted,
            Some(color) => paint(color),
            None => ink,
        };
        self.word(marked, ink)
    }

    /// `element`, named `name`, as a link: pressing it goes where `href` does, through
    /// [`Source::follow`], as a link in the text does. Where the page follows no links, as it is.
    pub fn pressable(&self, element: El, name: String, href: &Href) -> El {
        let source = self.page.source;
        if !source.follows_links() {
            return element;
        }
        let target = href.clone();
        element
            .role("link")
            .label(name)
            .help(href.to_string())
            .cursor(Cursor::Pointer)
            .on_press(move |host: &mut H, tx: &mut Tx| source.follow(host, &target, tx))
    }
}

/// A page's colour as Rune paints it.
pub(crate) fn paint(color: document::Color) -> Color {
    let channel = |value: u8| rune::color::srgb_decode(f32::from(value) / 255.0);
    Color { r: channel(color.r), g: channel(color.g), b: channel(color.b), a: f32::from(color.a) / 255.0 }
}

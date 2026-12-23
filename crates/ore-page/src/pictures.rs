//! Pictures: what stands for each as far as it has come, in the box its page gave it; those that are
//! links; and the menu of those the page's message carries.

use std::hash::{Hash, Hasher};
use std::mem;

use ore_core::document::{Href, Image, ImageSource, Sides, SourceId};
use ore_layout::{Own, Pictured};
use ore_ui::space;
use rune::{Align, Color, El, PointerPress, Tx, el, row, text};

use crate::boxes::corners;
use crate::fragments::Painter;
use crate::measuring::AROUND_WORDS;
use crate::page::Page;
use crate::{Picture, Source};

/// The largest a picture is as an icon, in points either way.
const ICON: f32 = 8.0 * space::GRID;

/// How far a picture has come.
#[derive(Clone, Copy)]
enum Stage<'a> {
    Ready(&'a rune::Image),
    /// On its way: its room is kept where its page says how large it is.
    Waiting,
    /// Not to be shown: withheld from the web, missing, or broken. Its words stand in.
    Absent,
}

impl Hash for Stage<'_> {
    fn hash<Into: Hasher>(&self, into: &mut Into) {
        mem::discriminant(self).hash(into);
        if let Self::Ready(picture) = self {
            picture.id().hash(into);
        }
    }
}

impl<'a, H: 'static, S: Source<H>> Page<'a, H, S> {
    /// How far each of the page's pictures has come, and which part of the message it is, where it
    /// is one.
    pub fn pictures(&self) -> Vec<impl Hash> {
        let part = |source: &'a ImageSource| match source {
            ImageSource::Attached(id) => Some(id),
            ImageSource::Embedded { .. } | ImageSource::Remote(_) => None,
        };
        self.document.sources_with_ids().map(|(id, source)| (self.stage(id), part(source))).collect()
    }

    /// How far the picture from `source` has come.
    fn stage(&self, source: SourceId) -> Stage<'a> {
        match self.document.source(source) {
            None => Stage::Absent,
            Some(ImageSource::Remote(_)) if !self.loads_remote_images => Stage::Absent,
            Some(_) => match self.source.picture(self.host, source) {
                Picture::Loaded(picture) if picture.error().is_some() => Stage::Absent,
                Picture::Loaded(picture) if picture.is_ready() => Stage::Ready(picture),
                Picture::Loaded(_) | Picture::Pending => Stage::Waiting,
                Picture::Unavailable => Stage::Absent,
            },
        }
    }

    /// The picture from `source`, once it is here.
    pub fn loaded(&self, source: SourceId) -> Option<&'a rune::Image> {
        match self.stage(source) {
            Stage::Ready(picture) => Some(picture),
            Stage::Waiting | Stage::Absent => None,
        }
    }

    /// What `image` is by itself, as far as it has come: the words standing in for it until it is
    /// here, and nothing where it has none.
    pub fn own(&self, image: &Image) -> Option<Own> {
        match self.loaded(image.source).and_then(rune::Image::intrinsic_size) {
            Some(size) => Some(Own::Picture(size)),
            None if image.alt.trim().is_empty() => None,
            None => Some(Own::Words(self.words_width(&image.alt))),
        }
    }
}

impl<H: 'static, S: Source<H>> Painter<'_, '_, H, S> {
    /// `pictured` in its box, `size` large, keyed by its place in reading order, doing what the person
    /// asks of it: it follows its link where it is one, and opens its menu where the page's message
    /// carries it, here or not to be shown. `None` where nothing of it shows.
    pub fn picture(&self, pictured: &Pictured<'_>, size: [f32; 2], ink: Color) -> Option<El> {
        let image = pictured.image;
        let look = &image.look;
        let [left, top, width, height] = pictured.content;
        let shows = width > 0.0 && height > 0.0;
        let stage = self.page.stage(image.source);
        let is_sized = look.width.is_some() && look.height.is_some();
        let own = self.page.own(image);
        let face = match (stage, own) {
            (Stage::Ready(picture), _) if shows => Some(el().pixels(picture.pixels())),
            (Stage::Waiting, _) if shows && is_sized => Some(el().fill(self.page.k.c.surface_weak)),
            (Stage::Waiting | Stage::Absent, Some(Own::Words(_))) if shows => Some(self.stand_in(image, height)),
            _ => None,
        };
        let boxed = look.paints();
        if face.is_none() && !boxed && image.link.is_none() {
            return None;
        }
        let drawn = size.map(|length| length * self.times);
        let round = corners(look, Sides::all(true), drawn, self.times);
        let face = face.map(|face| {
            let inset = [left.max(0.0), top.max(0.0)];
            let round = round.map(|corner| (corner - inset[0].max(inset[1]) * self.times).max(0.0));
            face.absolute(left * self.times, top * self.times)
                .size(width * self.times, height * self.times)
                .corners(round)
        });
        // One that runs past its box is cropped to it.
        let is_cropped = left < 0.0 || top < 0.0 || left + width > size[0] + 0.5 || top + height > size[1] + 0.5;
        let element = self.dressed(look, look.border, Sides::all(true), size, ink);
        let element = match face {
            Some(face) if is_cropped => {
                element.child(el().absolute(0.0, 0.0).size(drawn[0], drawn[1]).clip_corners(round).child(face))
            }
            face => element.children(face),
        };
        let place = self.pictures.replace(self.pictures.get() + 1);
        let element = element.key(format!("{}-{place}", self.page.source.key("picture")));
        // Words standing in for it are read out themselves.
        let element = match stage {
            Stage::Ready(_) if shows => element.role("img").label(image.alt.clone()),
            _ => element,
        };
        Some(self.answering(element.layer_opacity(look.opacity.get()), image, size))
    }

    /// `element`, standing for `image` `size` large, doing what the person asks of it.
    fn answering(&self, element: El, image: &Image, size: [f32; 2]) -> El {
        let element = self.linked(element, image);
        let page = self.page;
        let carried = page.document.source(image.source).filter(|source| matches!(source, ImageSource::Attached(_)));
        let Some(picture) = carried.filter(|_| page.source.has_picture_menu()).cloned() else { return element };
        let source = page.source;
        // The keys stop at a picture to look at, not at the icons and spacers a page is built of.
        let seen = size.iter().all(|length| *length > ICON);
        let element = if seen { element.focusable(true) } else { element };
        element.on_secondary_press(move |host: &mut H, at: PointerPress, _: &mut Tx| {
            source.open_picture_menu(host, &picture, at);
        })
    }

    /// `element`, standing for `image`, as a link where the picture is one.
    fn linked(&self, element: El, image: &Image) -> El {
        let named = |href: &Href| if image.alt.is_empty() { href.to_string() } else { image.alt.clone() };
        match &image.link {
            Some(href) => self.pressable(element, named(href), href),
            None => element,
        }
    }

    /// The words `image` stands in with, in the middle of a frame. They keep within it, as a browser
    /// keeps a picture's words to its box: a line past its `height` ends in "…", and the whole of
    /// them shows on hover then.
    fn stand_in(&self, image: &Image, height: f32) -> El {
        let k = self.page.k;
        let fit = (height * self.times - 2.0 * AROUND_WORDS) / k.ty.small.line_height;
        // A cast to `usize` saturates: no room is no lines, and the least is one.
        let lines = ((fit + 0.01).floor() as usize).max(1);
        let words = text(image.alt.clone())
            .font(k.ty.small)
            .color(k.c.text_muted)
            .align(Align::Center)
            .wrap()
            .max_lines(lines)
            .shrink()
            .help_when_truncated(image.alt.clone());
        let frame = row().px(AROUND_WORDS).center().radius(k.radius.sm).border(1.0, k.c.border_muted);
        frame.child(words)
    }
}

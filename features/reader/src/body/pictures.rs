//! Pictures: at the size their page gave them, or their own, never wider than their room, in the
//! box their page drew round them; and pictures that are links.

use ore_core::document::{Href, Image, ImageSource, Length, Look, SourceId};
use ore_ui::space;
use rune::{Cursor, El, Tx, col, el, row, text};

use super::{Page, Setting, corners};
use crate::{Picture, ReaderHost, links};

/// How far a picture has come, as drawn.
pub(super) enum Shown<'a> {
    Ready(&'a rune::Image),
    /// On its way: its room is kept when its size is known.
    Waiting,
    /// Not to be shown: withheld from the web, missing, or broken. Its words stand in.
    Absent,
}

impl<H: ReaderHost> Page<'_, H> {
    /// How far the picture from `source` has come.
    pub(super) fn shown(&self, source: SourceId) -> Shown<'_> {
        match self.document.source(source) {
            None => Shown::Absent,
            Some(ImageSource::Remote(_)) if !self.loads_remote_images => Shown::Absent,
            Some(_) => match self.host.picture(self.message, source) {
                Picture::Loaded(picture) if picture.error().is_some() => Shown::Absent,
                Picture::Loaded(picture) if picture.is_ready() => Shown::Ready(picture),
                Picture::Loaded(_) | Picture::Pending => Shown::Waiting,
                Picture::Unavailable => Shown::Absent,
            },
        }
    }

    /// `image` in the box its page drew round it, keyed by its place in reading order; `None`
    /// when there is nothing to show for it.
    pub(super) fn picture(&self, image: &Image, setting: Setting) -> Option<El> {
        let place = self.pictures.replace(self.pictures.get() + 1);
        let key = format!("reader-picture-{}-{place}", self.message.0);
        let shown = self.shown(image.source);
        let natural = match shown {
            Shown::Ready(picture) => picture.intrinsic_size(),
            Shown::Waiting | Shown::Absent => None,
        };
        let size = Size::of(image, natural);
        let look = &image.look;
        let boxed = look.paints() || look.padding.to_array().iter().any(|side| !side.is_zero());
        let [across, down] = inset(look);
        let outer = size.points.map(|[width, height]| (width + across).min(height + down));
        let rounded = corners(look, outer);
        // Inside a box, the picture rounds as the box's room inside does.
        let inner = if boxed { rounded.map(|corner| (corner - across.max(down) / 2.0).max(0.0)) } else { rounded };

        let element = match shown {
            Shown::Ready(picture) => {
                let element = el().pixels(picture.pixels()).corners(inner).role("img").label(image.alt.clone());
                Some(match size.ratio() {
                    Some(ratio) => element.aspect_ratio(ratio),
                    None => element,
                })
            }
            Shown::Waiting => {
                size.ratio().map(|ratio| el().aspect_ratio(ratio).corners(inner).fill(self.k.c.surface_weak))
            }
            // What the page drew round a picture still shows, the picture's room kept.
            Shown::Absent if boxed => size.ratio().map(|ratio| el().aspect_ratio(ratio)),
            Shown::Absent => None,
        };
        let element = match element {
            Some(element) => element.key(key),
            None if image.alt.is_empty() && !boxed => return None,
            None if image.alt.is_empty() => el().key(key),
            None => self.words(image).key(key),
        };
        let element = if boxed {
            let fitted = element.w_full();
            let boxed = self.dressed(col(), look, setting).corners(rounded).child(fitted);
            size.fit(boxed, across)
        } else {
            size.fit(element, 0.0)
        };
        Some(match &image.link {
            Some(href) => {
                let name = if image.alt.is_empty() { href.to_string() } else { image.alt.clone() };
                self.pressable(element, name, href)
            }
            None => element,
        })
    }

    /// The words a picture that can't be shown stands in with, in a frame.
    fn words(&self, image: &Image) -> El {
        let k = self.k;
        row()
            .px(space::SM)
            .py(space::XS)
            .radius(k.radius.sm)
            .border(1.0, k.c.border_muted)
            .child(text(image.alt.clone()).font(k.ty.small).color(k.c.text_muted).wrap().shrink())
    }

    /// `element`, named `name`, as a link: pressing it goes where `href` does, through
    /// [`links::press`], as a link in the text does.
    pub(super) fn pressable(&self, element: El, name: String, href: &Href) -> El {
        let (message, window) = (self.message, self.window);
        let target = href.clone();
        element
            .role("link")
            .label(name)
            .help(href.as_str())
            .cursor(Cursor::Pointer)
            .on_press_tx(move |host: &mut H, tx: &mut Tx| links::press(host, message, window, &target, tx))
    }
}

/// How large a picture is drawn.
struct Size {
    /// A share of its room, as its page set it.
    share: Option<f32>,
    /// Its width and height in points, as its page set them or its own, when known.
    points: Option<[f32; 2]>,
}

impl Size {
    /// `image`'s size: its page's, else the `natural` one of the picture once here, its height
    /// following its width as the picture's shape does.
    fn of(image: &Image, natural: Option<[f32; 2]>) -> Self {
        let height = image.height.map(|height| height.get());
        let natural = natural.filter(|[width, height]| *width > 0.0 && *height > 0.0);
        match image.width {
            Some(Length::Px(width)) => {
                let width = width.get();
                let height = height.or_else(|| natural.map(|[w, h]| width * h / w));
                Self { share: None, points: height.map(|height| [width, height]) }
            }
            Some(share) => Self { share: share.fraction(), points: None },
            None => {
                let points = match (natural, height) {
                    (Some([w, h]), Some(height)) => Some([w * height / h, height]),
                    (natural, _) => natural,
                };
                Self { share: None, points }
            }
        }
    }

    /// Its width over its height, when both are known.
    fn ratio(&self) -> Option<f32> {
        self.points.filter(|[width, height]| *width > 0.0 && *height > 0.0).map(|[width, height]| width / height)
    }

    /// `element`, the picture `across` points wider for the box round it, at this size and never
    /// wider than its room.
    fn fit(&self, element: El, across: f32) -> El {
        match (self.share, self.points) {
            (Some(share), _) => element.w_frac(share),
            (None, Some([width, _])) => element.w_full().max_w(width + across),
            (None, None) => element,
        }
    }
}

/// How much wider and taller a box is than its content, for its room inside and frame lines.
fn inset(look: &Look) -> [f32; 2] {
    let [top, right, bottom, left] = look.padding.to_array().map(|side| side.get());
    let [line_top, line_right, line_bottom, line_left] =
        look.border.to_array().map(|side| if side.shows() { side.width.get() } else { 0.0 });
    [left + right + line_left + line_right, top + bottom + line_top + line_bottom]
}

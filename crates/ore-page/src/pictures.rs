//! Pictures: at the size their page gave them, or their own, never wider than their room, in the
//! box their page drew round them; pictures standing among the words of a line; pictures that are
//! links; and the menu of those the page's message carries.

use ore_core::document::{Href, Image, ImageSource, Length, Look, Margin, SourceId, VerticalAlign};
use ore_ui::space;
use rune::{Align, Cursor, El, InlineAlign, InlineBox, PointerPress, Tx, col, el, row, text};

use super::{Page, Setting, corners};
use crate::{Picture, Source};

/// The narrowest line a body's words are set in, in points, where the page says nothing of how
/// wide it is: a chat bubble's, beside its gutter in the reader at its narrowest. A picture no
/// wider stands among words in any line; a wider one has a line of its own, never wider than its
/// room, as a browser keeps a picture to its column.
pub(super) const NARROWEST_LINE: f32 = 25.0 * space::GRID;

/// The largest a picture is as an icon, in points either way: it keeps its size however narrow
/// its column is.
const ICON: f32 = 8.0 * space::GRID;

/// The room inside the frame of the words standing in for a picture, either side and above and
/// below: the half step, so the words have what they can of a slot the size of an icon.
const WORDS_ACROSS: f32 = space::XS;
const WORDS_DOWN: f32 = space::XS;

/// How far a picture has come, as drawn.
pub(super) enum Shown<'a> {
    Ready(&'a rune::Image),
    /// On its way: its room is kept when its size is known.
    Waiting,
    /// Not to be shown: withheld from the web, missing, or broken. Its words stand in.
    Absent,
}

/// What stands for a picture, as far as it has come.
enum Face<'a> {
    /// The picture itself.
    Picture(&'a rune::Image),
    /// Its room, kept while it is on its way.
    Coming,
    /// Its room inside the box its page drew round it, where it can't be shown.
    Room,
    /// Its words, where it can't be shown.
    Words,
    /// The box its page drew round it, with nothing to show inside.
    Empty,
}

/// A picture as drawn: what stands for it, how large, and whether in a box its page drew.
struct Drawn<'a> {
    face: Face<'a>,
    size: Size,
    boxed: bool,
}

/// How a picture among the words of a line stands there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Standing {
    /// In the line, taking this width and height of it: the room beside it and the box round it
    /// included.
    In([f32; 2]),
    /// On a line of its own: wider than the line may be, or a share of a line whose width isn't
    /// known.
    Apart,
    /// Nothing of it shows, and its page set no room across it: none is kept.
    Nothing,
}

impl<H: 'static, S: Source<H>> Page<'_, H, S> {
    /// How far the picture from `source` has come.
    pub(super) fn shown(&self, source: SourceId) -> Shown<'_> {
        match self.document.source(source) {
            None => Shown::Absent,
            Some(ImageSource::Remote(_)) if !self.loads_remote_images => Shown::Absent,
            Some(_) => match self.source.picture(self.host, source) {
                Picture::Loaded(picture) if picture.error().is_some() => Shown::Absent,
                Picture::Loaded(picture) if picture.is_ready() => Shown::Ready(picture),
                Picture::Loaded(_) | Picture::Pending => Shown::Waiting,
                Picture::Unavailable => Shown::Absent,
            },
        }
    }

    /// `image` in the box its page drew round it, as wide as its page set it or its own, never
    /// wider than its room; `None` when there is nothing to show for it.
    pub(super) fn picture(&self, image: &Image, setting: Setting) -> Option<El> {
        let drawn = self.drawn(image)?;
        let across = if drawn.boxed { inset(&image.look)[0] } else { 0.0 };
        let element = drawn.size.fit(self.face(image, &drawn, setting, Lines::Wrapped), across);
        Some(self.answering(element, image, &drawn))
    }

    /// `[min_content, max_content]` width in points of `image` when drawn as a block or atom.
    /// Icons (up to [`ICON`]) keep their full size as their floor; wider banners may scale down to
    /// fit narrow columns while still asking for their full width as `max_content`.
    pub(super) fn picture_widths(&self, image: &Image) -> [f32; 2] {
        let Some(drawn) = self.drawn(image) else { return [0.0, 0.0] };
        let [across, _] = if drawn.boxed { inset(&image.look) } else { [0.0; 2] };
        let [left, right] = beside(&image.look);
        let margins = left + right;
        match drawn.face {
            Face::Words => {
                let full = self.words_size(&image.alt)[0] + across;
                let (min_word, _) = rune::text::measure(&image.alt, &[], self.k.ty.small, Some(0.0));
                let min = (min_word + 2.0 * WORDS_ACROSS + across).min(full);
                [min + margins, full + margins]
            }
            Face::Picture(_) | Face::Coming | Face::Room => match drawn.size {
                Size { points: Some([w, _]), .. } => {
                    let full = w + across;
                    [full.min(ICON) + margins, full + margins]
                }
                Size { share: Some(_), .. } | Size { points: None, .. } => {
                    let w = set_width(image);
                    if w > 0.0 {
                        let full = w + across;
                        [full.min(ICON) + margins, full + margins]
                    } else {
                        [across + margins, across + margins]
                    }
                }
            },
            Face::Empty => [across + margins, across + margins],
        }
    }

    /// How `image` stands among the words of a line in `setting`.
    pub(super) fn standing(&self, image: &Image, setting: Setting) -> Standing {
        let drawn = self.drawn(image);
        let [width, height] = match &drawn {
            Some(Drawn { face: Face::Words, .. }) => self.words_size(&image.alt),
            Some(Drawn { face: Face::Picture(_) | Face::Coming | Face::Room, size, .. }) => match size {
                Size { share: Some(_), .. } => return Standing::Apart,
                Size { points: Some(points), .. } => *points,
                Size { points: None, .. } => [set_width(image), 0.0],
            },
            // Where nothing shows, the room its page set across it still keeps the words either
            // side apart, as a browser keeps the room of a picture it can't show.
            Some(Drawn { face: Face::Empty, .. }) | None => [set_width(image), 0.0],
        };
        let boxed = drawn.is_some_and(|drawn| drawn.boxed);
        let [across, down] = if boxed { inset(&image.look) } else { [0.0; 2] };
        let [left, right] = beside(&image.look);
        let width = left + width + across + right;
        if width <= 0.0 {
            return Standing::Nothing;
        }
        if width > setting.room.unwrap_or(NARROWEST_LINE) {
            return Standing::Apart;
        }
        Standing::In([width, height + down])
    }

    /// `image` standing among the words of a line: the room it takes there and what fills it,
    /// set where the page says in the line; `None` unless it stands in the line.
    pub(super) fn in_line(&self, image: &Image, setting: Setting) -> Option<(InlineBox, El)> {
        let Standing::In([width, height]) = self.standing(image, setting) else { return None };
        let [left, right] = beside(&image.look);
        let room = el().pl(left).pr(right);
        let element = match self.drawn(image) {
            Some(drawn) => {
                let face = self.face(image, &drawn, setting, Lines::One).w_full().h_full();
                room.child(self.answering(face, image, &drawn))
            }
            // Only its room shows.
            None => room,
        };
        let align = match image.vertical {
            None => InlineAlign::Baseline,
            Some(VerticalAlign::Top) => InlineAlign::TextTop,
            Some(VerticalAlign::Middle) => InlineAlign::Middle,
            Some(VerticalAlign::Bottom) => InlineAlign::TextBottom,
        };
        Some((InlineBox::new(width, height).align(align), element))
    }

    /// How `image` is drawn, as far as it has come; `None` when nothing shows for it.
    fn drawn(&self, image: &Image) -> Option<Drawn<'_>> {
        let shown = self.shown(image.source);
        let natural = match shown {
            Shown::Ready(picture) => picture.intrinsic_size(),
            Shown::Waiting | Shown::Absent => None,
        };
        let size = Size::of(image, natural);
        let look = &image.look;
        let boxed = look.paints() || look.padding.to_array().iter().any(|side| !side.is_zero());
        let known = size.ratio().is_some();
        let face = match shown {
            Shown::Ready(picture) => Face::Picture(picture),
            Shown::Waiting if known => Face::Coming,
            // What the page drew round a picture still shows, the picture's room kept.
            Shown::Absent if known && boxed => Face::Room,
            Shown::Waiting | Shown::Absent if !image.alt.is_empty() => Face::Words,
            Shown::Waiting | Shown::Absent if boxed => Face::Empty,
            Shown::Waiting | Shown::Absent => return None,
        };
        Some(Drawn { face, size, boxed })
    }

    /// What stands for `image`, in the box its page drew round it, keyed by its place in reading
    /// order; its words on `lines`.
    fn face(&self, image: &Image, drawn: &Drawn<'_>, setting: Setting, lines: Lines) -> El {
        let place = self.pictures.replace(self.pictures.get() + 1);
        let key = format!("{}-{place}", self.source.key("picture"));
        let look = &image.look;
        let [across, down] = inset(look);
        let outer = drawn.size.points.map(|[width, height]| (width + across).min(height + down));
        let rounded = corners(look, outer);
        // Inside a box, the picture rounds as the box's room inside does.
        let inner =
            if drawn.boxed { rounded.map(|corner| (corner - across.max(down) / 2.0).max(0.0)) } else { rounded };
        let shaped = |element: El| match drawn.size.ratio() {
            Some(ratio) => element.aspect_ratio(ratio),
            None => element,
        };
        let element = match drawn.face {
            Face::Picture(picture) => {
                shaped(el().pixels(picture.pixels()).corners(inner).role("img").label(image.alt.clone()))
            }
            Face::Coming => shaped(el().corners(inner).fill(self.k.c.surface_weak)),
            Face::Room => shaped(el()),
            Face::Words => self.words(image, lines),
            Face::Empty => el(),
        }
        .key(key);
        if drawn.boxed { self.dressed(col(), look, setting).corners(rounded).child(element.w_full()) } else { element }
    }

    /// `element`, standing for `image` as it is `drawn`, doing what the person asks of it: it
    /// follows its link where the picture is one, and opens its menu where the page's message
    /// carries it, here or not to be shown.
    fn answering(&self, element: El, image: &Image, drawn: &Drawn<'_>) -> El {
        let element = self.linked(element, image);
        let carried = self.document.source(image.source).filter(|source| matches!(source, ImageSource::Attached(_)));
        let Some(picture) = carried.filter(|_| self.source.has_picture_menu()).cloned() else { return element };
        let source = self.source;
        // The keys stop at a picture to look at, not at the icons and spacers a page is built of.
        let seen = drawn.size.points.is_none_or(|points| points.iter().all(|length| *length > ICON));
        let element = if seen { element.focusable(true) } else { element };
        element.on_secondary_press(move |host: &mut H, at: PointerPress, _: &mut Tx| {
            source.open_picture_menu(host, &picture, at);
        })
    }

    /// `element`, standing for `image`, as a link where the picture is one.
    fn linked(&self, element: El, image: &Image) -> El {
        match &image.link {
            Some(href) => {
                let name = if image.alt.is_empty() { href.to_string() } else { image.alt.clone() };
                self.pressable(element, name, href)
            }
            None => element,
        }
    }

    /// The words a picture that can't be shown stands in with, in the middle of a frame, on
    /// `lines`. Wrapped, they keep within the frame as a browser keeps a picture's words to its
    /// box: a word wider than its line, or a line past the height the page gave the picture, ends
    /// in "…", and the whole of them shows on hover then.
    fn words(&self, image: &Image, lines: Lines) -> El {
        let k = self.k;
        let words = text(image.alt.clone()).font(k.ty.small).color(k.c.text_muted).align(Align::Center);
        let words = match lines {
            Lines::Wrapped => {
                words.wrap().max_lines(self.words_lines(image)).shrink().help_when_truncated(image.alt.clone())
            }
            Lines::One => words.nowrap(),
        };
        let frame = row().px(WORDS_ACROSS).py(WORDS_DOWN).justify_center();
        frame.radius(k.radius.sm).border(1.0, k.c.border_muted).child(words)
    }

    /// How many lines [`Self::words`] may take: as many as fit in the height the page gave the
    /// picture, at least one; else no more than its characters, so none is lost for want of a
    /// line while a word wider than its line is still cut short.
    fn words_lines(&self, image: &Image) -> usize {
        let most = image.alt.chars().count().max(1);
        let Some(height) = image.height else { return most };
        let fit = (height.get() - 2.0 * WORDS_DOWN) / self.k.ty.small.line_height;
        // A cast to `usize` saturates: no room is no lines, and the least is one.
        (fit.floor() as usize).clamp(1, most)
    }

    /// How wide and tall [`Self::words`] are, on one line.
    fn words_size(&self, alt: &str) -> [f32; 2] {
        let small = self.k.ty.small;
        let (width, _) = rune::text::measure(alt, &[], small, None);
        [width + 2.0 * WORDS_ACROSS, small.line_height + 2.0 * WORDS_DOWN]
    }

    /// `element`, named `name`, as a link: pressing it goes where `href` does, through
    /// [`Source::follow`], as a link in the text does. Where the page follows no links, as it is.
    pub(super) fn pressable(&self, element: El, name: String, href: &Href) -> El {
        if !self.source.follows_links() {
            return element;
        }
        let (source, window) = (self.source, self.window);
        let target = href.clone();
        element
            .role("link")
            .label(name)
            .help(href.as_str())
            .cursor(Cursor::Pointer)
            .on_press(move |host: &mut H, tx: &mut Tx| source.follow(host, window, &target, tx))
    }
}

/// How the words standing in for a picture take their room: wrapped to its width on a line of
/// their own, or on one line among other words.
#[derive(Clone, Copy)]
enum Lines {
    Wrapped,
    One,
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

/// How wide the page set a picture, in points; nothing where it set none, or a share of a width
/// not known.
fn set_width(image: &Image) -> f32 {
    match image.width {
        Some(Length::Px(width)) => width.get(),
        _ => 0.0,
    }
}

/// The room the page set beside a picture in a line, left and right.
fn beside(look: &Look) -> [f32; 2] {
    [look.margin_left, look.margin_right].map(|margin| match margin {
        Margin::Px(px) => px.get(),
        Margin::None | Margin::Auto => 0.0,
    })
}

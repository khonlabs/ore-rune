use std::sync::Arc;

use rune::{Color, Cx, SystemAccent};
use rune_kit::{
    ButtonMetrics, BySize, FieldMetrics, IconButtonMetrics, Kit, PaletteSeed, PopupBackdrop, Radius, SegmentedMetrics,
};

/// Ore's look: a window of near-black (or pale grey) with its panes lifted off it in steps of
/// lightness, *ink* for the one primary action in a context, and one *signal* colour used
/// sparingly, for state worth noticing (the unread ring, a flag): ember, unless the person chose
/// an accent for their computer. Colour otherwise comes from the mail itself: the faces of
/// the people who wrote ([`Scheme::tints`]) and what their messages show.
///
/// Its shapes are three: a capsule for every control (a button, a field, a switch between views),
/// a circle for one that is only a glyph, and a continuous corner for every surface, each a step
/// smaller than the surface it lies in ([`Radius`]).
///
/// Every scheme is derived once, when the theme is made; views borrow the one matching the
/// appearance and the contrast the system asks for.
#[derive(Clone)]
pub struct Theme {
    accent: Accent,
    light: Contrasts,
    dark: Contrasts,
}

/// The colour of the signal, and of rune-kit's accent with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Accent {
    /// Ember, Ore's own.
    Ore,
    /// The accent the person chose for their computer, which an app's own gives way to: on a Mac,
    /// one picked in System Settings › Appearance rather than Multicolor.
    Chosen(SystemAccent),
}

impl Accent {
    /// Ember on a light page, then on a dark one: a coal's orange, hot enough to find at once on
    /// near-black and deep enough to read on white.
    const EMBER: [u32; 2] = [0xE8501C, 0xFF6B3D];

    /// Its colour on a light page, then on a dark one.
    fn colors(self) -> [Color; 2] {
        match self {
            Self::Ore => Self::EMBER.map(srgb),
            Self::Chosen(chosen) => [chosen.accent(false), chosen.accent(true)],
        }
    }
}

/// How strongly the window sets things apart: as Ore is designed, or more, where the system asks
/// for it (Increase Contrast on a Mac, a contrast theme on Windows, `prefers-contrast: more` on the
/// web).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contrast {
    Standard,
    Increased,
}

impl Contrast {
    /// The contrast the system asks of the window `cx` draws.
    pub fn of<S>(cx: &Cx<S>) -> Self {
        if cx.system_increased_contrast() { Self::Increased } else { Self::Standard }
    }
}

/// One appearance's tokens: rune-kit's semantic [`Kit`] plus Ore's own signal colour, and what a
/// logo stands on.
#[derive(Clone)]
pub struct Scheme {
    pub kit: Kit,
    /// What a message with a colour scheme of its own is drawn on, in either appearance.
    pub pages: Pages,
    /// Unread marks and flags, nothing else.
    pub signal: Color,
    /// The ring round the face of someone whose mail waits, from its top to its foot: the signal,
    /// turning toward rose.
    pub ring: [Color; 2],
    /// What the faces of people without a logo are drawn in, one each for as many people as it
    /// has before two share one: the one place the window takes colour from who wrote rather
    /// than from its own tokens.
    pub tints: [Tint; TINTS],
    /// What a logo stands on: white in either appearance, as logos are made for. Many are dark on
    /// nothing, and would vanish on a dark page.
    pub logo_ground: Color,
    /// The wash along the top of the window's surface ([`crate::wash`]), its left end then its
    /// right: peach to lavender, or ember to plum on a dark page, translucent over it.
    pub wash: [Color; 2],
    /// The contrast it is made for. With [`Contrast::Increased`] muted words and icons come closer
    /// to the page's ink and edges are stronger ([`Kit::increased_contrast`]); a view that fades
    /// or outlines things by its own rules keeps them at full strength and outlined.
    pub contrast: Contrast,
}

impl Scheme {
    /// The scheme drawn with `kit`, its signal in `signal`, its messages on `pages`.
    fn new(kit: Kit, signal: Color, wash: [Color; 2], pages: Pages) -> Self {
        Self {
            kit,
            pages,
            signal,
            ring: [signal, turned(signal, RING_TURN)],
            tints: Tint::all(),
            logo_ground: srgb(0xFFFFFF),
            wash,
            contrast: Contrast::Standard,
        }
    }

    /// The tint that stands for `name`, a sender's address or a kind of file: the same one however
    /// the name is cased, on every launch and every computer, so that what it stands for is known
    /// by its colour wherever it shows.
    pub fn tint_of(&self, name: &str) -> Tint {
        // FNV-1a over the name's bytes, folded to ASCII lower case.
        const OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const PRIME: u64 = 0x0000_0100_0000_01b3;
        let fold = |hash: u64, byte: u8| (hash ^ u64::from(byte.to_ascii_lowercase())).wrapping_mul(PRIME);
        let hash = name.trim().bytes().fold(OFFSET, fold);
        let which = usize::try_from(hash % TINTS as u64).unwrap_or(0);
        self.tints[which]
    }

    /// The scheme with more contrast, for a system that asks for it.
    fn increased(&self) -> Self {
        Self {
            kit: self.kit.increased_contrast(),
            pages: self.pages.increased(),
            contrast: Contrast::Increased,
            ..self.clone()
        }
    }
}

/// The pages a message is drawn on, whichever the window's appearance: the light appearance's
/// tokens for one whose colours were chosen for a light page, as most mail's are, and the dark
/// appearance's for one whose colours were chosen for a dark page. A message's colours read as its
/// sender meant only on the page they were chosen for.
#[derive(Clone)]
pub struct Pages {
    pub light: Arc<Kit>,
    pub dark: Arc<Kit>,
}

impl Pages {
    /// The pages with more contrast, at the contrast of the scheme they belong to.
    fn increased(&self) -> Self {
        Self { light: Arc::new(self.light.increased_contrast()), dark: Arc::new(self.dark.increased_contrast()) }
    }
}

/// How many colours faces take between them.
const TINTS: usize = 8;

/// The colours of one person's face: a disc shaded from `from` at its top to `to`, their initials
/// on it in `ink`. Vivid enough to tell one sender from the next at a glance down the list, in
/// either appearance.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    pub from: Color,
    pub to: Color,
    pub ink: Color,
}

impl Tint {
    /// The hues the faces take, in degrees round OKLCH's wheel: coral, amber, green, teal, sky,
    /// indigo, violet, rose.
    const HUES: [f32; TINTS] = [30.0, 70.0, 150.0, 190.0, 235.0, 275.0, 310.0, 355.0];
    /// How far round the wheel a disc's shade turns from its top to its foot.
    const TURN: f32 = 24.0;

    fn all() -> [Tint; TINTS] {
        Self::HUES.map(|hue| Tint {
            from: oklch(0.76, 0.13, hue),
            to: oklch(0.58, 0.16, hue + Self::TURN),
            ink: srgb(0xFFFFFF),
        })
    }
}

/// How far round OKLCH's wheel the ring's foot is turned from the signal, in degrees: from ember
/// to rose.
const RING_TURN: f32 = -40.0;

/// `color` turned `degrees` round OKLCH's wheel, as light and as vivid as it was.
fn turned(color: Color, degrees: f32) -> Color {
    let [l, a, b, alpha] = color.to_oklab();
    let (sin, cos) = degrees.to_radians().sin_cos();
    Color::from_oklab([l, a * cos - b * sin, a * sin + b * cos, alpha])
}

/// An opaque colour from OKLCH: lightness, chroma, and hue in degrees.
fn oklch(lightness: f32, chroma: f32, hue: f32) -> Color {
    let (sin, cos) = hue.to_radians().sin_cos();
    Color::from_oklab([lightness, chroma * cos, chroma * sin, 1.0])
}

/// The window around its panes, the page the panes are made of, and the ink on it: in the light
/// appearance, then the dark. Near-black with a breath of blue rather than grey, so the faces and
/// the signal are the only warmth in the window.
const WINDOW: [u32; 2] = [0xEEEEF1, 0x050506];
pub(crate) const PAGE: [u32; 2] = [0xFFFFFF, 0x0E0E11];
const INK: [u32; 2] = [0x0E0E11, 0xF5F5F7];

/// How round surfaces are, each step for what lies inside the one above it: a mark, a chip, a
/// row or a card inside a pane, a pane or a dialog, a sheet.
const RADIUS: Radius = Radius { xs: 6.0, sm: 10.0, md: 14.0, lg: 22.0, xl: 30.0 };

/// How much of what lies behind a menu or a popover shows through it, blurred: glass is for what
/// floats over the mail, never for the mail.
const POPUP_BLUR: f32 = 24.0;
const POPUP_FILL: f32 = 0.82;

/// The tokens of a `page` with `ink` on it in a window of `window`'s colour, and rune-kit's accent
/// in `signal`.
fn kit(window: u32, page: u32, ink: u32, signal: Color) -> Kit {
    let mut kit = Kit::from_palette(PaletteSeed { bg: srgb(page), fg: srgb(ink), accent: signal });
    // The window shows around its panes, a step under the page they are made of.
    kit.c.bg_deep = srgb(window);
    kit.radius = RADIUS;
    capsules(&mut kit);
    kit.metrics.popup_backdrop = Some(PopupBackdrop::frosted(POPUP_BLUR, POPUP_FILL));
    // A popover closes on Escape wherever focus is, as a Mac's does.
    kit.popover_escape = true;
    // A segmented control with room for all its labels shows them whole, giving a long one
    // more of the width than its neighbours, rather than cutting it to an equal share.
    kit.segments_fit_labels = true;
    kit
}

/// Gives every control of `kit` the one shape Ore's have: a capsule, its ends half as round as
/// it is tall, which makes a circle of a button that is only a glyph.
fn capsules(kit: &mut Kit) {
    let capsule = |m: ButtonMetrics| ButtonMetrics { radius: m.height / 2.0, ..m };
    let circle = |m: IconButtonMetrics| IconButtonMetrics { radius: m.size / 2.0, ..m };
    kit.metrics.button = Some(by_size(ButtonMetrics::kit(kit), capsule));
    kit.metrics.icon_button = Some(by_size(IconButtonMetrics::kit(kit), circle));
    let field = FieldMetrics::kit(kit);
    kit.metrics.field =
        Some(FieldMetrics { radius: field.large_height / 2.0, padding_x: SEGMENT_INSET * 6.0, ..field });
    let segmented = SegmentedMetrics::kit(kit);
    kit.metrics.segmented = Some(SegmentedMetrics {
        height: segmented.height + 2.0 * SEGMENT_INSET,
        radius: segmented.height / 2.0 + SEGMENT_INSET,
        inset: SEGMENT_INSET,
        ..segmented
    });
}

/// How far a segmented control's chosen segment stands in from the track it slides along.
const SEGMENT_INSET: f32 = 2.0;

/// Each size's metrics, changed by `change`.
fn by_size<T: Copy>(sizes: BySize<T>, change: impl Fn(T) -> T) -> BySize<T> {
    BySize {
        mini: change(sizes.mini),
        small: change(sizes.small),
        regular: change(sizes.regular),
        large: change(sizes.large),
        extra_large: change(sizes.extra_large),
    }
}

/// One appearance's scheme at each contrast.
#[derive(Clone)]
struct Contrasts {
    standard: Scheme,
    increased: Scheme,
}

impl Contrasts {
    fn new(standard: Scheme) -> Self {
        Self { increased: standard.increased(), standard }
    }
}

impl Theme {
    /// Ore's look with its own ember.
    pub fn ore() -> Self {
        Self::new(Accent::Ore)
    }

    /// Ore's look with its signal in `accent`.
    pub fn new(accent: Accent) -> Self {
        let [light, dark] = accent.colors();
        let light_kit = kit(WINDOW[0], PAGE[0], INK[0], light);
        let dark_kit = kit(WINDOW[1], PAGE[1], INK[1], dark);
        let pages = Pages { light: Arc::new(light_kit.clone()), dark: Arc::new(dark_kit.clone()) };
        let light = Scheme::new(light_kit, light, [tint(0xFFB38A, 0.55), tint(0xCDBBFF, 0.55)], pages.clone());
        let dark = Scheme::new(dark_kit, dark, [tint(0x7A3A22, 0.55), tint(0x41357A, 0.55)], pages);
        Self { accent, light: Contrasts::new(light), dark: Contrasts::new(dark) }
    }

    /// The accent its signal is in.
    pub fn accent(&self) -> Accent {
        self.accent
    }

    /// The scheme of a dark window or a light one, at `contrast`.
    pub fn scheme(&self, dark: bool, contrast: Contrast) -> &Scheme {
        let appearance = if dark { &self.dark } else { &self.light };
        match contrast {
            Contrast::Standard => &appearance.standard,
            Contrast::Increased => &appearance.increased,
        }
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::ore()
    }
}

/// An opaque colour from its `0xRRGGBB` sRGB value, decoded to the linear light [`Color`] holds.
pub fn srgb(rgb: u32) -> Color {
    let channel = |shift: u32| rune::color::srgb_decode(((rgb >> shift) & 0xFF) as f32 / 255.0);
    Color { r: channel(16), g: channel(8), b: channel(0), a: 1.0 }
}

/// A see-through colour: its `0xRRGGBB` sRGB value at `alpha`.
fn tint(rgb: u32, alpha: f32) -> Color {
    Color { a: alpha, ..srgb(rgb) }
}

#[cfg(test)]
mod tests;

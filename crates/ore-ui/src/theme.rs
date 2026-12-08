use std::sync::Arc;

use rune::{Color, Cx, SystemAccent};
use rune_kit::{Kit, PaletteSeed};

/// Ore's look: a white or black page, *ink* for the one primary action in a context, and one
/// *signal* colour used sparingly, for state worth noticing (the unread dot, a flag): vermilion,
/// unless the person chose an accent for their computer.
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
    /// Vermilion, Ore's own.
    Ore,
    /// The accent the person chose for their computer, which an app's own gives way to: on a Mac,
    /// one picked in System Settings › Appearance rather than Multicolor.
    Chosen(SystemAccent),
}

impl Accent {
    /// Vermilion on a light page, then on a dark one.
    const VERMILION: [u32; 2] = [0xD2460F, 0xE85A28];

    /// Its colour on a light page, then on a dark one.
    fn colors(self) -> [Color; 2] {
        match self {
            Self::Ore => Self::VERMILION.map(srgb),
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
    /// What a message with a design of its own is drawn with: the light appearance's tokens at
    /// the same contrast, in either appearance. Its sender made it for a white page, and its
    /// colours read only on one.
    pub paper: Arc<Kit>,
    /// Unread dots and flags, nothing else.
    pub signal: Color,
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
    /// The scheme of a `page` with `ink` on it, its designed messages on `paper`'s page, or on its
    /// own without one.
    fn new(page: u32, ink: u32, signal: Color, wash: [Color; 2], paper: Option<&Scheme>) -> Self {
        let mut kit = Kit::from_palette(PaletteSeed { bg: srgb(page), fg: srgb(ink), accent: signal });
        // A popover closes on Escape wherever focus is, as a Mac's does.
        kit.popover_escape = true;
        // A segmented control with room for all its labels shows them whole, giving a long one
        // more of the width than its neighbours, rather than cutting it to an equal share.
        kit.segments_fit_labels = true;
        let paper = paper.map_or_else(|| Arc::new(kit.clone()), |paper| Arc::clone(&paper.paper));
        Self { kit, paper, signal, logo_ground: srgb(0xFFFFFF), wash, contrast: Contrast::Standard }
    }

    /// The scheme with more contrast, for a system that asks for it.
    fn increased(&self) -> Self {
        Self {
            kit: self.kit.increased_contrast(),
            paper: Arc::new(self.paper.increased_contrast()),
            contrast: Contrast::Increased,
            ..self.clone()
        }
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
    /// Ore's look with its own vermilion.
    pub fn ore() -> Self {
        Self::new(Accent::Ore)
    }

    /// Ore's look with its signal in `accent`.
    pub fn new(accent: Accent) -> Self {
        let [light, dark] = accent.colors();
        let light = Scheme::new(0xFFFFFF, 0x161616, light, [tint(0xFFB38A, 0.55), tint(0xCDBBFF, 0.55)], None);
        let dark = Scheme::new(0x161616, 0xF2F2F2, dark, [tint(0x6B3420, 0.45), tint(0x3E3466, 0.45)], Some(&light));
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

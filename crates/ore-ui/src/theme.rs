use rune::{Color, Cx};
use rune_kit::{Kit, PaletteSeed};

/// Ore's look: a white or black page, *ink* for the one primary action in a context, and one warm
/// *signal* colour used sparingly, for state worth noticing (the unread dot, a flag).
///
/// Every scheme is derived once, at launch; views borrow the one matching the appearance and the
/// contrast the system asks for.
#[derive(Clone)]
pub struct Theme {
    light: Contrasts,
    dark: Contrasts,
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
    fn new(page: u32, ink: u32, signal: u32, wash: [Color; 2]) -> Self {
        let signal = srgb(signal);
        let mut kit = Kit::from_palette(PaletteSeed { bg: srgb(page), fg: srgb(ink), accent: signal });
        // A popover closes on Escape wherever focus is, as a Mac's does.
        kit.popover_escape = true;
        // A segmented control with room for all its labels shows them whole, giving a long one
        // more of the width than its neighbours, rather than cutting it to an equal share.
        kit.segments_fit_labels = true;
        Self { kit, signal, logo_ground: srgb(0xFFFFFF), wash, contrast: Contrast::Standard }
    }

    /// The scheme with more contrast, for a system that asks for it.
    fn increased(&self) -> Self {
        Self { kit: self.kit.increased_contrast(), contrast: Contrast::Increased, ..self.clone() }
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
    pub fn ore() -> Self {
        Self {
            light: Contrasts::new(Scheme::new(
                0xFFFFFF,
                0x161616,
                0xD2460F,
                [tint(0xFFB38A, 0.55), tint(0xCDBBFF, 0.55)],
            )),
            dark: Contrasts::new(Scheme::new(
                0x161616,
                0xF2F2F2,
                0xE85A28,
                [tint(0x6B3420, 0.45), tint(0x3E3466, 0.45)],
            )),
        }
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

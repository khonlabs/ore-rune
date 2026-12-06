use rune::Color;
use rune_kit::{Kit, PaletteSeed};

/// Ore's look: a white or black page, *ink* for the one primary action in a context, and one warm
/// *signal* colour used sparingly, for state worth noticing (the unread dot, a flag).
///
/// Both schemes are derived once, at launch; views borrow the one matching the appearance.
#[derive(Clone)]
pub struct Theme {
    light: Scheme,
    dark: Scheme,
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
}

impl Scheme {
    fn new(page: u32, ink: u32, signal: u32) -> Self {
        let signal = srgb(signal);
        let mut kit = Kit::from_palette(PaletteSeed { bg: srgb(page), fg: srgb(ink), accent: signal });
        // A popover closes on Escape wherever focus is, as a Mac's does.
        kit.popover_escape = true;
        // A segmented control with room for all its labels shows them whole, giving a long one
        // more of the width than its neighbours, rather than cutting it to an equal share.
        kit.segments_fit_labels = true;
        Self { kit, signal, logo_ground: srgb(0xFFFFFF) }
    }
}

impl Theme {
    pub fn ore() -> Self {
        Self { light: Scheme::new(0xFFFFFF, 0x161616, 0xD2460F), dark: Scheme::new(0x161616, 0xF2F2F2, 0xE85A28) }
    }

    pub fn scheme(&self, dark: bool) -> &Scheme {
        if dark { &self.dark } else { &self.light }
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

#[cfg(test)]
mod tests;

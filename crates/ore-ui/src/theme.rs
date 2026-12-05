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

/// One appearance's tokens: rune-kit's semantic [`Kit`] plus Ore's own signal colour.
#[derive(Clone)]
pub struct Scheme {
    pub kit: Kit,
    /// Unread dots and flags, nothing else.
    pub signal: Color,
}

impl Scheme {
    fn new(page: u32, ink: u32, signal: u32) -> Self {
        let signal = srgb(signal);
        Self { kit: Kit::from_palette(PaletteSeed { bg: srgb(page), fg: srgb(ink), accent: signal }), signal }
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
fn srgb(rgb: u32) -> Color {
    let channel = |shift: u32| rune::color::srgb_decode(((rgb >> shift) & 0xFF) as f32 / 255.0);
    Color { r: channel(16), g: channel(8), b: channel(0), a: 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_values_decode_as_runes_parser_does() {
        for (value, text) in [(0xD2460F, "#D2460F"), (0xE85A28, "#E85A28"), (0x161616, "#161616")] {
            assert_eq!(srgb(value), rune::color::hex(text).unwrap());
        }
    }
}

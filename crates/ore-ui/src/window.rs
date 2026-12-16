//! What the window is made of: a ground that lets a little of the desktop through, blurred, and
//! the panes that lie on it, each letting a little of the ground through. Both are mostly
//! opaque: enough shows for the window to feel light on the desktop, never enough to read by or
//! to be read through. Words keep their contrast on either, whatever lies behind the window
//! ([`Ground`]).
//!
//! The system draws the blur: a material behind the whole window on a Mac, the backdrop the
//! window asked for on Windows and Wayland ([`SYSTEM_BACKDROP`]). Where there is none, or the
//! person asked their system for less transparency or more contrast, both are solid
//! ([`Backdrop::Solid`]), in the colours they would have over nothing.

use rune::color::{srgb_decode, srgb_encode};
use rune::{Color, Cx, El, MacVisualEffectMaterial, MaterialParams, SystemMaterial, WindowBackdrop, el};

use crate::{Contrast, Scheme};

/// The backdrop the window asks its system for: Desktop Acrylic on Windows, the compositor's blur
/// on Wayland, nothing on a Mac, where [`window`] lays a material of its own.
pub const SYSTEM_BACKDROP: WindowBackdrop =
    if cfg!(target_os = "windows") { WindowBackdrop::Acrylic } else { WindowBackdrop::Blur };

/// What a system puts behind the window, and how much of the window's own colour covers it: in the
/// light appearance, then the dark.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Blur {
    /// The greys it comes to over a black desktop and over a white one, of 1.
    span: [[f32; 2]; 2],
    cover: [f32; 2],
}

/// A Mac's material ([`MATERIAL`]), as measured on screen: it has a light of its own, and keeps what
/// lies behind it within a narrow span of that, so a window can be covered less.
const MAC: Blur = Blur { span: [[0.78, 0.88], [0.145, 0.32]], cover: [0.65, 0.76] };
/// The desktop and nothing else, blurred: anything from black to white.
const BARE: Blur = Blur { span: [[0.0, 1.0]; 2], cover: [0.85, 0.82] };
const BLUR: Blur = if cfg!(target_os = "macos") { MAC } else { BARE };
const MATERIAL: MacVisualEffectMaterial = MacVisualEffectMaterial::UnderWindowBackground;

/// How much of the page's colour covers the window under a pane: light, then dark.
const PANE_COVER: [f32; 2] = [0.80, 0.66];

impl Blur {
    /// The middle of what it puts behind the window.
    fn middle(self, dark: bool) -> Color {
        let [dimmest, brightest] = self.span[usize::from(dark)];
        let grey = srgb_decode(f32::midpoint(dimmest, brightest));
        Color { r: grey, g: grey, b: grey, a: 1.0 }
    }

    /// The fills of `window` around panes of `page`, over it.
    fn ground(self, window: Color, page: Color, dark: bool) -> Ground {
        let appearance = usize::from(dark);
        let window_fill = covering(window, self.middle(dark), self.cover[appearance]);
        Ground { window: window_fill, pane: covering(page, window, PANE_COVER[appearance]) }
    }
}

/// The fill that comes to `shown` where it covers `behind` by `cover`, or as near as a fill gets: the
/// light that shows through it is taken out of its own.
fn covering(shown: Color, behind: Color, cover: f32) -> Color {
    let channel = |shown: f32, behind: f32| {
        let (shown, behind) = (srgb_encode(shown), srgb_encode(behind));
        srgb_decode(((shown - behind * (1.0 - cover)) / cover).clamp(0.0, 1.0))
    };
    Color { r: channel(shown.r, behind.r), g: channel(shown.g, behind.g), b: channel(shown.b, behind.b), a: cover }
}

/// What lies behind the window, for it to be drawn over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// The desktop, blurred by the system: the window lets a little of it through.
    Blurred,
    /// Nothing to let through, or the person asked for nothing to be.
    Solid,
}

impl Backdrop {
    /// What lies behind the window `cx` draws.
    pub fn of<S>(cx: &Cx<S>) -> Self {
        let asked_not_to = cx.system_reduced_transparency() || Contrast::of(cx) == Contrast::Increased;
        let blurred = cfg!(target_os = "macos") || cx.window_backdrop().is_active();
        if blurred && !asked_not_to { Self::Blurred } else { Self::Solid }
    }
}

/// The window's two fills over one [`Backdrop`]: what surrounds the panes, and what a pane is
/// made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ground {
    pub window: Color,
    pub pane: Color,
}

impl Ground {
    /// The fills of `window` around panes of `page`, over `backdrop`.
    pub(crate) fn over(backdrop: Backdrop, window: Color, page: Color, dark: bool) -> Self {
        match backdrop {
            Backdrop::Solid => Self { window, pane: page },
            Backdrop::Blurred => BLUR.ground(window, page, dark),
        }
    }
}

/// `content` in a window over `backdrop`: the system's material on a Mac, the ground over it, and
/// `content` on that, which fills nothing where the ground is to show.
pub fn window(scheme: &Scheme, backdrop: Backdrop, content: El) -> El {
    let layer = |key: &'static str, fill: Color| {
        el().key(key).pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0)).fill(fill).a11y_hidden()
    };
    let ground = scheme.ground(backdrop);
    let mut root = el().key("window").w_full().h_full();
    if backdrop == Backdrop::Blurred && cfg!(target_os = "macos") {
        // Its fill stands in where the system draws no material: in a snapshot.
        let material = MaterialParams::new().macos_material(MATERIAL);
        root = root.child(
            layer("window-material", BLUR.middle(scheme.kit.dark))
                .system_material_with(SystemMaterial::Popover, material),
        );
    }
    root.child(layer("window-ground", ground.window)).child(content)
}

#[cfg(test)]
mod tests;

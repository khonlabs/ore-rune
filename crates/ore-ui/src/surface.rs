//! What things lie on, so that depth reads from lightness and a hairline rather than from shadow:
//! a [`pane`] for each of what stands side by side in the window; a [`card`] for something that
//! stands on its own, a step lighter than what it lies on; a [`tile`] for one of a few alike;
//! [`raised`] for the one field a page is for; and [`glass`] for what floats over the page and lets
//! it show through, blurred. Glass is only for controls that float: what is read never lies on it.
//! What floats is lifted by one soft shadow at most ([`lift`]), never by a cast one.
//!
//! How the window's panes meet is the person's [`PaneStyle`]: each set apart on the window, or
//! all of one surface edge to edge, a line between every two.

use rune::{Color, El, Shadow};
use rune_kit::Kit;

use crate::panes::{self, Seam};
use crate::space;

/// How the panes of the window meet one another, the sidebar and the window's edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PaneStyle {
    /// Each pane a rounded surface of its own, the window showing round it: depth from lightness.
    #[default]
    Separate,
    /// The sidebar, the top bar and every pane one surface edge to edge, a hairline where two meet:
    /// fewer layers, the window calm and of a piece.
    Joined,
}

impl PaneStyle {
    /// Every style, in the order Settings offers them.
    pub const ALL: [Self; 2] = [Self::Separate, Self::Joined];

    /// What lies between two panes side by side, the line in `k`'s colours.
    pub fn seam(self, k: &Kit) -> Seam {
        match self {
            Self::Separate => Seam::Gap,
            Self::Joined => Seam::Line(hairline(k)),
        }
    }

    /// How wide its [`seam`](Self::seam) is, which the window's room for panes has to spare
    /// between every two.
    pub fn gap(self) -> f32 {
        match self {
            Self::Separate => panes::GAP,
            Self::Joined => LINE,
        }
    }

    /// How much of the window shows round the panes, at each edge the sidebar isn't beside.
    pub fn margin(self) -> f32 {
        match self {
            Self::Separate => space::SM,
            Self::Joined => 0.0,
        }
    }

    /// What Settings calls it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Separate => "Separate",
            Self::Joined => "Joined",
        }
    }

    /// The name it is kept under. Never changed: a choice an earlier Ore kept reads by it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Separate => "separate",
            Self::Joined => "joined",
        }
    }

    /// The style kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|style| style.name() == name)
    }
}

/// How much of what lies behind glass is blurred into it, and how much of its own colour covers
/// that: enough for words on it to read over anything, a white picture under a dark bar too, with
/// or without the blur, which Rune leaves out under Reduce Transparency.
const GLASS_BLUR: f32 = 20.0;
const GLASS_FILL: f32 = 0.92;

/// How dark the one soft shadow under what floats is, on a light page, then on a dark one, where
/// the same shade would vanish.
const LIFT: [f32; 2] = [0.12, 0.30];

/// How wide a line between two things is.
pub const LINE: f32 = 1.0;

/// `content` in a pane of the window: one of several side by side, with the continuous corners
/// every surface has and a hairline round it, so that each stands as a thing of its own on the
/// window that shows between them. Clips rectangularly (`clip_soft(0.0)`) rather than by rounded
/// mask so scroll fast-paths stay active inside the pane.
pub fn pane(k: &Kit, content: El) -> El {
    let radius = k.radius.lg;
    content.fill(k.c.bg_base).radius(radius).continuous_corners().border(LINE, hairline(k)).clip_soft(0.0)
}

/// `content` as a card: a surface of its own in a page, a step lighter than the page, with the
/// continuous corners every surface has.
pub fn card(k: &Kit, content: El) -> El {
    content.fill(k.c.layer_01).radius(k.radius.md).continuous_corners().border(LINE, hairline(k))
}

/// `content` as the one thing a page is for, a field the person starts from: lifted off whatever
/// it stands on, which is a step lighter than a card in the dark, and the page's own white, the
/// lightest there is, in the light. Rounded as a field is, edged as a control is.
pub fn raised(k: &Kit, content: El) -> El {
    let fill = if k.dark { k.c.layer_02 } else { k.c.bg_base };
    content.fill(fill).radius(k.radius.md).continuous_corners().border(LINE, k.c.border_base).clip_rounded(k.radius.md)
}

/// `content` as one of a few tiles alike: a card without an edge of its own.
pub fn tile(k: &Kit, content: El) -> El {
    content.fill(k.c.layer_01).radius(k.radius.md).continuous_corners()
}

/// `content` as glass `height` points tall, its corners `radius`, which shares its centre of
/// rounding with the controls on it: a bar of controls that floats over the page, edged by one
/// even line and lifted off the page by the soft shadow of what floats.
pub fn glass(k: &Kit, content: El, height: f32, radius: f32) -> El {
    let c = &k.c;
    content
        .h(height)
        .radius(radius)
        .continuous_corners()
        .fill(k.alpha(c.layer_02, GLASS_FILL))
        .backdrop_blur(GLASS_BLUR)
        .border(LINE, c.border_base)
        .box_shadow(lift(k.dark))
}

/// The one shadow under what floats, on a dark page or a light one: a point down, two soft, so it
/// sits on the page rather than hovering high above it.
pub fn lift(dark: bool) -> Shadow {
    Shadow { y: 1.0, blur: 2.0, color: shade(LIFT[usize::from(dark)]), ..Shadow::default() }
}

/// How tall a [`cluster`] is: a regular control and the surface round it.
pub const CLUSTER: f32 = 4.0 * space::GRID;

/// `controls`, a row of buttons that act on one thing, on one surface: grouped by what they do, as
/// a toolbar's are, rather than each standing alone. Solid, as it comes to lie over words (a row's,
/// under the pointer) which would show through between its glyphs. Its corners are a control's, the
/// glyphs' buttons on it a step in ([`cluster_radius`]).
pub fn cluster(k: &Kit, controls: El) -> El {
    let c = &k.c;
    controls
        .h(CLUSTER)
        .px(space::XS)
        .center_y()
        .radius(cluster_radius(k))
        .continuous_corners()
        .fill(c.layer_02)
        .border(LINE, c.border_base)
}

/// How round a [`cluster`], or glass as tall as one, is: a control's corner, so a glyph's button
/// on it, [`space::XS`] in, shares its centre of rounding.
pub fn cluster_radius(k: &Kit) -> f32 {
    k.radius.sm
}

/// The edge of a surface on a surface: barely there, so the step in lightness does the work.
pub fn hairline(k: &Kit) -> Color {
    k.c.border_muted
}

/// Black at `alpha`, for the shadow under what floats.
fn shade(alpha: f32) -> Color {
    Color { r: 0.0, g: 0.0, b: 0.0, a: alpha }
}

#[cfg(test)]
mod tests;

//! What things lie on. The window's panes are the kit's; these are what a pane holds, so depth
//! reads from lightness and a hairline rather than from shadow: the [`window`] itself, behind
//! every page, for what stands beside the kit's panes; a [`well`] for the stage a page's
//! content is shown on, sunk into the page; a [`card`] for something that stands on its own, a
//! step lighter than what it lies on; a [`tile`] for one of a few alike; and [`glass`] for what
//! floats over the page and lets it show through. Glass is only for controls that float: what is
//! read never lies on it.

use rune::{Color, El, Shadow};
use rune_kit::Kit;

use crate::space;

/// How much of what lies behind glass is blurred into it, and how much of its own colour covers
/// that: enough for a glyph on it to read over anything, with or without the blur, which Rune
/// leaves out under Reduce Transparency.
const GLASS_BLUR: f32 = 20.0;
const GLASS_FILL: f32 = 0.78;
/// How much of the ink the edge of a piece of glass takes: one even line round it.
const GLASS_EDGE: f32 = 0.10;

/// How wide a line between two things is.
pub const LINE: f32 = 1.0;

/// How far a [`well`] lies in from the edges of the page it is sunk into.
pub const WELL_INSET: f32 = space::SM;

/// `content` on the window: what the pages lie on, the deepest there is. For what stands beside
/// the kit's panes, which lie on it themselves.
pub fn window(k: &Kit, content: El) -> El {
    content.fill(k.c.bg_deep)
}

/// `content` on a well: a stage sunk into the page, as deep as the window behind the page, so
/// that what stands on it is lit against the dark. Its corners follow the page's own, a step
/// inside them: the page's radius less [`WELL_INSET`].
pub fn well(k: &Kit, content: El) -> El {
    let radius = (k.radius.lg - WELL_INSET).max(0.0);
    content.fill(k.c.bg_deep).radius(radius).continuous_corners().clip_rounded(radius)
}

/// `content` as a card: a surface of its own in a page, a step lighter than the page, with the
/// continuous corners every surface has.
pub fn card(k: &Kit, content: El) -> El {
    content.fill(k.c.layer_01).radius(k.radius.md).continuous_corners().border(1.0, hairline(k))
}

/// `content` as one of a few tiles alike: a card without an edge of its own.
pub fn tile(k: &Kit, content: El) -> El {
    content.fill(k.c.layer_01).radius(k.radius.md).continuous_corners()
}

/// `content` as glass, its ends round as a capsule `height` points tall: a bar of controls that
/// floats over the page, edged by one even line and lifted off the page by a soft
/// shadow.
pub fn glass(k: &Kit, content: El, height: f32) -> El {
    let c = &k.c;
    content
        .h(height)
        .radius(height / 2.0)
        .fill(k.alpha(c.layer_02, GLASS_FILL))
        .backdrop_blur(GLASS_BLUR)
        .border(LINE, k.alpha(c.text_base, GLASS_EDGE))
        .box_shadow(Shadow { y: space::SM, blur: space::LG, color: shade(0.28), ..Shadow::default() })
}

/// How tall a [`cluster`] is: a regular control and the glass round it.
pub const CLUSTER: f32 = 4.0 * space::GRID;

/// `controls`, a row of buttons that act on one thing, on one piece of glass: grouped by what
/// they do, as a toolbar's are, rather than each standing alone.
pub fn cluster(k: &Kit, controls: El) -> El {
    let c = &k.c;
    controls
        .h(CLUSTER)
        .px(space::XS)
        .center_y()
        .radius(CLUSTER / 2.0)
        .fill(k.alpha(c.layer_02, GLASS_FILL))
        .border(LINE, k.alpha(c.text_base, GLASS_EDGE))
}

/// How wide a [`dock`] is: a large control and the glass round it.
pub const DOCK: f32 = 6.0 * space::GRID;

/// `places`, a column of round buttons that each go to a part of the window, on one tall piece
/// of glass that floats beside the page: the window's way about, never a list to read.
pub fn dock(k: &Kit, places: El) -> El {
    let c = &k.c;
    places
        .w(DOCK)
        .py(space::XS)
        .gap(space::XS)
        .items_center()
        .radius(DOCK / 2.0)
        .fill(k.alpha(c.layer_02, GLASS_FILL))
        .border(LINE, k.alpha(c.text_base, GLASS_EDGE))
        .box_shadow(Shadow { y: space::SM, blur: space::LG, color: shade(0.24), ..Shadow::default() })
}

/// The edge of a surface on a surface: barely there, so the step in lightness does the work.
pub fn hairline(k: &Kit) -> Color {
    k.alpha(k.c.text_base, 0.06)
}

/// Black at `alpha`, for the shadow under what floats.
fn shade(alpha: f32) -> Color {
    Color { r: 0.0, g: 0.0, b: 0.0, a: alpha }
}

#[cfg(test)]
mod tests;

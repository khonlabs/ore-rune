//! What things lie on, so that depth reads from lightness and a hairline rather than from shadow:
//! a [`pane`] for each of what stands side by side in the window; a [`card`] for something that
//! stands on its own, a step lighter than what it lies on; a [`tile`] for one of a few alike;
//! [`raised`] for the one field a page is for; [`dotted`] paper for a page to write on; and
//! [`glass`] for what floats over the page and lets it show through. Glass is only for controls
//! that float: what is read never lies on it.

use rune::{Color, El, Shadow, Shape};
use rune_kit::Kit;

use crate::space;
use crate::window::Ground;

/// How much of what lies behind glass is blurred into it, and how much of its own colour covers
/// that: enough for words on it to read over anything, a white picture under a dark bar too, with
/// or without the blur, which Rune leaves out under Reduce Transparency.
const GLASS_BLUR: f32 = 20.0;
const GLASS_FILL: f32 = 0.92;
/// How much of the ink the edge of a piece of glass takes: one even line round it.
const GLASS_EDGE: f32 = 0.10;

/// How wide a line between two things is.
pub const LINE: f32 = 1.0;

/// `content` in a pane of the window, on `ground`: one of several side by side, with the continuous
/// corners every surface has and a hairline round it, so that each stands as a thing of its own on
/// the window that shows between them.
pub fn pane(k: &Kit, ground: Ground, content: El) -> El {
    let radius = k.radius.lg;
    content.fill(ground.pane).radius(radius).continuous_corners().border(LINE, hairline(k)).clip_rounded(radius)
}

/// `content` as a card: a surface of its own in a page, a step lighter than the page, with the
/// continuous corners every surface has.
pub fn card(k: &Kit, content: El) -> El {
    content.fill(k.c.layer_01).radius(k.radius.md).continuous_corners().border(1.0, hairline(k))
}

/// `content` as the one thing a page is for, a field the person starts from: lifted off whatever
/// it stands on, which is a step lighter than a card in the dark, and the page's own white, the
/// lightest there is, in the light.
pub fn raised(k: &Kit, content: El) -> El {
    let fill = if k.dark { k.c.layer_02 } else { k.c.bg_base };
    content.fill(fill).radius(k.radius.lg).continuous_corners().border(LINE, hairline(k)).clip_rounded(k.radius.lg)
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

/// How far apart the dots of [`dotted`] paper are, how wide each is, and how much of the ink it
/// takes.
const DOTS_APART: f32 = 3.0 * space::GRID;
const DOT: f32 = 2.0;
const DOT_INK: f32 = 0.07;

/// `content` on dotted paper, its dots on the grid from the top-left corner: a page to write on,
/// told from one to read without a word.
pub fn dotted(k: &Kit, content: El) -> El {
    let ink = k.alpha(k.c.text_base, DOT_INK);
    content.shape_with(move |[width, height], _| {
        let along = |length: f32| {
            let count = (length / DOTS_APART).ceil().max(0.0) as usize;
            (0..count).map(|at| (at as f32 + 0.5) * DOTS_APART - DOT / 2.0)
        };
        along(height)
            .flat_map(|y| along(width).map(move |x| [x, y]))
            .fold(Shape::new(), |paper, [x, y]| paper.rounded_rect([x, y, DOT, DOT], DOT / 2.0, ink))
    })
}

/// How tall a [`cluster`] is: a regular control and the capsule round it.
pub const CLUSTER: f32 = 4.0 * space::GRID;

/// `controls`, a row of buttons that act on one thing, on one capsule: grouped by what they do, as
/// a toolbar's are, rather than each standing alone. Solid, as it comes to lie over words (a row's,
/// under the pointer) which would show through between its glyphs.
pub fn cluster(k: &Kit, controls: El) -> El {
    let c = &k.c;
    controls
        .h(CLUSTER)
        .px(space::XS)
        .center_y()
        .radius(CLUSTER / 2.0)
        .fill(c.layer_02)
        .border(LINE, k.alpha(c.text_base, GLASS_EDGE))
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

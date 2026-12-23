//! The boxes a page draws: their fill, what is painted over it, their frame, corners and shadows.

use ore_core::document::{Border, Look, Shadow, Sides};
use rune::{Color, El, el};

use crate::Source;
use crate::fragments::{Painter, paint};

impl<H: 'static, S: Source<H>> Painter<'_, '_, H, S> {
    /// An empty box `size` large, dressed as `look` draws it, in the frame `border`, with the corners
    /// it has at its `ends`. What the page gives no colour is in `ink`.
    pub fn dressed(&self, look: &Look, border: Sides<Border>, ends: Sides<bool>, size: [f32; 2], ink: Color) -> El {
        let [width, height] = size.map(|length| length * self.times);
        let round = corners(look, ends, [width, height], self.times);
        let mut element = el().corners(round);
        if !look.shadows.is_empty() {
            let shadows = look.shadows.iter().map(|shadow| self.shadow(shadow, ink));
            element = shadows.fold(element, El::box_shadow).shadow_outside();
        }
        if let Some(fill) = look.fill {
            element = element.fill(paint(fill));
        }
        if look.layers.is_empty() {
            return self.framed(element, border, size, round, ink);
        }
        // The first is over the rest, and the frame over them all.
        let layers = look.layers.iter().rev().filter_map(|layer| self.layer(layer, border, size, round));
        let element = element.children(layers);
        if border.to_array().into_iter().any(Border::shows) {
            let ring = el().absolute(0.0, 0.0).size(width, height).corners(round);
            return element.child(self.framed(ring, border, size, round, ink));
        }
        element
    }

    fn shadow(&self, shadow: &Shadow, ink: Color) -> rune::Shadow {
        let [x, y, blur, spread] =
            [shadow.right, shadow.down, shadow.blur, shadow.spread].map(|length| length.get() * self.times);
        rune::Shadow { x, y, blur, spread, color: shadow.color.map_or(ink, paint), inset: shadow.inset }
    }

    /// `body`, the page's whole, painted as its canvas is.
    pub fn canvas(&self, body: El) -> El {
        let canvas = &self.page.document.canvas;
        let body = match canvas.fill {
            Some(fill) => {
                let fill = paint(fill);
                body.fill(self.page.k.c.page.mix(Color { a: 1.0, ..fill }, fill.a))
            }
            None => body,
        };
        if canvas.layers.is_empty() {
            return body;
        }
        // Laid out in the frame that first draws it.
        let key = self.page.source.key("body");
        let Some([width, height]) = rune::memo::layout_size(&key) else { return body };
        let size = [width / self.times, height / self.times];
        let layers = canvas.layers.iter().rev();
        let painted =
            layers.filter_map(|layer| self.layer(layer, Sides::default(), size, [0.0; 4])).collect::<Vec<_>>();
        painted.into_iter().fold(body, El::child)
    }
}

/// How round the corners of a box of `look` are drawn, top left first, `times` as large as its page
/// has them: a share of its shorter side where that says one. Corners at an end that isn't the
/// box's own are square.
pub(crate) fn corners(look: &Look, ends: Sides<bool>, size: [f32; 2], times: f32) -> [f32; 4] {
    let side = size[0].min(size[1]) / times;
    let own = [ends.top && ends.left, ends.top && ends.right, ends.bottom && ends.right, ends.bottom && ends.left];
    let mut corners = look.radius.into_iter().zip(own);
    std::array::from_fn(|_| match corners.next() {
        Some((corner, true)) => corner.of(side).max(0.0) * times,
        _ => 0.0,
    })
}

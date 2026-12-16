//! Ore's mark, pressed into the page over the field: the O of its name, its stroke thick and thin
//! as a chisel's, a step darker than the page with its lower edge catching the light. It says
//! whose page it is and asks for no more.

use ore_ui::{Scheme, space};
use rune::{Color, El, Icon, el, icon};

/// How tall the mark is.
const SIZE: f32 = 8.0 * space::GRID;
/// How far below the mark the light its edge catches lies.
const DEPTH: f32 = 1.0;

/// An upright O, thin at its head and foot.
static LETTER: Icon = Icon {
    name: "ore-mark",
    view: 64.0,
    body: r#"<path fill="currentColor" d="M32 4C17.6 4 8 16.2 8 32C8 47.8 17.6 60 32 60C46.4 60 56 47.8 56 32C56 16.2 46.4 4 32 4Z M32 7C40.2 7 45 17.6 45 32C45 46.4 40.2 57 32 57C23.8 57 19 46.4 19 32C19 17.6 23.8 7 32 7Z" fill-rule="evenodd"/>"#,
};

pub(crate) fn view(scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let (cut, edge) = if k.dark {
        (Color::BLACK.alpha(0.40), Color::WHITE.alpha(0.12))
    } else {
        (Color::BLACK.alpha(0.12), Color::WHITE.alpha(0.60))
    };
    let letter = |color, y| el().absolute(0.0, y).child(icon(&LETTER, SIZE).color(color));
    el().key("home-mark").size(SIZE, SIZE + DEPTH).a11y_hidden().child(letter(edge, DEPTH)).child(letter(cut, 0.0))
}

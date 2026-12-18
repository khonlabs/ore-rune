//! How a page of settings is laid out: titled groups, each a card of rows, a row saying what the
//! setting is and does beside the control that changes it. Settings' own pages use it, and the
//! pages features hand Settings.

use crate::space;
use rune::{El, col, row, text};
use rune_kit::{Divider, Kit};

/// A titled group of settings: the rows in one card, a hairline between each.
pub fn section(k: &Kit, title: &str, rows: Vec<El>) -> El {
    let mut lines = col().w_full();
    for (at, setting) in rows.into_iter().enumerate() {
        if at > 0 {
            lines = lines.child(hairline(k));
        }
        lines = lines.child(setting);
    }
    col()
        .w_full()
        .gap(space::SM)
        .child(text(title).font(k.ty.small_medium).color(k.c.text_muted).px(space::MD))
        .child(card(k, lines))
}

/// The card a group of settings lies in.
pub fn card(k: &Kit, content: El) -> El {
    col().w_full().radius(k.radius.md).border(1.0, k.c.border_muted).child(content)
}

/// A setting: its name, and what it does, beside the control that changes it.
pub fn setting(k: &Kit, name: &str, detail: &str, control: El) -> El {
    setting_with_detail(k, name, text(detail).font(k.ty.caption()).color(k.c.text_muted).wrap(), control)
}

/// A setting whose words under its name say something of their own, as a warning; one with
/// nothing to change for now has no control.
pub fn setting_with_detail(k: &Kit, name: &str, detail: El, control: impl Into<Option<El>>) -> El {
    row()
        .w_full()
        .gap(space::MD)
        .px(space::MD)
        .py(space::SM)
        .center_y()
        .child(col().grow(1.0).min_w(0.0).child(text(name).font(k.ty.ui).color(k.c.text_base)).child(detail))
        .children(control.into())
}

/// How thick the outline of a setting the person was sent to is: as a row a menu acts on.
const MARK: f32 = 2.0;

/// `setting`, outlined as the one the person was sent to, in its card's corners, for them to find it.
pub fn marked(k: &Kit, setting: El) -> El {
    setting.radius(k.radius.md).outline(MARK, -MARK, k.c.border_focus)
}

/// The hairline between two rows of a card, inset as the rows are.
fn hairline(k: &Kit) -> El {
    row().w_full().px(space::MD).child(Divider::horizontal().build(k))
}

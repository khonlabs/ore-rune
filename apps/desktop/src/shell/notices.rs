//! The notices over the foot of the window ([`Notices`](crate::app::Notices)), centred below the
//! content beside the composers in the corner: what a change did and a message being sent, with
//! Undo, a file that is ready, with Open, and what went wrong, each with a close button. The newest sits lowest. Their time stands
//! still while the pointer rests on them.

use ore_feature_composer as composer;
use ore_ui::{Scheme, space};
use rune::{Edge, El, Spring, Transition, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

use super::keys;
use crate::App;
use crate::app::Notice;

/// The widest a notice grows before its text wraps, in points.
const MAX_WIDTH: f32 = 480.0;

/// The narrowest the notices get beside the composers: where the window has less room than this
/// beside them, the notices lie over them rather than go unread.
const MIN_WIDTH: f32 = 30.0 * space::GRID;

/// The layer the notices lie in, for the content pane to lay over its foot beside the composers in
/// the corner; nothing while none shows. Only the notices take the pointer: the rest of the strip
/// lets it through.
pub(crate) fn layer(s: &App, scheme: &Scheme) -> Option<El> {
    let k = &scheme.kit;
    let mut showing = s.notices.showing().peekable();
    showing.peek()?;
    let stack = col()
        .key("notices")
        .gap(space::SM)
        .items_center()
        .children(showing.map(|(id, notice)| banner(s, id, notice, k)))
        .on_hover_change(|s: &mut App, over: bool, tx: &mut Tx| s.notices.hover(over, tx.clock()));
    let beside_composers = composer::footprint(&s.dock);
    Some(
        col()
            .key("notice-layer")
            .pin(Some(0.0), None, Some(beside_composers), Some(space::LG))
            .min_w(MIN_WIDTH)
            .items_center()
            .child(stack),
    )
}

/// One notice: an icon for a problem, what it says, Undo for a change or Open for a file, and the
/// close button.
fn banner(s: &App, id: u64, notice: &Notice, k: &Kit) -> El {
    let c = &k.c;
    let said = notice.text();
    // A problem is told at once, over what a screen reader is saying; a change in its turn.
    let role = match notice {
        Notice::Changed { .. } | Notice::Sending { .. } | Notice::Done(_) | Notice::Ready { .. } => "status",
        Notice::Problem(_) => "alert",
    };
    let mut line = row()
        .key(format!("notice-{id}"))
        .role(role)
        .label(said.to_owned())
        .max_w(MAX_WIDTH)
        .pl(space::MD)
        .pr(space::SM)
        .py(space::SM)
        .gap(space::SM)
        .center_y()
        .radius(k.radius.md)
        .fill(c.layer_01);
    if let Notice::Problem(_) = notice {
        line = line.child(icon(k.glyph.circle_x, 16.0).color(c.danger.fg).a11y_hidden());
    }
    let said = text(said.to_owned()).key(format!("notice-{id}-said")).font(k.ty.ui).color(c.text_base);
    line = line.child(said.wrap().shrink());
    if let Some(change) = notice.change() {
        let mut undo = Button::new("Undo")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut App, tx: &mut Tx| s.undo_change(change, tx.clock()));
        // ⌘Z takes back the newest change: the key is this button's only while it reports that.
        if s.history.latest() == Some(change)
            && let Some(hint) = keys::UNDO.hint(s.choices.single_keys)
        {
            undo = undo.shortcut(hint).show_shortcut();
        }
        line = line.child(undo.build(k).key(format!("notice-{id}-undo")));
    }
    if let Notice::Ready { .. } = notice {
        let open = Button::new("Open")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(move |s: &mut App, tx: &mut Tx| s.open_ready(id, tx));
        line = line.child(open.build(k).key(format!("notice-{id}-open")));
    }
    let close = IconButton::new(k.glyph.close)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Close")
        .on_press(move |s: &mut App, tx: &mut Tx| s.dismiss_notice(id, tx.clock()));
    line = line.child(close.build(k).key(format!("notice-{id}-close")));

    k.elevate(line, &k.elevation.floating)
        .transition(Transition::move_edge(Edge::Bottom))
        .motion(Spring::new(0.28, 0.0))
}

#[cfg(test)]
mod tests;

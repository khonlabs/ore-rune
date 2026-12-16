//! The notices over the foot of the window ([`Notices`](crate::app::Notices)), centred below the
//! panes: what a change did and a message being sent, with
//! Undo, and what went wrong, each with a close button. The newest sits lowest. Their time stands
//! still while the pointer rests on them.

use ore_feature_workspace::{Shows, Stand};
use ore_ui::{Scheme, space};
use rune::{Edge, El, Spring, Transition, Tx, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit};

use super::keys;
use crate::App;
use crate::app::Notice;

/// How far over the foot of the window the notices are while the panes have feet of their own.
const OVER_A_FOOT: f32 = 10.0 * space::GRID;

/// The widest a notice grows before its text wraps, in points.
const MAX_WIDTH: f32 = 480.0;

/// The layer the notices lie in, over the foot of the panes; nothing while none shows. Only the
/// notices take the pointer: the rest of the strip lets it through.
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
    Some(
        col()
            .key("notice-layer")
            .pin(Some(0.0), None, Some(0.0), Some(if has_foot(s) { OVER_A_FOOT } else { space::LG }))
            .items_center()
            .child(stack),
    )
}

/// Whether a pane that shows has something to press along its foot, which a notice would cover:
/// the way to answer the message open, to send one, to ask.
fn has_foot(s: &App) -> bool {
    s.workspace.tab().panes().iter().filter(|pane| pane.stand == Stand::Open).any(|pane| match pane.shows {
        Shows::Page => !s.selection.is_empty(),
        Shows::Chat | Shows::Autopilot | Shows::Draft(_) => true,
        Shows::List | Shows::Glance | Shows::Calendar | Shows::Note(_) => false,
    })
}

/// One notice: an icon for a problem, what it says, Undo for a change, and the close button.
fn banner(s: &App, id: u64, notice: &Notice, k: &Kit) -> El {
    let c = &k.c;
    let said = notice.text();
    // A problem is told at once, over what a screen reader is saying; a change in its turn.
    let role = match notice {
        Notice::Changed { .. } | Notice::Sending { .. } | Notice::Done(_) => "status",
        Notice::Problem(_) => "alert",
    };
    let mut line = row().w_full().gap(space::SM).center_y();
    if let Notice::Problem(_) = notice {
        line = line.child(icon(k.glyph.circle_x, 16.0).color(c.danger.fg).a11y_hidden());
    }
    line = line.child(text(said.to_owned()).font(k.ty.ui).color(c.text_base).wrap().grow(1.0).shrink());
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
    let close = IconButton::new(k.glyph.close)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Close")
        .on_press(move |s: &mut App, tx: &mut Tx| s.dismiss_notice(id, tx.clock()));
    line = line.child(close.build(k).key(format!("notice-{id}-close")));

    let surface = row()
        .key(format!("notice-{id}"))
        .role(role)
        .label(said.to_owned())
        .max_w(MAX_WIDTH)
        .pl(space::MD)
        .pr(space::SM)
        .py(space::SM)
        .radius(k.radius.md)
        .fill(c.layer_01)
        .child(line);
    k.elevate(surface, &k.elevation.floating)
        .transition(Transition::move_edge(Edge::Bottom))
        .motion(Spring::new(0.28, 0.0))
}

#[cfg(test)]
mod tests;

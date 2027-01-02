//! The notices over the foot of the window ([`Notices`](crate::app::Notices)), centred below the
//! content beside the composers in the corner, each with what it offers and a close button: what a
//! change did and a message being sent, with Undo, one that went, with View, one that hasn't, with the
//! way to the Outbox or to sign in again, a file that is ready, with Open, and what went wrong. The
//! newest sits lowest. Their time stands still while the pointer rests on them. What is done in
//! Settings is told over it.

use ore_feature_accounts as accounts;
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
            // Over a dialog, what a notice offers is pressed there, and leaves the dialog open.
            .modal_exempt(true)
            .child(stack),
    )
}

/// One notice: an icon for a problem, what it says, what it offers, and the close button.
fn banner(s: &App, id: u64, notice: &Notice, k: &Kit) -> El {
    let c = &k.c;
    let said = notice.text();
    // A problem is told at once, over what a screen reader is saying; a change in its turn.
    let role = if notice.is_alert() { "alert" } else { "status" };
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
    if notice.is_alert() {
        line = line.child(icon(k.glyph.circle_x, 16.0).color(c.danger.fg).a11y_hidden());
    }
    let said = text(said.to_owned()).key(format!("notice-{id}-said")).font(k.ty.ui).color(c.text_base);
    line = line.child(if notice.is_cut_short() { said.truncate().shrink().min_w(0.0) } else { said.wrap().shrink() });
    line = line.children(offer(s, id, notice).map(|(button, key)| {
        let button = button.variant(ButtonVariant::Ghost).control_size(ControlSize::Small);
        button.build(k).key(format!("notice-{id}-{key}"))
    }));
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

/// The button for what notice `id` offers the person to do about what it says, and its key.
fn offer(s: &App, id: u64, notice: &Notice) -> Option<(Button, &'static str)> {
    if let Some(change) = notice.change() {
        let undo = Button::new("Undo").on_press(move |s: &mut App, tx: &mut Tx| s.undo_change(change, tx.clock()));
        // ⌘Z takes back the newest change: the key is this button's only while it reports that.
        let hint = s.keyboard().hint(&keys::UNDO).filter(|_| s.history.latest() == Some(change));
        return Some((hint.into_iter().fold(undo, |undo, hint| undo.shortcut(hint).show_shortcut()), "undo"));
    }
    match *notice {
        Notice::Sent { account, copy, .. } => {
            let view = move |s: &mut App, tx: &mut Tx| {
                s.dismiss_notice(id, tx.clock());
                s.show_sent_copy(account, copy);
            };
            Some((Button::new("View").on_press(view), "view"))
        }
        Notice::Unsent { reconnects: Some(account), .. } => {
            let sign_in = move |s: &mut App| accounts::renew(s, account);
            Some((Button::new("Reconnect…").on_press(sign_in), "reconnect"))
        }
        Notice::Late { .. } | Notice::Unsent { reconnects: None, .. } => {
            Some((Button::new("Outbox").on_press(|s: &mut App| s.show_outbox()), "outbox"))
        }
        Notice::Ready { .. } => {
            Some((Button::new("Open").on_press(move |s: &mut App, tx: &mut Tx| s.open_ready(id, tx)), "open"))
        }
        Notice::Changed { .. } | Notice::Sending { .. } | Notice::Done(_) | Notice::Problem(_) => None,
    }
}

#[cfg(test)]
mod tests;

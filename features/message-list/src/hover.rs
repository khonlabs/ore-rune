//! What a row offers the pointer over it, as Gmail's rows do: buttons to file and mark its message
//! at the end of its foot ([`RowAct`]), and to snooze it while it is kept, its flag to turn on or off, and its sender's face to check
//! it by ([`Choice::Check`]), which shows a tick while it is checked. Each acts on that row alone,
//! whatever else is chosen; the keyboard and the context menu reach the same, so they take no Tab
//! stops of their own.

use ore_core::density::Density;
use ore_core::selection::Event as Choice;
use ore_core::{Discarded, Message, MessageId};
use ore_ui::{Scheme, icons, space, surface};
use rune::{El, Icon, MotionIntent, PointerPress, Tx, el, icon, row};
use rune_kit::{ControlSize, IconButton, IconButtonVariant, Kit};

use crate::row::Gist;
use crate::{MessageListHost, row_height};

/// What a row's own buttons do to its message, and to it alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAct {
    Archive,
    /// Into Trash; from Trash, the question whether to delete it for good.
    Trash,
    /// Out of Junk or Trash, back to the Inbox.
    MoveToInbox,
    MarkRead(bool),
    /// Flagged if it isn't, unflagged if it is.
    ToggleFlag,
    /// Marked important if it isn't, not important if it is.
    ToggleImportant,
}

/// A button of the cluster: its key, icon, label and act.
type Button = (&'static str, &'static Icon, &'static str, RowAct);

/// The buttons a row of mail lying as `discarded`, read or not, offers: kept mail goes out of the
/// Inbox or into Trash, and mail thrown away back in or out for good, as the reader's toolbar
/// offers them; then the read mark, which says what it would make the message.
pub(crate) fn buttons(discarded: Option<Discarded>, read: bool) -> [Button; 3] {
    let [first, second] = match discarded {
        None => [
            ("archive", &icons::ARCHIVE, "Archive", RowAct::Archive),
            ("trash", &icons::TRASH, "Move to Trash", RowAct::Trash),
        ],
        Some(Discarded::Junk) => [
            ("inbox", &icons::INBOX, "Not Junk", RowAct::MoveToInbox),
            ("trash", &icons::TRASH, "Move to Trash", RowAct::Trash),
        ],
        Some(Discarded::Trash) => [
            ("inbox", &icons::INBOX, "Move to Inbox", RowAct::MoveToInbox),
            ("delete", &icons::DELETE_FOREVER, "Delete Forever…", RowAct::Trash),
        ],
    };
    let mark = if read {
        ("read", &icons::UNREAD, "Mark as Unread", RowAct::MarkRead(false))
    } else {
        ("read", &icons::UNREAD, "Mark as Read", RowAct::MarkRead(true))
    };
    [first, second, mark]
}

/// The row's buttons in a cluster pinned over its end, shown while the pointer is over the row:
/// over the end of its foot in full, centred on its one line in compact. Keyed
/// `message-{id}-actions`, each button `message-{id}-{key}`, Snooze last while it is kept.
pub(crate) fn actions<H: MessageListHost>(host: &H, m: &Message, gist: &Gist, density: Density, k: &Kit) -> El {
    let id = m.id;
    let discarded = host.store().discarded(m);
    let controls = buttons(discarded, !gist.unread)
        .into_iter()
        .fold(row().gap(space::XS), |controls, button| controls.child(act_button::<H>(id, button, k)));
    let controls = if discarded.is_none() { controls.child(snooze_button::<H>(id, k)) } else { controls };
    let cluster = on_hover(surface::cluster(k, controls).key(format!("message-{}-actions", id.0)));
    let pinned = match density {
        Density::Full => row().pin(None, None, Some(space::SM), Some(space::SM)),
        Density::Compact => {
            row().pin(None, Some((row_height(density) - surface::CLUSTER) / 2.0), Some(space::SM), None)
        }
    };
    pinned.child(cluster)
}

fn act_button<H: MessageListHost>(id: MessageId, (key, glyph, label, act): Button, k: &Kit) -> El {
    IconButton::new(glyph)
        .variant(IconButtonVariant::GhostMuted)
        .label(label)
        .help(label)
        .on_press(move |host: &mut H, tx: &mut Tx| host.act(id, act, tx))
        .build(k)
        .focusable(false)
        .key(format!("message-{}-{key}", id.0))
}

/// Snooze…, which opens the times the row can be snoozed until under itself. Keyed
/// `message-{id}-snooze`.
fn snooze_button<H: MessageListHost>(id: MessageId, k: &Kit) -> El {
    IconButton::new(&icons::CLOCK)
        .variant(IconButtonVariant::GhostMuted)
        .label("Snooze…")
        .help("Snooze…")
        .on_press(move |host: &mut H, tx: &mut Tx| {
            // Pressed by the pointer alone: it takes no Tab stop.
            if let Some(press) = tx.press_point() {
                let under = PointerPress { x: press.window_x - press.x, y: press.window_y - press.y + press.h };
                host.open_snooze_menu(id, under);
            }
        })
        .build(k)
        .focusable(false)
        .key(format!("message-{}-snooze", id.0))
}

/// The row's flag, which turns it on or off: in the signal colour while it, or any message of the
/// conversation it stands for, is flagged, and while not,
/// an outline shown only while the pointer is over the row. Keyed `message-{id}-flag`.
pub(crate) fn flag<H: MessageListHost>(id: MessageId, gist: &Gist, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let button = if gist.flagged {
        IconButton::from_el(icon(&icons::FLAG_FILLED, FLAG).color(scheme.signal)).label("Unflag")
    } else {
        IconButton::new(&icons::FLAG).label("Flag")
    };
    let flag = button
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Mini)
        .on_press(move |host: &mut H, tx: &mut Tx| host.act(id, RowAct::ToggleFlag, tx))
        .build(k)
        .focusable(false)
        .key(format!("message-{}-flag", id.0));
    if gist.flagged { flag } else { on_hover(flag) }
}

/// Gmail's importance marker before the sender, where the account marks importance: filled while
/// the row is important, else showing while the pointer is on the row. A press turns it over.
pub(crate) fn importance<H: MessageListHost>(id: MessageId, important: bool, scheme: &Scheme) -> El {
    let k = &scheme.kit;
    let button = if important {
        IconButton::from_el(icon(&icons::IMPORTANT_FILLED, FLAG).color(k.c.icon_base)).label("Mark as Not Important")
    } else {
        IconButton::new(&icons::IMPORTANT).label("Mark as Important")
    };
    let marker = button
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Mini)
        .on_press(move |host: &mut H, tx: &mut Tx| host.act(id, RowAct::ToggleImportant, tx))
        .build(k)
        .focusable(false)
        .key(format!("message-{}-important", id.0));
    if important { marker } else { on_hover(marker) }
}

/// How large the flag's glyph is: as large as the paperclip beside it.
const FLAG: f32 = 12.0;

/// How wide the flag and the importance marker are: a mini control each.
pub(crate) const MARKER: f32 = 2.0 * space::SM;

/// The sender's `face`, `size` across, which a press checks the row by: a tick shows over it while
/// the pointer is on it, and in its place while the row is `checked`. Keyed `message-{id}-check`,
/// the face in it `message-{id}-face`.
pub(crate) fn face<H: MessageListHost>(id: MessageId, face: El, size: f32, checked: bool, k: &Kit) -> El {
    let c = &k.c;
    let disc = |fill, tick| {
        let tick = icon(&icons::CHECK, size * TICK).color(tick);
        el().size(size, size).radius(size / 2.0).fill(fill).center().child(tick)
    };
    let shown = if checked {
        el().child(disc(c.bg_accent, c.knob_on))
    } else {
        let over = disc(c.layer_02, c.icon_muted).border(1.0, c.border_base);
        el().hover_group_pointer().child(face.key(format!("message-{}-face", id.0))).child(on_hover(over.pin(
            Some(0.0),
            Some(0.0),
            None,
            None,
        )))
    };
    shown
        .size(size, size)
        .a11y_hidden()
        .on_press(move |host: &mut H| host.choose(Choice::Check(id)))
        .key(format!("message-{}-check", id.0))
}

/// How large the tick on a face is, of the face's size.
const TICK: f32 = 0.5;

/// Shown while the pointer is over its group, cutting on and off at once with the rest of hover.
fn on_hover(content: El) -> El {
    content.group_opacity(0.0, 1.0).motion_intent(MotionIntent::CUT)
}

#[cfg(test)]
mod tests;

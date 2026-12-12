//! Where the board stands. The host takes the board away while a message is read on the stage,
//! and when it shows again it is where the person left it, the card they pressed under the
//! pointer still. The board of another list starts at its top.

use std::cell::Cell;
use std::rc::Rc;

use rune::{El, ScrollPos, Tx};

use crate::{List, MessageListHost};

/// How far down a board was last scrolled, and which list it showed.
#[derive(Clone, Default)]
pub(crate) struct Place(Rc<Cell<Option<(List, f32)>>>);

impl Place {
    /// How far down the board of `list` was left, where it was left scrolled at all.
    fn left(&self, list: List) -> Option<f32> {
        self.0.get().filter(|(of, down)| *of == list && *down > 0.0).map(|(_, down)| down)
    }
}

/// `scroller`, what scrolls the board of the list the host shows, keyed `key`: it keeps how far
/// down it is scrolled, and shown again after it was taken away, starts there.
pub(crate) fn keeping_place<H: MessageListHost>(host: &H, key: String, scroller: El) -> El {
    let state = host.message_list();
    let list = state.list(host.scope());
    // As the board was left: read before this one is laid out, at its top, and says so.
    let (place, left) = (state.board.clone(), state.board.left(list));
    scroller.on_scroll_offset(move |at: ScrollPos| place.0.set(Some((list, at.offset[1])))).on_mount(
        move |_: &mut H, tx: &mut Tx| match left {
            Some(down) => tx.scroll_to_instant(key.clone(), 0.0, down),
            None => tx.live_only(),
        },
    )
}

#[cfg(test)]
mod tests;

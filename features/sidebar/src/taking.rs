//! Mail let go on a mailbox. Messages the pointer carries from elsewhere in the window (a
//! [`Carried`], as a drag out of the message list is) are filed in the mailbox whose row they are
//! let go on, as its part in the account has it ([`SidebarHost::file`]). Only a row that would
//! file some of them anew takes them ([`SidebarHost::takes`]), and it says so while they are held
//! over it, as a tab of the Inbox does; the rest stay as they are, and letting go there does
//! nothing.

use ore_core::{Carried, MailboxId};
use rune::{DragPayload, El, PayloadHover, PointerEvent, Tx};
use rune_kit::Kit;

use crate::SidebarHost;

/// `row`, of `mailbox`, taking mail let go on it; `held` while mail it takes is over it.
pub(crate) fn target<H: SidebarHost>(row: El, mailbox: MailboxId, held: bool, k: &Kit) -> El {
    let row = row
        .accepts_payload(move |host: &H, payload: &DragPayload| {
            payload.downcast_ref::<Carried>().is_some_and(|carried| host.takes(carried, mailbox))
        })
        .on_payload_hover(move |host: &mut H, hover: &PayloadHover, _: &mut Tx| {
            let arrangement = host.arrangement_mut();
            if hover.over() {
                arrangement.hold_over(mailbox);
            } else {
                arrangement.leave(mailbox);
            }
        })
        .on_payload_drop_as(move |host: &mut H, carried: &Carried, _: PointerEvent, _: &mut Tx| {
            host.arrangement_mut().leave(mailbox);
            host.file(carried, mailbox);
        });
    if held { row.fill(k.alpha(k.c.bg_accent, 0.12)).border(1.0, k.c.border_focus) } else { row }
}

#[cfg(test)]
mod tests;

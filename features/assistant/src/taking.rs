//! Mail let go on the panel. Messages the pointer carries from elsewhere in the window (a
//! [`Carried`], as a drag out of the message list is) join what the chat reads when they are let
//! go on the panel, as Add to Assistant adds them: one message brings its conversation, several
//! come as they are. While they are held over the panel, it says so.

use ore_core::Carried;
use ore_ui::{icons, widgets};
use rune::{El, PayloadHover, PointerEvent, Tx};
use rune_kit::Kit;

use crate::{AssistantHost, add};

/// The key of what the panel says while mail is held over it.
pub(crate) const HELD: &str = "assistant-taking";

/// `pane`, the panel, taking mail let go on it.
pub(crate) fn target<H: AssistantHost>(host: &H, pane: El, k: &Kit) -> El {
    let pane = pane
        .on_payload_hover(|host: &mut H, hover: &PayloadHover, _: &mut Tx| host.panel_mut().taking = hover.over())
        .on_payload_drop_as(|host: &mut H, carried: &Carried, _: PointerEvent, _: &mut Tx| add(host, &carried.0));
    if host.panel().taking {
        pane.child(widgets::drop_target(k, &icons::SPARKLES, "Drop to Add to Chat").key(HELD))
    } else {
        pane
    }
}

#[cfg(test)]
mod tests;

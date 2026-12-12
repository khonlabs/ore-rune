//! The views across every account as places on the window's dock: a round button each, in the
//! order the person dragged the sidebar's into, in ink while the window shows its mail. All
//! Inboxes counts its unread mail and Flagged its flagged mail, as their rows in the sidebar do.
//! An account's own mailboxes stay in the sidebar, which the host calls up beside the dock.

use ore_core::Scope;
use ore_ui::{Scheme, widgets};
use rune::El;

use crate::SidebarHost;
use crate::arrangement::View;

/// The places, first to last. `shown` while the window shows mail: the place of the open scope
/// is then the one in ink.
pub fn places<H: SidebarHost>(host: &H, scheme: &Scheme, shown: bool) -> Vec<El> {
    let (store, arrangement) = (host.store(), host.arrangement());
    let open = host.selected_scope();
    let place = |view: View| {
        let scope = view.scope();
        let count = match view {
            View::AllInboxes => store.unread_count(scope),
            View::Flagged => arrangement.flagged(store),
            View::AllSent | View::AllMail => 0,
        };
        let title = store.title(scope);
        // The count at its corner is for the eye; its name carries it for assistive technology.
        let name = if count == 0 { title.to_owned() } else { format!("{title}, {count}") };
        let button = widgets::place(view.icon(), title, shown && open == scope)
            .label(name)
            .on_press(move |host: &mut H, tx: &mut rune::Tx| host.select_scope(scope, tx))
            .build(&scheme.kit)
            .key(place_key(scope));
        widgets::counted(&scheme.kit, scheme.signal, button, count).key(format!("{}-counted", place_key(scope)))
    };
    arrangement.shown(store).into_iter().map(place).collect()
}

/// Whether a place on the dock stands for `scope`: a view across accounts. An account's own
/// mailbox is found in the sidebar.
pub fn has_place(scope: Scope) -> bool {
    !matches!(scope, Scope::Mailbox(_))
}

/// Builds the key the dock gives `scope`'s place.
pub fn place_key(scope: Scope) -> String {
    format!("place-{}", crate::row_key(scope))
}

#[cfg(test)]
mod tests;

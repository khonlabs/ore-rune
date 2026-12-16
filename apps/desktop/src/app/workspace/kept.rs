//! The window's tabs as they are kept from one run to the next: the panes in each, how they
//! share the width, and where in the mail the person was. Kept as Ore closes, as the rest of how
//! the window is laid out is.

use ore_core::{MailboxId, MessageId, Scope, Selection};
use ore_feature_workspace::{KeptPane, KeptTab, Place, Shows, Stand, Workspace};
use serde::{Deserialize, Serialize};

/// What is written of the window's tabs, in a shape that reads back without Ore's types.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct KeptWorkspace {
    tabs: Vec<TabKept>,
    /// Which of them showed.
    shown: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct TabKept {
    panes: Vec<PaneKept>,
    /// By [`scope_name`].
    scope: String,
    /// The message open.
    open: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct PaneKept {
    /// By [`pane_name`].
    shows: String,
    share: f32,
    minimized: bool,
}

impl KeptWorkspace {
    /// `workspace` as it stands, the mail of the tab that shows at `place`.
    pub(crate) fn of(workspace: &Workspace, place: &Place) -> Self {
        let shown = workspace.shown_at();
        let tabs = workspace.tabs().iter().enumerate().map(|(at, tab)| {
            let place = if at == shown { place } else { tab.left() };
            let panes = tab.panes().iter().map(|pane| PaneKept {
                shows: pane_name(pane.shows).to_owned(),
                share: pane.share,
                minimized: pane.stand == Stand::Minimized,
            });
            TabKept {
                panes: panes.collect(),
                scope: scope_name(place.scope),
                open: place.selection.open().map(|message| message.0),
            }
        });
        Self { tabs: tabs.collect(), shown }
    }

    /// The tabs as they were kept, each pane Ore no longer knows left out.
    pub(crate) fn restored(self) -> Workspace {
        let tabs = self.tabs.into_iter().map(|tab| {
            let panes = tab.panes.into_iter().filter_map(|pane| {
                let stand = if pane.minimized { Stand::Minimized } else { Stand::Open };
                Some(KeptPane { shows: pane_named(&pane.shows)?, share: pane.share, stand })
            });
            let selection = tab.open.map_or(Selection::None, |message| Selection::One(MessageId(message)));
            let scope = scope_named(&tab.scope).unwrap_or(Scope::AllInboxes);
            KeptTab { panes: panes.collect(), place: Place { scope, search: String::new(), selection } }
        });
        Workspace::restored(tabs.collect(), self.shown)
    }
}

/// The names panes are kept by.
const PANES: [(&str, Shows); 4] =
    [("list", Shows::List), ("page", Shows::Page), ("chat", Shows::Chat), ("calendar", Shows::Calendar)];

fn pane_name(shows: Shows) -> &'static str {
    PANES.iter().find(|(_, each)| *each == shows).map(|(name, _)| *name).unwrap_or_default()
}

fn pane_named(name: &str) -> Option<Shows> {
    PANES.iter().find(|(each, _)| *each == name).map(|&(_, shows)| shows)
}

/// The names scopes are kept by, but for a mailbox's, which is its number after [`MAILBOX`].
const SCOPES: [(&str, Scope); 5] = [
    ("all-inboxes", Scope::AllInboxes),
    ("flagged", Scope::Flagged),
    ("snoozed", Scope::Snoozed),
    ("all-sent", Scope::AllSent),
    ("all-mail", Scope::AllMail),
];
const MAILBOX: &str = "mailbox:";

fn scope_name(scope: Scope) -> String {
    match scope {
        Scope::Mailbox(mailbox) => format!("{MAILBOX}{}", mailbox.0),
        _ => SCOPES.iter().find(|(_, each)| *each == scope).map(|(name, _)| *name).unwrap_or_default().to_owned(),
    }
}

fn scope_named(name: &str) -> Option<Scope> {
    if let Some(number) = name.strip_prefix(MAILBOX) {
        return number.parse().ok().map(|number| Scope::Mailbox(MailboxId(number)));
    }
    SCOPES.iter().find(|(each, _)| *each == name).map(|&(_, scope)| scope)
}

#[cfg(test)]
mod tests;

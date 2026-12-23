//! The window's tabs as they are kept from one run to the next: the panes in each, how they
//! share the width, and where in the mail the person was. Kept as Ore closes, as the rest of how
//! the window is laid out is.

use ore_core::{MailboxId, MessageId, OpenConversation, Scope, Selection};
use ore_feature_workspace::{KeptPane, KeptTab, Place, Shows, Stand, Workspace};
use rune::prefs::{FromPrefsValue, ToPrefsValue};
use rune::rune_json::Value;

use crate::app::prefs::record::{field, object, optional};

/// What is written of the window's tabs, in a shape that reads back without Ore's types.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct KeptWorkspace {
    tabs: Vec<TabKept>,
    /// Which of them showed.
    shown: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct TabKept {
    panes: Vec<PaneKept>,
    /// By [`scope_name`].
    scope: String,
    /// The message open.
    open: Option<u64>,
    /// The messages of its conversation the person has seen, each with whether it was new to them,
    /// so that what comes before the next run is met as new.
    met: Vec<MetKept>,
}

#[derive(Clone, Debug, PartialEq)]
struct MetKept {
    message: u64,
    new: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct PaneKept {
    /// By [`pane_name`].
    shows: String,
    share: f32,
    minimized: bool,
}

impl ToPrefsValue for KeptWorkspace {
    fn to_prefs_value(&self) -> Result<Value, String> {
        object([("tabs", &self.tabs), ("shown", &self.shown)])
    }
}

impl FromPrefsValue for KeptWorkspace {
    fn from_prefs_value(value: &Value) -> Option<Self> {
        Some(Self { tabs: field(value, "tabs")?, shown: field(value, "shown")? })
    }
}

impl ToPrefsValue for TabKept {
    fn to_prefs_value(&self) -> Result<Value, String> {
        object([("panes", &self.panes), ("scope", &self.scope), ("open", &self.open), ("met", &self.met)])
    }
}

impl FromPrefsValue for TabKept {
    fn from_prefs_value(value: &Value) -> Option<Self> {
        Some(Self {
            panes: field(value, "panes")?,
            scope: field(value, "scope")?,
            open: optional(value, "open"),
            // A run that kept none leaves it to be met as it is found.
            met: optional(value, "met").unwrap_or_default(),
        })
    }
}

impl ToPrefsValue for MetKept {
    fn to_prefs_value(&self) -> Result<Value, String> {
        object([("message", &self.message), ("new", &self.new)])
    }
}

impl FromPrefsValue for MetKept {
    fn from_prefs_value(value: &Value) -> Option<Self> {
        Some(Self { message: field(value, "message")?, new: field(value, "new")? })
    }
}

impl ToPrefsValue for PaneKept {
    fn to_prefs_value(&self) -> Result<Value, String> {
        object([("shows", &self.shows), ("share", &self.share), ("minimized", &self.minimized)])
    }
}

impl FromPrefsValue for PaneKept {
    fn from_prefs_value(value: &Value) -> Option<Self> {
        Some(Self {
            shows: field(value, "shows")?,
            share: field(value, "share")?,
            minimized: field(value, "minimized")?,
        })
    }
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
                met: place.conversation.met().map(|(message, new)| MetKept { message: message.0, new }).collect(),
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
            let conversation = OpenConversation::taken_up(tab.met.iter().map(|met| (MessageId(met.message), met.new)));
            let place = Place { scope, search: String::new(), selection, conversation };
            KeptTab { panes: panes.collect(), place }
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

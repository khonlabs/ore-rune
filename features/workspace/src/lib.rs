//! Workspaces: the tabs across the top of the window, each a row of panes side by side, as a
//! browser has its pages. A pane shows one thing the app has: the message list, the message open,
//! the assistant's chat, the calendar ([`Shows`]). The person opens what goes together, shares the
//! width between the panes, carries one past another by its grip, minimizes those in the way, and
//! has another row for something else in the next tab.
//!
//! Each tab has its own place in the mail, kept while another shows ([`Place`]). In a window without
//! room for every pane, those used last show and the rest wait in the top bar ([`Fit`]).
//!
//! The person can work without tabs: the host then draws no strip and keeps one tab
//! ([`Workspace::close_others`]). The strip's context menu shows them where they turn tabs off, and
//! so where to turn them back on ([`WorkspaceHost::show_tabs_setting`]).
//!
//! The workspace knows what each pane shows, never how: the app draws what is in it
//! ([`WorkspaceHost::body`]).

#![forbid(unsafe_code)]

mod add;
mod fit;
mod frame;
mod model;
mod strip;

use ore_ui::Scheme;
use rune::{El, Tx};

pub use add::{Addition, away, button};
pub use fit::Fit;
pub use frame::panes;
pub use model::{KeptPane, KeptTab, Pane, PaneId, Place, Shows, Stand, Tab, TabId, Workspace};
pub use strip::strip;

/// What the workspace needs from the app that embeds it.
pub trait WorkspaceHost: 'static {
    fn workspace(&self) -> &Workspace;
    fn workspace_mut(&mut self) -> &mut Workspace;
    /// What a pane of `shows` is called and marked by.
    fn face(&self, shows: Shows, scheme: &Scheme) -> Face;
    /// What `tab` is called and marked by: what the person reads or does in it.
    fn tab_face(&self, tab: &Tab, scheme: &Scheme) -> Face;
    /// What a pane of `shows` puts in the bar over it, its menus in `layer`.
    fn tools(&self, shows: Shows, scheme: &Scheme, layer: &mut Vec<El>) -> Option<El>;
    /// What a pane of `shows` shows, filling it, its menus in `layer`.
    fn body(&self, shows: Shows, scheme: &Scheme, layer: &mut Vec<El>) -> El;
    /// Opens another tab, on the mail.
    fn new_tab(&mut self);
    fn show_tab(&mut self, tab: TabId);
    fn close_tab(&mut self, tab: TabId);
    /// Shows the person the setting that turns the tabs off, for them to turn them off there and
    /// know where to turn them back on. `tx` is the window's.
    fn show_tabs_setting(&mut self, tx: &mut Tx);
    /// Opens a pane of `shows` in the tab that shows, beside its others.
    fn open_pane(&mut self, shows: Shows);
    /// Closes the pane of `shows` and what it holds.
    fn close_pane(&mut self, shows: Shows);
}

/// What something goes by in the window's bars.
pub struct Face {
    pub title: String,
    /// What stands before its title, 16 points across: a glyph, or the face of who wrote.
    pub mark: El,
    /// What the bar over its pane says after its title, quieter: how much there is of it.
    pub detail: Option<String>,
    /// Whether the bar over its pane says its title: not for what heads its own content with it.
    pub named: bool,
}

#[cfg(test)]
mod tests;

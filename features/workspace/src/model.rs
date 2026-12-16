//! The tabs a window has open and the panes in each. A tab is never empty: it starts as home, and
//! when its last pane closes it is home again.

use ore_core::{MessageId, NoteId, Scope, Selection};
use ore_ui::panes::Carry;
use rune_kit::shell::TabDragState;

use crate::trail::{Trail, Visit, Way};

/// One tab, for as long as it is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TabId(u64);

/// One pane, for as long as it is open, in whichever place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PaneId(u64);

impl TabId {
    /// The name its tab goes by in the strip.
    pub(crate) fn name(self) -> String {
        self.0.to_string()
    }
}

impl PaneId {
    /// The key of the pane's element `part`.
    pub fn key(self, part: &str) -> String {
        format!("pane-{}-{part}", self.0)
    }
}

/// What a pane shows. A tab has one of each at most, but for notes and drafts, which are each
/// their own and open in one tab at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shows {
    /// The messages of the scope chosen in the sidebar.
    List,
    /// The message open, or home while none is.
    Page,
    /// The assistant's chat about the mail in the tab.
    Chat,
    /// The scope at a glance.
    Glance,
    Calendar,
    /// What the assistant proposes to do with the mail in the list.
    Autopilot,
    Note(NoteId),
    /// The message being written in this composer, by its number.
    Draft(u64),
}

impl Shows {
    /// The narrowest a pane of it gets beside others, in points.
    pub fn least(self) -> f32 {
        match self {
            Self::List | Self::Note(_) => 280.0,
            Self::Chat | Self::Autopilot => 320.0,
            Self::Page | Self::Glance => 360.0,
            Self::Draft(_) => 400.0,
            Self::Calendar => 560.0,
        }
    }

    /// What share of the width a pane of it opens with, against the others'.
    fn weight(self) -> f32 {
        match self {
            Self::List | Self::Chat | Self::Note(_) | Self::Autopilot => 2.0,
            Self::Page | Self::Glance | Self::Draft(_) => 3.0,
            Self::Calendar => 5.0,
        }
    }

    /// Where a pane of it opens among the others: the list first, the page after it, the rest as
    /// they are opened.
    fn rank(self) -> u8 {
        match self {
            Self::List => 0,
            Self::Page => 1,
            _ => 2,
        }
    }
}

/// Whether a pane is among those side by side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stand {
    #[default]
    Open,
    /// The person put it away, to call back from the top bar.
    Minimized,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pane {
    pub id: PaneId,
    pub shows: Shows,
    /// Its share of the width, against the others'.
    pub share: f32,
    pub stand: Stand,
    /// When the person last used it, against the tab's other panes: the higher, the later.
    pub(crate) used: u64,
    /// Whether it came beside the others while the tab showed, rather than with the tab.
    pub(crate) joined: bool,
}

/// Where the person is in a tab's mail: what its list shows, what they search it for, and what is
/// chosen in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub scope: Scope,
    /// As they typed it; empty while they search for nothing.
    pub search: String,
    pub selection: Selection,
}

impl Default for Place {
    fn default() -> Self {
        Self { scope: Scope::AllInboxes, search: String::new(), selection: Selection::None }
    }
}

/// A row of panes, and the mail they are about.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: TabId,
    /// In the order they lie.
    panes: Vec<Pane>,
    /// Where the person left its mail: the host has where they are while the tab shows.
    left: Place,
    trail: Trail,
}

impl Tab {
    pub fn panes(&self) -> &[Pane] {
        &self.panes
    }

    pub fn pane(&self, id: PaneId) -> Option<&Pane> {
        self.panes.iter().find(|pane| pane.id == id)
    }

    /// The pane that shows `shows`, if one does, minimized or not.
    pub fn pane_showing(&self, shows: Shows) -> Option<PaneId> {
        self.panes.iter().find(|pane| pane.shows == shows).map(|pane| pane.id)
    }

    /// The open pane the person used last: what the window's keys and menus act on.
    pub fn focused(&self) -> Option<&Pane> {
        self.panes.iter().filter(|pane| pane.stand == Stand::Open).max_by_key(|pane| pane.used)
    }

    /// Where the person left its mail, for a tab that doesn't show.
    pub fn left(&self) -> &Place {
        &self.left
    }

    /// Whether `shows` is among its open panes.
    pub fn has_open(&self, shows: Shows) -> bool {
        self.panes.iter().any(|pane| pane.shows == shows && pane.stand == Stand::Open)
    }

    fn use_pane(&mut self, id: PaneId) {
        let latest = self.panes.iter().map(|pane| pane.used).max().unwrap_or(0);
        if let Some(pane) = self.panes.iter_mut().find(|pane| pane.id == id) {
            pane.joined |= pane.stand == Stand::Minimized;
            pane.stand = Stand::Open;
            pane.used = latest + 1;
        }
    }
}

/// The tabs a window has open, one of which shows.
#[derive(Debug)]
pub struct Workspace {
    /// In the order of the strip; never empty.
    tabs: Vec<Tab>,
    shown: TabId,
    made: u64,
    /// The pane the pointer carries past its neighbours.
    pub(crate) carry: Carry,
    /// The tab the pointer carries along the strip.
    pub(crate) dragging: TabDragState,
    /// Whether the menu of what is added to a tab is open.
    pub(crate) adding: bool,
}

impl Default for Workspace {
    /// One tab: the list beside the page.
    fn default() -> Self {
        let mut workspace = Self::empty();
        workspace.add_tab(&[Shows::List, Shows::Page], Place::default());
        workspace
    }
}

impl Workspace {
    pub fn tabs(&self) -> &[Tab] {
        &self.tabs
    }

    /// The tab that shows.
    pub fn tab(&self) -> &Tab {
        &self.tabs[self.at()]
    }

    fn at(&self) -> usize {
        // It is set only to a tab there is, and a tab that closes hands it on.
        self.tabs.iter().position(|tab| tab.id == self.shown).unwrap_or(0)
    }

    fn tab_mut(&mut self) -> &mut Tab {
        let at = self.at();
        &mut self.tabs[at]
    }

    /// No tabs yet, for the first to be added.
    fn empty() -> Self {
        Self {
            tabs: Vec::new(),
            shown: TabId(0),
            made: 0,
            carry: Carry::default(),
            dragging: TabDragState::default(),
            adding: false,
        }
    }

    fn number(&mut self) -> u64 {
        self.made += 1;
        self.made
    }

    /// Adds a tab of `shows` at `place` after the one that shows, and shows it.
    fn add_tab(&mut self, shows: &[Shows], place: Place) -> TabId {
        let id = TabId(self.number());
        let at = if self.tabs.is_empty() { 0 } else { self.at() + 1 };
        self.tabs.insert(at, Tab { id, panes: Vec::new(), left: place, trail: Trail::default() });
        self.shown = id;
        for &shows in shows {
            self.open(shows);
        }
        self.show(id);
        id
    }

    /// Shows tab `id`, its panes with it.
    fn show(&mut self, id: TabId) {
        self.shown = id;
        self.tab_mut().panes.iter_mut().for_each(|pane| pane.joined = false);
    }

    /// Opens a tab of `shows`, home where that is none, after the one that shows, which the person
    /// leaves at `leaving`. The new tab's mail is at `place`.
    pub fn open_tab(&mut self, shows: &[Shows], place: Place, leaving: Place) -> TabId {
        self.tab_mut().left = leaving;
        self.add_tab(if shows.is_empty() { &[Shows::Page] } else { shows }, place)
    }

    /// Shows tab `id`, leaving the one that shows at `leaving`: where the person left the mail of
    /// the one that shows now. None when it shows already, or is gone.
    pub fn show_tab(&mut self, id: TabId, leaving: Place) -> Option<Place> {
        if id == self.shown || !self.tabs.iter().any(|tab| tab.id == id) {
            return None;
        }
        self.tab_mut().left = leaving;
        self.show(id);
        Some(self.tab().left.clone())
    }

    /// The tab `by` places along the strip from the one that shows, round from either end to the
    /// other.
    pub fn neighbour(&self, by: isize) -> TabId {
        let count = self.tabs.len().cast_signed();
        let at = (self.at().cast_signed() + by).rem_euclid(count);
        self.tabs[at.cast_unsigned()].id
    }

    /// Lets go of what was chosen in each tab that doesn't show where any of it is `gone`.
    pub fn let_go(&mut self, gone: impl Fn(MessageId) -> bool) {
        for tab in &mut self.tabs {
            if tab.left.selection.messages().any(&gone) {
                tab.left.selection = Selection::None;
            }
        }
    }

    /// Closes tab `id` and gives it back, with where the person left the mail of the tab that
    /// shows in its place, where it was the one that did: the one after it, else before. The last
    /// tab is home again instead.
    pub fn close_tab(&mut self, id: TabId) -> Option<(Tab, Option<Place>)> {
        let at = self.tabs.iter().position(|tab| tab.id == id)?;
        let showed = id == self.shown;
        let closed = self.tabs.remove(at);
        if self.tabs.is_empty() {
            self.add_tab(&[Shows::Page], Place::default());
        } else if showed {
            self.show(self.tabs[at.min(self.tabs.len() - 1)].id);
        }
        Some((closed, showed.then(|| self.tab().left.clone())))
    }

    /// Moves the tab at `from` in the strip to `to`.
    pub fn move_tab(&mut self, from: usize, to: usize) {
        if from < self.tabs.len() && to < self.tabs.len() {
            let tab = self.tabs.remove(from);
            self.tabs.insert(to, tab);
        }
    }

    /// The tab that has `shows` in a pane.
    pub fn tab_showing(&self, shows: Shows) -> Option<TabId> {
        self.tabs.iter().find(|tab| tab.pane_showing(shows).is_some()).map(|tab| tab.id)
    }

    /// Shows `shows` in the tab that shows, for the person to use: in the pane it has there, back
    /// among the others if it was minimized, or in a new one beside them.
    pub fn open(&mut self, shows: Shows) -> PaneId {
        if let Some(id) = self.tab().pane_showing(shows) {
            self.use_pane(id);
            return id;
        }
        let id = PaneId(self.number());
        let tab = self.tab_mut();
        let at = tab.panes.iter().position(|pane| pane.shows.rank() > shows.rank()).unwrap_or(tab.panes.len());
        let share = tab.opening_share(shows);
        tab.panes.insert(at, Pane { id, shows, share, stand: Stand::Open, used: 0, joined: true });
        tab.use_pane(id);
        id
    }

    /// Has pane `id` show `shows` instead, for the person to use: home turning into what they
    /// began there. Where another pane of the tab shows it already, that one is used, and `id`
    /// stays as it is.
    pub fn turn(&mut self, id: PaneId, shows: Shows) -> PaneId {
        if self.tab().pane_showing(shows).is_some() {
            return self.open(shows);
        }
        if let Some(pane) = self.tab_mut().panes.iter_mut().find(|pane| pane.id == id) {
            pane.shows = shows;
        }
        self.use_pane(id);
        id
    }

    /// The person used pane `id` of the tab that shows, which opens it where it was minimized.
    pub fn use_pane(&mut self, id: PaneId) {
        self.tab_mut().use_pane(id);
    }

    /// Puts pane `id` of the tab that shows away. The last one open stays: a tab shows something.
    pub fn minimize(&mut self, id: PaneId) {
        let tab = self.tab_mut();
        if tab.panes.iter().filter(|pane| pane.stand == Stand::Open).count() > 1
            && let Some(pane) = tab.panes.iter_mut().find(|pane| pane.id == id)
        {
            pane.stand = Stand::Minimized;
        }
    }

    /// Closes the pane that shows `shows`: in the tab that shows, where it has one, else in
    /// whichever tab it is. A tab whose last pane it was is home again; one left with none open has
    /// the one used last open.
    pub fn close(&mut self, shows: Shows) {
        for at in std::iter::once(self.shown_at()).chain(0..self.tabs.len()) {
            let Some(id) = self.tabs[at].pane_showing(shows) else { continue };
            self.tabs[at].panes.retain(|pane| pane.id != id);
            if self.tabs[at].panes.is_empty() {
                let id = PaneId(self.number());
                let share = Shows::Page.weight();
                self.tabs[at].panes.push(Pane {
                    id,
                    shows: Shows::Page,
                    share,
                    stand: Stand::Open,
                    used: 1,
                    joined: false,
                });
            }
            let tab = &mut self.tabs[at];
            if tab.focused().is_none()
                && let Some(last) = tab.panes.iter().max_by_key(|pane| pane.used).map(|pane| pane.id)
            {
                tab.use_pane(last);
            }
            return;
        }
    }

    /// Moves pane `moved` of the tab that shows to where `to` lies, those between stepping aside.
    pub fn move_pane(&mut self, moved: PaneId, to: PaneId) {
        let panes = &mut self.tab_mut().panes;
        let place = |id| panes.iter().position(|pane| pane.id == id);
        if let (Some(from), Some(to)) = (place(moved), place(to)) {
            let pane = panes.remove(from);
            panes.insert(to, pane);
        }
    }

    /// Shares the width the panes called by `shares` have between them as it says, against the
    /// rest of the tab's.
    pub fn share(&mut self, shares: &[(PaneId, f32)]) {
        let panes = &mut self.tab_mut().panes;
        let among = |pane: &Pane| shares.iter().any(|(id, _)| *id == pane.id);
        let whole: f32 = panes.iter().filter(|pane| among(pane)).map(|pane| pane.share).sum();
        for pane in panes {
            if let Some((_, share)) = shares.iter().find(|(id, _)| *id == pane.id) {
                pane.share = share * whole;
            }
        }
    }

    /// The person is at `visit` in the mail of the tab that shows.
    pub fn follow(&mut self, visit: Visit) {
        self.tab_mut().trail.follow(visit);
    }

    /// Whether the tab that shows has somewhere to go `way`.
    pub fn can_go(&self, way: Way) -> bool {
        self.tab().trail.can_go(way)
    }

    /// Goes one place `way` along the trail of the tab that shows: where to, if there is one.
    pub fn go(&mut self, way: Way) -> Option<Visit> {
        self.tab_mut().trail.go(way)
    }

    /// The tabs as they were kept, the one at `shown` showing: one of nothing is home. None to
    /// restore leaves the window as it first opens.
    pub fn restored(kept: Vec<KeptTab>, shown: usize) -> Self {
        if kept.is_empty() {
            return Self::default();
        }
        let mut workspace = Self::empty();
        let mut ids = Vec::new();
        for KeptTab { panes, place } in kept {
            let shows: Vec<Shows> = panes.iter().map(|pane| pane.shows).collect();
            ids.push(workspace.add_tab(if shows.is_empty() { &[Shows::Page] } else { &shows }, place));
            let tab = workspace.tab_mut();
            for kept in &panes {
                if let Some(pane) = tab.panes.iter_mut().find(|pane| pane.shows == kept.shows) {
                    if kept.share.is_finite() && kept.share > 0.0 {
                        pane.share = kept.share;
                    }
                    pane.stand = kept.stand;
                }
            }
            // They were kept in the order they lay, which the person may have changed.
            tab.panes.sort_by_key(|pane| shows.iter().position(|shows| *shows == pane.shows));
            if tab.focused().is_none() {
                let first = tab.panes[0].id;
                tab.use_pane(first);
            }
        }
        workspace.show(ids[shown.min(ids.len() - 1)]);
        workspace
    }

    /// Where the tab that shows is in the strip.
    pub fn shown_at(&self) -> usize {
        self.at()
    }
}

impl Tab {
    /// The share a pane of `shows` opens with, beside the tab's panes as they share the width now.
    fn opening_share(&self, shows: Shows) -> f32 {
        let (weight, share) =
            self.panes.iter().fold((0.0, 0.0), |(w, s), pane| (w + pane.shows.weight(), s + pane.share));
        if weight > 0.0 { shows.weight() * share / weight } else { shows.weight() }
    }
}

/// A tab as it is kept from one run to the next.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeptTab {
    /// In the order they lay.
    pub panes: Vec<KeptPane>,
    pub place: Place,
}

/// A pane as it is kept from one run to the next.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeptPane {
    pub shows: Shows,
    pub share: f32,
    pub stand: Stand,
}

#[cfg(test)]
mod tests;

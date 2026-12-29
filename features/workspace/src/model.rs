//! The tabs a window has open and the panes in each. A tab always shows something: it opens on the
//! mail's list, and when its last pane closes it is on that again. So does a window always have a tab:
//! the only one, closed, is on the list again.
//!
//! The page has something to show only while a message is chosen, so it comes and goes with what is
//! ([`Workspace::follow`]): with none, its pane is [`Stand::Idle`] and the list lies over its place
//! as well. It comes back where it lay and as wide as it was, and nothing but the list moves for it.

use ore_core::{MessageId, OpenConversation, Scope, Selection};
use ore_ui::panes::Carry;
use rune::PointerPress;
use rune_kit::shell::TabDragState;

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

/// What a pane shows. A tab has one of each at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shows {
    /// The messages of the scope chosen in the sidebar.
    List,
    /// The message open, or the several chosen. There is none while nothing is.
    Page,
    /// The assistant's chat about the mail in the tab.
    Chat,
    Calendar,
}

impl Shows {
    /// The narrowest a pane of it gets beside others, in points.
    pub fn least(self) -> f32 {
        match self {
            Self::List => 280.0,
            Self::Chat => 320.0,
            Self::Page => 360.0,
            Self::Calendar => 560.0,
        }
    }

    /// What share of the width a pane of it opens with, against the others'.
    fn weight(self) -> f32 {
        match self {
            Self::List | Self::Chat => 2.0,
            Self::Page => 3.0,
            Self::Calendar => 5.0,
        }
    }

    /// Where a pane of it opens among the others: the list first, the page after it, the rest as
    /// they are opened.
    fn rank(self) -> u8 {
        match self {
            Self::List => 0,
            Self::Page => 1,
            Self::Chat | Self::Calendar => 2,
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
    /// It has nothing to show, and is nowhere in the window until it does: the page, while nothing is
    /// chosen.
    Idle,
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

impl Pane {
    /// Whether it takes its width from what `other` spans: its own, and the idle page's from the
    /// list's.
    fn lies_within(&self, other: &Pane) -> bool {
        self.id == other.id || (self.stand == Stand::Idle && other.shows == Shows::List)
    }
}

/// Where the person is in a tab's mail: what its list shows, what they search it for, and what is
/// chosen in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub scope: Scope,
    /// As they typed it; empty while they search for nothing.
    pub search: String,
    pub selection: Selection,
    /// What they know of the conversation open there.
    pub conversation: OpenConversation,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            scope: Scope::AllInboxes,
            search: String::new(),
            selection: Selection::None,
            conversation: OpenConversation::Unmet,
        }
    }
}

/// A row of panes, and the mail they are about.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub id: TabId,
    /// In the order they lie, the idle page among them.
    panes: Vec<Pane>,
    /// Where the person left its mail: the host has where they are while the tab shows.
    left: Place,
}

impl Tab {
    /// Its panes in the order they lie, open or minimized.
    pub fn panes(&self) -> impl Iterator<Item = &Pane> {
        self.panes.iter().filter(|pane| pane.stand != Stand::Idle)
    }

    pub fn pane(&self, id: PaneId) -> Option<&Pane> {
        self.panes().find(|pane| pane.id == id)
    }

    /// The pane that shows `shows`, if one does, minimized or not.
    pub fn pane_showing(&self, shows: Shows) -> Option<PaneId> {
        self.panes().find(|pane| pane.shows == shows).map(|pane| pane.id)
    }

    /// The share of the width `pane` has as the tab stands: the list lies over the idle page's place
    /// as well.
    pub fn span(&self, pane: &Pane) -> f32 {
        self.panes.iter().filter(|other| other.lies_within(pane)).map(|other| other.share).sum()
    }

    /// The panes the window keeps room for: the open ones, and the page beside the list while it is
    /// idle too, so that what stands round them stays where it is as messages open and close.
    pub(crate) fn kept_room_for(&self) -> impl Iterator<Item = &Pane> {
        self.panes.iter().filter(|pane| match pane.stand {
            Stand::Open => true,
            Stand::Minimized => false,
            Stand::Idle => self.has_open(Shows::List),
        })
    }

    /// Its panes as they are kept from one run to the next.
    pub fn kept(&self) -> impl Iterator<Item = KeptPane> {
        self.panes.iter().map(|&Pane { shows, share, stand, .. }| KeptPane { shows, share, stand })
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

    fn of_mut(&mut self, shows: Shows) -> Option<&mut Pane> {
        self.panes.iter_mut().find(|pane| pane.shows == shows)
    }

    /// Has the page idle: nothing is chosen for it to show. The person is back in the list, which
    /// takes its place among the panes they used.
    fn idle_page(&mut self) {
        let Some(page) = self.of_mut(Shows::Page).filter(|page| page.stand != Stand::Idle) else { return };
        page.stand = Stand::Idle;
        let used = page.used;
        if let Some(list) = self.of_mut(Shows::List) {
            list.used = list.used.max(used);
        }
    }

    fn use_pane(&mut self, id: PaneId) {
        let latest = self.panes.iter().map(|pane| pane.used).max().unwrap_or(0);
        if let Some(pane) = self.panes.iter_mut().find(|pane| pane.id == id) {
            pane.joined |= pane.stand != Stand::Open;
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
    /// Whether the menu of the panes a tab can have beside its own is open.
    pub(crate) adding: bool,
    /// The strip's context menu, open where the person pressed.
    pub(crate) menu: Option<PointerPress>,
}

impl Default for Workspace {
    /// One tab, on the mail.
    fn default() -> Self {
        let mut workspace = Self::empty();
        workspace.add_tab(&[], Place::default());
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
            menu: None,
        }
    }

    fn number(&mut self) -> u64 {
        self.made += 1;
        self.made
    }

    /// Adds a tab of `shows`, the mail's list where that is none, at `place` after the one that shows, and
    /// shows it.
    fn add_tab(&mut self, shows: &[Shows], place: Place) -> TabId {
        let id = TabId(self.number());
        let at = if self.tabs.is_empty() { 0 } else { self.at() + 1 };
        self.tabs.insert(at, Tab { id, panes: Vec::new(), left: place });
        self.shown = id;
        for &shows in if shows.is_empty() { &[Shows::List] } else { shows } {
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

    /// Opens a tab of `shows`, the mail's list where that is none, after the one that shows, which the
    /// person leaves at `leaving`. The new tab's mail is at `place`.
    pub fn open_tab(&mut self, shows: &[Shows], place: Place, leaving: Place) -> TabId {
        self.tab_mut().left = leaving;
        self.add_tab(shows, place)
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

    /// Has each tab that doesn't show follow the messages that gave way to others: they are what was
    /// chosen and known in it, each as `now` calls it.
    pub fn rename_left(&mut self, now: impl Fn(MessageId) -> MessageId) {
        for Tab { left, .. } in &mut self.tabs {
            left.selection = left.selection.renamed(&now);
            left.conversation = left.conversation.renamed(&now);
        }
    }

    /// Lets go of what was chosen in each tab that doesn't show where any of it is `gone`.
    pub fn let_go(&mut self, gone: impl Fn(MessageId) -> bool) {
        for tab in &mut self.tabs {
            if tab.left.selection.messages().any(&gone) {
                tab.left.selection = Selection::None;
            }
            tab.left.conversation.forget(&gone);
        }
    }

    /// Closes tab `id`. Where it was the one that showed, the one after it shows in its place, else
    /// the one before: where the person left the mail of that one. The window keeps the only one,
    /// which starts over as a tab opens.
    pub fn close_tab(&mut self, id: TabId) -> Option<Place> {
        let at = self.tabs.iter().position(|tab| tab.id == id)?;
        if self.tabs.len() == 1 {
            self.start_over();
            return Some(Place::default());
        }
        self.tabs.remove(at);
        if id != self.shown {
            return None;
        }
        self.show(self.tabs[at.min(self.tabs.len() - 1)].id);
        Some(self.tab().left.clone())
    }

    /// Has the tab that shows be as a tab opens: on the mail's list alone. The next message chosen
    /// opens beside it as wide as the page was.
    fn start_over(&mut self) {
        self.tab_mut().panes.retain(|pane| matches!(pane.shows, Shows::List | Shows::Page));
        self.follow(&Selection::None);
    }

    /// Opens the strip's context menu at `at`, where the person pressed.
    pub fn open_menu(&mut self, at: PointerPress) {
        self.menu = Some(at);
    }

    /// Closes every tab but the one that shows: the window has that one alone.
    pub fn close_others(&mut self) {
        let tab = self.tabs.swap_remove(self.at());
        self.shown = tab.id;
        self.tabs = vec![tab];
        self.dragging = TabDragState::default();
        self.menu = None;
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
    /// among the others if it was away, or in a new one beside them. The list comes with the page
    /// beside it, idle until a message is chosen.
    pub fn open(&mut self, shows: Shows) -> PaneId {
        let id = self.pane_for(shows);
        if shows == Shows::List {
            self.pane_for(Shows::Page);
        }
        self.use_pane(id);
        id
    }

    /// The pane the tab that shows has for `shows`: a new one, idle where it usually lies, if it had
    /// none.
    fn pane_for(&mut self, shows: Shows) -> PaneId {
        if let Some(pane) = self.tab().panes.iter().find(|pane| pane.shows == shows) {
            return pane.id;
        }
        let id = PaneId(self.number());
        let tab = self.tab_mut();
        let at = tab.panes.iter().position(|pane| pane.shows.rank() > shows.rank()).unwrap_or(tab.panes.len());
        let share = tab.opening_share(shows);
        tab.panes.insert(at, Pane { id, shows, share, stand: Stand::Idle, used: 0, joined: true });
        id
    }

    /// Has the page of the tab that shows follow `selection`, what is chosen in its mail: there for
    /// as long as anything is, and idle while nothing is. The host says so as what is chosen changes,
    /// and as it takes up the mail of a tab.
    pub fn follow(&mut self, selection: &Selection) {
        if selection.is_empty() {
            self.tab_mut().idle_page();
            self.show_something();
        } else if self.tab().pane_showing(Shows::Page).is_none() {
            self.open(Shows::Page);
        }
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

    /// Closes the pane of the tab that shows that has `shows`.
    pub fn close(&mut self, shows: Shows) {
        self.tab_mut().panes.retain(|pane| pane.shows != shows);
        self.show_something();
    }

    /// Has the tab that shows show something once none of its panes is open: the one used last of
    /// those put away, and where there is none, the mail's list.
    fn show_something(&mut self) {
        let tab = self.tab();
        if tab.focused().is_some() {
            return;
        }
        match tab.panes().max_by_key(|pane| pane.used).map(|pane| pane.id) {
            Some(last) => self.use_pane(last),
            None => {
                self.open(Shows::List);
                self.show(self.shown);
            }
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
        let tab = self.tab_mut();
        let named = shares.iter().filter_map(|&(id, share)| Some((tab.pane(id)?.clone(), share)));
        let spans: Vec<(Pane, f32, f32)> = named.map(|(pane, share)| (pane.clone(), tab.span(&pane), share)).collect();
        let whole: f32 = spans.iter().map(|(_, span, _)| span).sum();
        for pane in &mut tab.panes {
            if let Some((_, span, share)) = spans.iter().find(|(other, ..)| pane.lies_within(other)) {
                pane.share = share * whole * (pane.share / span);
            }
        }
    }

    /// The tabs as they were kept, the one at `shown` showing: one of nothing is on the mail. None to
    /// restore leaves the window as it first opens.
    pub fn restored(kept: Vec<KeptTab>, shown: usize) -> Self {
        if kept.is_empty() {
            return Self::default();
        }
        let mut workspace = Self::empty();
        let mut ids = Vec::new();
        for KeptTab { panes, place } in kept {
            let shows: Vec<Shows> = panes.iter().map(|pane| pane.shows).collect();
            let selection = place.selection.clone();
            ids.push(workspace.add_tab(&shows, place));
            let tab = workspace.tab_mut();
            for kept in &panes {
                if let Some(pane) = tab.panes.iter_mut().find(|pane| pane.shows == kept.shows) {
                    if kept.share.is_finite() && kept.share > 0.0 {
                        pane.share = kept.share;
                    }
                    pane.stand = kept.stand;
                }
            }
            // They were kept in the order they lay, which the person may have changed; a page that
            // wasn't kept lies after the list it came with.
            let lay = |shows| panes.iter().position(|kept| kept.shows == shows);
            tab.panes.sort_by_key(|pane| lay(pane.shows).or_else(|| lay(Shows::List)));
            workspace.follow(&selection);
            workspace.show_something();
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

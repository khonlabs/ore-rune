//! Home in each tab of the window: what the person typed and added there is the tab's, and waits in
//! it while they are in another.

use std::collections::HashMap;

use ore_feature_home::Home;
use ore_feature_workspace::TabId;

/// The home of each tab the person began something in.
#[derive(Debug, Default)]
pub(crate) struct Homes {
    begun: HashMap<TabId, Home>,
    /// What a tab nothing was begun in has.
    blank: Home,
}

impl Homes {
    pub(crate) fn of(&self, tab: TabId) -> &Home {
        self.begun.get(&tab).unwrap_or(&self.blank)
    }

    pub(crate) fn of_mut(&mut self, tab: TabId) -> &mut Home {
        self.begun.entry(tab).or_default()
    }

    /// `tab` closed: what was begun in it goes too.
    pub(crate) fn closed(&mut self, tab: TabId) {
        self.begun.remove(&tab);
    }
}

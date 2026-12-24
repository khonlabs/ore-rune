//! Which of a tab's panes a window has room for side by side. The ones the person used last stay;
//! the rest are tucked away, a pill each in the top bar, as the ones they minimized are, until
//! there is room again or the person calls one back.

use crate::{Pane, PaneId, Shows, Stand, Tab};

/// A tab's panes as a window shows them, each in the order they lie.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fit {
    /// Side by side.
    pub shown: Vec<PaneId>,
    /// Away, minimized or for want of room.
    pub away: Vec<PaneId>,
    /// Whether the one that shows is a page of its own, lying on the window itself as a browser's
    /// does. The list never is: a message opens beside it, and it stands as it will then.
    pub alone: bool,
}

impl Fit {
    /// How `tab`'s panes fit `width` points, `seam` points between every two: the one used last
    /// always shows, and each used before it while it fits beside those after it at their least.
    pub fn of(tab: &Tab, width: f32, seam: f32) -> Self {
        let mut by_use: Vec<&Pane> = tab.panes().filter(|pane| pane.stand == Stand::Open).collect();
        by_use.sort_by_key(|pane| std::cmp::Reverse(pane.used));
        let mut taken = 0.0;
        let mut shown = Vec::new();
        for pane in by_use {
            let needs = pane.shows.least() + if shown.is_empty() { 0.0 } else { seam };
            if !shown.is_empty() && taken + needs > width {
                break;
            }
            taken += needs;
            shown.push(pane.id);
        }
        let (shown, away): (Vec<PaneId>, Vec<PaneId>) =
            tab.panes().map(|pane| pane.id).partition(|id| shown.contains(id));
        let alone = matches!(shown[..], [only] if tab.pane(only).is_some_and(|pane| pane.shows != Shows::List));
        Self { shown, away, alone }
    }

    /// The least width the open panes of `tab` take side by side, `seam` points between every two,
    /// the page counted beside the list whether or not a message is open in it.
    pub fn wants(tab: &Tab, seam: f32) -> f32 {
        let (count, least) =
            tab.kept_room_for().fold((0_u8, 0.0), |(count, least), pane| (count + 1, least + pane.shows.least()));
        least + seam * f32::from(count.saturating_sub(1))
    }
}

#[cfg(test)]
mod tests;

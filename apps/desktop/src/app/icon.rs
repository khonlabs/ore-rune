//! Ore's icon, in the Dock on a Mac and on the taskbar on Windows: it counts the messages unread
//! in the inboxes, as All Inboxes does, while the person keeps that on in Settings. Linux shows
//! nothing on an app's icon.

use ore_core::Scope;
use rune::{Taskbar, WindowHandle};

use super::App;

/// The window whose icon counts, and what it was last told to show.
#[derive(Default)]
pub(crate) struct Icon {
    /// The window, once the system has made it.
    window: Option<WindowHandle>,
    /// The count it shows, 0 for none; `None` until it is first told, and again once the system
    /// makes the window anew.
    shown: Option<u32>,
}

impl Icon {
    /// Takes the window the system made (again), whose icon shows what it was last told only once
    /// it is told again.
    pub(crate) fn attach(&mut self, window: WindowHandle) {
        self.window = Some(window);
        self.shown = None;
    }

    /// Shows `count` on the icon, 0 for none, if it shows something else.
    fn show(&mut self, count: u32) {
        let Some(window) = &self.window else { return };
        if self.shown != Some(count) {
            window.set_taskbar(Taskbar::new().badge(count, said(count)));
            self.shown = Some(count);
        }
    }
}

/// What a screen reader says for `count` on the icon.
fn said(count: u32) -> String {
    match count {
        1 => "1 unread message".to_owned(),
        count => format!("{count} unread messages"),
    }
}

impl App {
    /// The count Ore's icon shows: the messages unread in the inboxes, or none once the person
    /// turned it off.
    pub(crate) fn unread_badge(&self) -> u32 {
        if !self.choices.unread_badge {
            return 0;
        }
        u32::try_from(self.store.unread_count(Scope::AllInboxes)).unwrap_or(u32::MAX)
    }

    /// Brings the icon up to date with the mail and the person's choice.
    pub(crate) fn follow_unread(&mut self) {
        let count = self.unread_badge();
        self.icon.show(count);
    }
}

#[cfg(test)]
mod tests;

//! The window: where each feature sits, the keys that work anywhere in it, and the menu bar that
//! offers what they do.

mod keys;
mod menus;
#[cfg(test)]
mod motion_tests;
mod notices;
mod quitting;
pub(crate) mod room;
mod unopened;
mod view;
#[cfg(test)]
mod wandering_tests;

pub(crate) use keys::{asking, on_key, shortcuts, shortcuts_by_claim};
#[cfg(test)]
pub(crate) use menus::bar as menu_bar;
pub(crate) use menus::{MenuBar, follow as follow_menu_bar};
pub(crate) use room::{settle as settle_sidebar, show as show_sidebar};
pub(crate) use view::view;

//! The window: where each feature sits, the keys that work anywhere in it, and the menu bar that
//! offers what they do.

mod keys;
mod menus;
mod notices;
mod rail;
mod room;
mod unopened;
mod view;

pub(crate) use keys::{on_key, shortcuts};
pub(crate) use menus::{MenuBar, bar as menu_bar};
#[cfg(test)]
pub(crate) use rail::MAILBOXES_WAITING;
#[cfg(test)]
pub(crate) use room::ASIDE_FROM;
pub(crate) use room::settle as settle_sidebar;
pub(crate) use view::view;

//! The window: where each feature sits, and the keys that work anywhere in it.

mod keys;
mod notices;
mod unopened;
mod view;

pub(crate) use keys::{on_key, shortcuts};
pub(crate) use view::view;

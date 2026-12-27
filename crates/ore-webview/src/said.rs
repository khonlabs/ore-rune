//! What Ore's own script in a page ([`SCRIPT`]) tells Ore, each time as one JSON object named by its
//! `kind`:
//!
//! - `laid` once the page is laid out to fit its view, and whenever that changes how tall it is;
//! - `wheel`, `key` and `released`: what the person does over the page that is Ore's to answer, as the
//!   web view, which it is done in, doesn't hand it on;
//! - `menu` when the person asks for a menu, in place of the web view's own: over which picture, by its
//!   address.

use ore_core::document::SourceId;
use serde::Deserialize;

use crate::origin::HERE;
use crate::{KeyPress, PageEvent};

/// Ore's script in every page, run before the page's own document.
pub(crate) const SCRIPT: &str = include_str!("page.js");

/// The tallest a page is taken to be, and the furthest the wheel to have turned, in CSS pixels.
const MOST: f32 = 1_000_000.0;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Said {
    Laid { height: f32, spills: bool },
    Wheel { by: f32, notched: bool },
    Key { key: String, code: String, shift: bool, ctrl: bool, alt: bool },
    Released,
    Menu { x: f32, y: f32, picture: Option<String> },
}

/// What the script's `message` tells Ore: `None` for anything it doesn't say.
pub(crate) fn heard(message: &str) -> Option<PageEvent> {
    let length = |n: f32| n.is_finite().then(|| n.clamp(-MOST, MOST));
    Some(match serde_json::from_str(message).ok()? {
        Said::Laid { height, spills } => PageEvent::Laid { height: length(height).filter(|h| *h > 0.0)?, spills },
        Said::Wheel { by, notched } => PageEvent::Wheel { by: length(by)?, notched },
        Said::Key { key, code, shift, ctrl, alt } => PageEvent::Key(KeyPress { key, code, shift, ctrl, alt }),
        Said::Released => PageEvent::Released,
        Said::Menu { x, y, picture } => {
            PageEvent::Menu { x: length(x)?, y: length(y)?, picture: picture.as_deref().and_then(pictured) }
        }
    })
}

/// The picture of the page at `address`; `None` for one Ore didn't give an address.
fn pictured(address: &str) -> Option<SourceId> {
    HERE.pictured(address)
}

#[cfg(test)]
mod tests;

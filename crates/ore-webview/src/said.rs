//! What Ore's own script in a page ([`SCRIPT`]) tells Ore, each time as one JSON object named by its
//! `kind`:
//!
//! - `laid` once the page is laid out to fit its view, and whenever that changes how tall it is;
//! - `drawn` once, when it is drawn in a view as tall as that;
//! - `wheel`, `key` and `released`: what the person does over the page that is Ore's to answer, as the
//!   web view, which it is done in, doesn't hand it on;
//! - `menu` when the person asks for a menu, in place of the web view's own: over which picture, by its
//!   address.

use ore_core::document::SourceId;
use serde::Deserialize;

use crate::origin::{HERE, Route};
use crate::{KeyPress, PageEvent, PageId};

/// Ore's script in every page, run before the page's own document.
pub(crate) const SCRIPT: &str = concat!("(() => {\n", include_str!("fit.js"), include_str!("page.js"), "})();\n");

/// The tallest a page is taken to be, and the furthest the wheel to have turned, in CSS pixels.
const MOST: f32 = 1_000_000.0;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Said {
    Laid { height: f32, spills: bool },
    Drawn,
    Wheel { by: f32, notched: bool },
    Key { key: String, code: String, shift: bool, ctrl: bool, alt: bool },
    Released,
    Menu { x: f32, y: f32, picture: Option<String> },
}

/// What the script's `message` tells Ore from the page at `address`, and of which page: `None` for
/// anything it doesn't say, or from anywhere but a page.
pub(crate) fn heard(address: &str, message: &str) -> Option<(PageId, PageEvent)> {
    let Some(Route::Page(page)) = HERE.at(address) else { return None };
    let length = |n: f32| n.is_finite().then(|| n.clamp(-MOST, MOST));
    let event = match serde_json::from_str(message).ok()? {
        Said::Laid { height, spills } => PageEvent::Laid { height: length(height).filter(|h| *h > 0.0)?, spills },
        Said::Drawn => PageEvent::Drawn,
        Said::Wheel { by, notched } => PageEvent::Wheel { by: length(by)?, notched },
        Said::Key { key, code, shift, ctrl, alt } => PageEvent::Key(KeyPress { key, code, shift, ctrl, alt }),
        Said::Released => PageEvent::Released,
        Said::Menu { x, y, picture } => {
            let picture = picture.and_then(|address| pictured(page, &address));
            PageEvent::Menu { x: length(x)?, y: length(y)?, picture }
        }
    };
    Some((page, event))
}

/// The picture of `page` at `address`; `None` for one Ore didn't give an address there.
fn pictured(page: PageId, address: &str) -> Option<SourceId> {
    match HERE.at(address)? {
        Route::Picture(of, id) if of == page => Some(id),
        _ => None,
    }
}

#[cfg(test)]
mod tests;

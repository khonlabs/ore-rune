//! What Ore's own script in a page tells Ore. It runs in the page whatever the page's own scripts
//! may do, which is nothing, and says two things, each as one JSON object:
//!
//! - `{"kind":"size","width":…,"height":…}` once the page is laid out and whenever that changes
//!   its size: as tall as what it holds (not as its view, which is sized to it), and as narrow as
//!   it can be without spilling across.
//! - `{"kind":"menu","x":…,"y":…,"link":…,"picture":…,"selection":…}` when the person asks for a
//!   menu, in place of the web view's own: over which link and which picture, by their addresses.

use ore_core::document::Href;
use serde::Deserialize;

use crate::PageEvent;
use crate::origin::HERE;

/// Ore's script in every page, run before the page's own document.
pub(crate) const SCRIPT: &str = r#"(() => {
  const post = (said) => window.ipc.postMessage(JSON.stringify(said));
  let last = '';
  const measure = () => {
    const root = document.documentElement;
    const height = Math.ceil(root.getBoundingClientRect().height);
    root.style.setProperty('width', 'min-content', 'important');
    const width = Math.ceil(root.getBoundingClientRect().width);
    root.style.removeProperty('width');
    if (width + ',' + height === last) return;
    last = width + ',' + height;
    post({ kind: 'size', width, height });
  };
  addEventListener('DOMContentLoaded', () => new ResizeObserver(measure).observe(document.documentElement));
  addEventListener('load', measure);
  addEventListener('contextmenu', (event) => {
    event.preventDefault();
    const over = (what) => event.target instanceof Element ? event.target.closest(what) : null;
    const link = over('a[href]')?.href ?? null;
    const picture = over('img')?.src ?? null;
    const selection = String(getSelection() || '');
    post({ kind: 'menu', x: event.clientX, y: event.clientY, link, picture, selection });
  });
})();"#;

/// The tallest or widest a page is taken to be, in CSS pixels.
const MOST: f32 = 1_000_000.0;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Said {
    Size { width: f32, height: f32 },
    Menu { x: f32, y: f32, link: Option<String>, picture: Option<String>, selection: String },
}

/// What the script's `message` tells Ore: `None` for anything it doesn't say.
pub(crate) fn heard(message: &str) -> Option<PageEvent> {
    match serde_json::from_str(message).ok()? {
        Said::Size { width, height } => {
            let length = |n: f32| (n.is_finite() && n >= 0.0).then(|| n.min(MOST));
            Some(PageEvent::Measured { needed_width: length(width)?, height: length(height)? })
        }
        Said::Menu { x, y, link, picture, selection } => (x.is_finite() && y.is_finite()).then(|| PageEvent::Menu {
            x,
            y,
            link: link.as_deref().and_then(Href::parse),
            picture: picture.as_deref().and_then(|address| HERE.pictured(address)),
            selection,
        }),
    }
}

#[cfg(test)]
mod tests;

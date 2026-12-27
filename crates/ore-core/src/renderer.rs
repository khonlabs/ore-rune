//! What shows the mail its senders designed ([`Renderer`]): Ore, which draws it as it draws all of itself,
//! or a web view, the system's own browser engine. Which is the person's to choose.
//!
//! Ore's drawing is part of its window: it scrolls, selects and opens at once with everything round it. A
//! browser shows whatever a page may ask for. What people write to one another, in no colours of their
//! own, is always Ore's to draw, in the person's type and the window's colours.

use crate::Document;

/// What shows a message its sender designed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Renderer {
    /// Ore draws every message.
    #[default]
    Ore,
    /// A web view shows each.
    WebView,
    /// Ore draws them, but for those that have something it leaves out ([`Document::is_partial`]), which a
    /// web view shows.
    Automatic,
}

impl Renderer {
    /// Every renderer, in the order Settings offers them.
    pub const ALL: [Self; 3] = [Self::Ore, Self::WebView, Self::Automatic];

    /// What Settings calls it.
    pub fn title(self) -> &'static str {
        match self {
            Self::Ore => "Ore",
            Self::WebView => "Web View",
            Self::Automatic => "Automatic",
        }
    }

    /// The name it is kept under. Never changed: a choice an earlier Ore kept reads by it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Ore => "ore",
            Self::WebView => "web-view",
            Self::Automatic => "automatic",
        }
    }

    /// The renderer kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|renderer| renderer.name() == name)
    }

    /// Whether a web view shows `document`, where the system has one.
    pub fn in_web_view(self, document: &Document) -> bool {
        let is_designed = document.color_scheme().is_some();
        match self {
            Self::Ore => false,
            Self::WebView => is_designed,
            Self::Automatic => is_designed && document.is_partial(),
        }
    }
}

#[cfg(test)]
mod tests;

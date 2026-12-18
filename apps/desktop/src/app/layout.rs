//! How the window was laid out as Ore last closed, so that it opens laid out so again: where on the
//! desktop it was, how wide the sidebar was and whether it showed. Its tabs and their panes are
//! kept beside it ([`KeptWorkspace`]). It is kept as Ore closes rather than as each changes, which
//! a drag does many times a second. A frame left larger than its screen, or hanging off its edge,
//! opens fitted onto it.

use rune::prefs::{FromPrefsValue, ToPrefsValue};
use rune::rune_json::Value;
use rune::{Tx, WindowPlacement};
use rune_kit::shell::PaneState;

use super::prefs::Preference;
use super::prefs::record::{field, object, optional};
use super::workspace::KeptWorkspace;
use super::{App, Mail};

/// The sidebar's width as Ore first opens, and the narrowest and widest it is dragged to.
const SIDEBAR_WIDTH: f32 = 240.0;
const SIDEBAR_MIN: f32 = 184.0;
const SIDEBAR_MAX: f32 = 360.0;

/// How the window was laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Layout {
    /// Where the window was; none before it first showed, or where the system keeps windows' places
    /// to itself.
    pub(crate) frame: Option<Frame>,
    pub(crate) sidebar_width: f32,
    pub(crate) sidebar_shown: bool,
}

impl Default for Layout {
    fn default() -> Self {
        Self { frame: None, sidebar_width: SIDEBAR_WIDTH, sidebar_shown: true }
    }
}

impl Layout {
    /// The layout read back as kept: `frame` as it was, and the sidebar's width where it can be
    /// read, at its default otherwise.
    pub(crate) fn kept(frame: Option<Frame>, sidebar_width: Option<f32>, shown: Option<bool>) -> Self {
        let standard = Self::default();
        Self {
            frame,
            sidebar_width: sidebar_width.filter(|width| width.is_finite()).unwrap_or(standard.sidebar_width),
            sidebar_shown: shown.unwrap_or(standard.sidebar_shown),
        }
    }

    /// The sidebar laid out so: its width, within the range it is dragged in, shown or not.
    /// Double-clicking its edge still returns it to the width it first opens at.
    pub(crate) fn sidebar(&self) -> PaneState {
        let sidebar = PaneState::new(SIDEBAR_WIDTH).range(SIDEBAR_MIN, SIDEBAR_MAX).with_width(self.sidebar_width);
        if self.sidebar_shown { sidebar } else { sidebar.collapsed() }
    }
}

/// Where the window was on the desktop, in the system's pixels: Rune's `WindowPlacement` in a shape
/// kept in the preferences file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    /// The frame's top-left, and its content's, which is lower and further in by its title bar
    /// and borders, where it has them.
    position: (i32, i32),
    content_position: (i32, i32),
    content_size: (u32, u32),
    scale: f64,
    maximized: bool,
    full_screen: bool,
    /// The frame a maximized window returns to, where the system says.
    restore: Option<((i32, i32), (u32, u32))>,
    /// The screen the window was on, and the part of it windows are given, past menu bars, docks
    /// and task bars.
    display: Option<((i32, i32), (u32, u32))>,
    work_area: Option<((i32, i32), (u32, u32))>,
}

impl From<WindowPlacement> for Frame {
    /// The frame of a window placed so. A window is never kept hidden in the Dock: it opens shown.
    fn from(placement: WindowPlacement) -> Self {
        Self {
            position: placement.position,
            content_position: placement.content_position,
            content_size: placement.content_size,
            scale: placement.scale,
            maximized: placement.maximized,
            full_screen: placement.full_screen,
            restore: placement.restore,
            display: placement.display,
            work_area: placement.work_area,
        }
    }
}

impl ToPrefsValue for Frame {
    fn to_prefs_value(&self) -> Result<Value, String> {
        object([
            ("position", &self.position),
            ("content_position", &self.content_position),
            ("content_size", &self.content_size),
            ("scale", &self.scale),
            ("maximized", &self.maximized),
            ("full_screen", &self.full_screen),
            ("restore", &self.restore),
            ("display", &self.display),
            ("work_area", &self.work_area),
        ])
    }
}

impl FromPrefsValue for Frame {
    fn from_prefs_value(value: &Value) -> Option<Self> {
        Some(Self {
            position: field(value, "position")?,
            content_position: field(value, "content_position")?,
            content_size: field(value, "content_size")?,
            scale: field(value, "scale")?,
            maximized: field(value, "maximized")?,
            full_screen: field(value, "full_screen")?,
            restore: optional(value, "restore"),
            display: optional(value, "display"),
            work_area: optional(value, "work_area"),
        })
    }
}

impl Frame {
    /// Where to open the window: where it was, fitted onto the screen it was on.
    pub(crate) fn placement(self) -> WindowPlacement {
        let frame = self.fitted();
        WindowPlacement {
            position: frame.position,
            content_position: frame.content_position,
            content_size: frame.content_size,
            scale: frame.scale,
            maximized: frame.maximized,
            full_screen: frame.full_screen,
            minimized: false,
            restore: frame.restore,
            display: frame.display,
            work_area: frame.work_area,
        }
    }

    /// The frame fitted into the part of its screen windows are given: no larger than it, and moved
    /// onto it where it hung off an edge. One that filled the screen is the system's to fit.
    fn fitted(self) -> Self {
        let Some((origin, size)) = self.work_area.filter(|_| !self.maximized && !self.full_screen) else {
            return self;
        };
        let (x, width) = fit(self.position.0, self.content_position.0, self.content_size.0, origin.0, size.0);
        let (y, height) = fit(self.position.1, self.content_position.1, self.content_size.1, origin.1, size.1);
        let (dx, dy) = (x - self.position.0, y - self.position.1);
        Self {
            position: (x, y),
            content_position: (self.content_position.0 + dx, self.content_position.1 + dy),
            content_size: (width, height),
            ..self
        }
    }
}

/// Along one axis, a frame starting at `start`, its content at `content` and `length` long, fitted
/// into the `span` starting at `from`: where it starts and how long its content is. What the frame
/// adds before its content, a title bar or a border, stays.
fn fit(start: i32, content: i32, length: u32, from: i32, span: u32) -> (i32, u32) {
    let span = i64::from(span);
    let chrome = (i64::from(content) - i64::from(start)).clamp(0, span);
    let length = i64::from(length).min(span - chrome);
    let latest = i64::from(from) + span - chrome - length;
    let start = i64::from(start).clamp(i64::from(from), latest);
    // Both lie within the span, which the system gave in its own types.
    (i32::try_from(start).unwrap_or(from), u32::try_from(length).unwrap_or_default())
}

impl App {
    /// The window was placed so, moved, resized, filling the screen or leaving it. Kept as Ore
    /// closes; nothing the window shows changed.
    pub(crate) fn placed(&mut self, placement: WindowPlacement, _: &mut Tx) -> bool {
        self.frame = Some(Frame::from(placement));
        false
    }

    /// Where the window opens: where it was left, if it was.
    pub(crate) fn opening_placement(&self) -> Option<WindowPlacement> {
        self.frame.map(Frame::placement)
    }

    /// Keeps how the window is laid out for the next launch.
    pub(crate) fn keep_layout(&mut self) {
        let layout =
            Layout { frame: self.frame, sidebar_width: self.sidebar.width(), sidebar_shown: self.sidebar.is_open() };
        self.preferences.keep(Preference::Layout(layout));
        // Before the mail opens, where the person was in it is still as it was kept.
        if self.mail == Mail::Open {
            let tabs = KeptWorkspace::of(&self.workspace, &self.place());
            self.preferences.keep(Preference::Workspace(tabs));
        }
    }
}

#[cfg(test)]
mod tests;

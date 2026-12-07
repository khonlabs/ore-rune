//! The accent on a Mac: the defaults hold `AppleAccentColor` once the person picks an accent in
//! System Settings › Appearance, and lose it when they go back to Multicolor, which leaves each
//! app its own. AppKit reads the same default to choose between them, Ore's own domain first and
//! then the global one.

use objc2_foundation::{NSString, NSUserDefaults};

use super::AccentSetting;

/// The default System Settings keeps the accent in.
const ACCENT: &str = "AppleAccentColor";

/// The person's defaults, as Ore's own domain and the global one hold them.
pub(crate) struct Defaults;

impl AccentSetting for Defaults {
    fn chosen(&self) -> bool {
        NSUserDefaults::standardUserDefaults().objectForKey(&NSString::from_str(ACCENT)).is_some()
    }
}

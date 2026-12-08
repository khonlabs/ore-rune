//! Email links on a Mac: Launch Services, through AppKit, says which app opens them, and Rune
//! asks it to make that Ore (`NSWorkspace`, macOS 12 and later, which may ask the person first).

use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSBundle, NSFileManager, NSString, NSURL};
use ore_feature_settings::Handler;
use rune::AppHandle;

use super::{Claim, EmailLinks};
use crate::App;

/// Launch Services is asked about a whole link; only its scheme decides the app.
const PROBE: &str = "mailto:someone@example.com";

/// The Mac's record of which app opens each kind of link.
pub(crate) struct LaunchServices {
    /// The app's handle, through which Rune asks for the links.
    handle: AppHandle<App>,
}

impl LaunchServices {
    pub(crate) fn new(handle: AppHandle<App>) -> Self {
        Self { handle }
    }
}

impl EmailLinks for LaunchServices {
    fn opened_by(&self) -> Handler {
        // The probe is always a link; were it none, no app could be said to open it.
        let Some(probe) = NSURL::URLWithString(&NSString::from_str(PROBE)) else { return Handler::Nothing };
        let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&probe);
        // An app with no file to it is none the system could open.
        let Some(app) = app.as_deref().and_then(file) else { return Handler::Nothing };
        // Compared by where it is rather than by bundle identifier, so another copy of Ore (a
        // build beside the installed one) isn't taken for this one.
        if file(&NSBundle::mainBundle().bundleURL()).as_ref() == Some(&app) {
            return Handler::Ore;
        }
        let name = NSFileManager::defaultManager().displayNameAtPath(&NSString::from_str(&app));
        Handler::Other(name.to_string())
    }

    fn claim(&self) -> Claim {
        Box::pin(self.handle.register_url_scheme("mailto"))
    }
}

/// The file `url` leads to, its links followed.
fn file(url: &NSURL) -> Option<String> {
    url.URLByResolvingSymlinksInPath()?.path().map(|path| path.to_string())
}

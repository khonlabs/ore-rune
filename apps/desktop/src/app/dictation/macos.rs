//! Dictation on a Mac: the Edit menu's own Start Dictation, which AppKit puts there for every app
//! and which Ore presses for the person. It asks them to turn dictation on where it is off.

use dispatch2::DispatchQueue;
use objc2_app_kit::{NSApplication, NSMenu};
use objc2_foundation::MainThreadMarker;

use super::StartsDictation;

/// What the menu item that starts dictation does, whatever the system's language calls it.
const START: &str = "startDictation:";

/// The app's Edit menu.
pub(crate) struct EditMenu;

impl StartsDictation for EditMenu {
    fn start(&self) -> bool {
        let found = find().is_some();
        if found {
            // Once this frame is through: starting it asks the window what is being typed, which
            // the frame is still at work on.
            DispatchQueue::main().exec_async(|| {
                if let Some((menu, at)) = find() {
                    menu.performActionForItemAtIndex(at);
                }
            });
        }
        found
    }
}

/// The menu with the item that starts dictation, and where the item is in it. Only the main thread
/// may look.
fn find() -> Option<(objc2::rc::Retained<NSMenu>, isize)> {
    let menus = NSApplication::sharedApplication(MainThreadMarker::new()?).mainMenu()?;
    menus.itemArray().iter().filter_map(|menu| menu.submenu()).find_map(|menu| {
        let starts = |action: objc2::runtime::Sel| action.name().to_bytes() == START.as_bytes();
        let at = menu.itemArray().iter().position(|item| item.action().is_some_and(starts))?;
        Some((menu, isize::try_from(at).ok()?))
    })
}

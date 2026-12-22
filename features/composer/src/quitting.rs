//! Quitting while something would be lost by it: a message kept nowhere, or one whose files are
//! still on their way. Its composer asks what closing it asks, and quitting waits for the answer.
//! One composer is asked about at a time: quitting gone on with asks about the next.

use crate::ComposerHost;
use crate::asking::ask;
use crate::inline;
use crate::leaving::loses;

/// What came of a question quitting waited on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quit {
    /// Nothing of that message is lost by quitting any more, or the person let it go.
    GoOn,
    /// The person stays with it, or has something to read of it first.
    Stay,
}

/// Whether nothing is lost by quitting now. Else the first composer that would lose something asks
/// about it, in front.
pub(crate) fn may_quit<H: ComposerHost>(host: &mut H) -> bool {
    let losing = host.dock().composers().iter().find_map(|composer| Some((composer.id, loses(host, composer)?)));
    host.dock_mut().quit_waits_on(losing.as_ref().map(|(id, _)| *id));
    let Some((id, question)) = losing else { return true };
    inline::bring_in_sight(host, id);
    ask(host, id, question);
    false
}

/// What came of the question quitting waits on: none while it is asked, or nothing waits. A
/// composer that came over the one asking has the person stay, for quitting not to follow whenever
/// they next close that one; so does one that tells them something in the question's place, a file
/// that couldn't be attached say, which they would never read.
pub(crate) fn answered<H: ComposerHost>(host: &mut H) -> Option<Quit> {
    let dock = host.dock();
    let id = dock.quit_waiting_on()?;
    let composer = dock.composer(id);
    if dock.front() == Some(id) && composer.is_some_and(|composer| composer.is_closing()) {
        return None;
    }
    let stays = composer.is_some_and(|composer| composer.is_telling() || loses(host, composer).is_some());
    host.dock_mut().quit_waits_on(None);
    Some(if stays { Quit::Stay } else { Quit::GoOn })
}

#[cfg(test)]
mod tests;

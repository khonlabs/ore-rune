//! Quitting while something would be lost by it: a message kept nowhere, one whose files are still on their
//! way, or one sent that waits for those, or for the message it replies to, to go. The first two ask what
//! closing them asks, and quitting waits for the answer; the last quitting waits for, as for any message on
//! its way. One composer is waited on at a time: quitting gone on with looks at the next. Once none is, each
//! draft is kept as it stands, for the app to see it on the disk before it quits.
//!
//! So it is as the session ends too, where Ore waits for nothing else: the message would be one the person
//! believes sent and wasn't. Should the system go on without Ore, it is in Drafts since they sent it.

use crate::ComposerHost;
use crate::asking::{Asking, ask, stop_asking};
use crate::dock::{Composer, ComposerId};
use crate::leaving::{close_as_is, loses, set_down};
use crate::{following, inline};

/// What came of what quitting waited on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quit {
    /// Nothing of that message is lost by quitting any more, or the person let it go.
    GoOn,
    /// The person stays with it, or has something to read of it first.
    Stay,
}

/// What of the composers quitting waits for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Quitting {
    /// Nothing, or no one is quitting.
    #[default]
    No,
    /// The answer to what this one asks before it closes.
    Asking(ComposerId),
    /// The message of this one, sent, to go once what it waits for has come.
    Sending(ComposerId),
    /// The person doesn't quit after all: the app is yet to hear so.
    CalledOff,
}

/// Whether nothing is lost by quitting now, each draft kept as it stands. Else the first composer that would
/// lose something asks about it, in front, or shows that its message is waited for.
pub(crate) fn may_quit<H: ComposerHost>(host: &mut H) -> bool {
    let composers = host.dock().composers();
    let mut written = composers.iter().filter(|composer| !composer.is_going());
    let losing = written.find_map(|composer| Some((composer.id, loses(host, composer)?)));
    let going = composers.iter().find(|composer| composer.is_going()).map(|composer| composer.id);
    let (id, quitting) = match (losing, going) {
        (Some((id, question)), _) => {
            ask(host, id, question);
            (id, Quitting::Asking(id))
        }
        (None, Some(id)) => (id, Quitting::Sending(id)),
        (None, None) => {
            host.dock_mut().quitting = Quitting::No;
            keep_all(host);
            return true;
        }
    };
    host.dock_mut().quitting = quitting;
    inline::bring_in_sight(host, id);
    false
}

/// Keeps every draft as it stands, where it changed since it was last kept: the composers stay open.
fn keep_all<H: ComposerHost>(host: &mut H) {
    let open: Vec<ComposerId> = host.dock().composers().iter().map(|composer| composer.id).collect();
    for id in open {
        set_down(host, id);
    }
}

/// What came of what quitting waits on: none while that composer is still at it, or nothing waits. A
/// composer that came over it has the person stay, for quitting not to follow whenever they next close that
/// one; so does one that tells them something in the question's place, a file that couldn't be attached say,
/// which they would never read; and so does one sent whose message didn't go.
pub(crate) fn answered<H: ComposerHost>(host: &mut H) -> Option<Quit> {
    let dock = host.dock();
    let (id, is_at_it, stays): (_, fn(&Asking) -> bool, bool) = match dock.quitting {
        Quitting::No => return None,
        Quitting::CalledOff => {
            host.dock_mut().quitting = Quitting::No;
            return Some(Quit::Stay);
        }
        Quitting::Asking(id) => {
            let lost = |composer: &Composer| composer.is_telling() || loses(host, composer).is_some();
            let is_at_it = |asked: &Asking| matches!(asked, Asking::Close | Asking::CloseWithoutFiles);
            (id, is_at_it, dock.composer(id).is_some_and(lost))
        }
        Quitting::Sending(id) => {
            let is_at_it = |asked: &Asking| matches!(asked, Asking::OnceReady { .. } | Asking::SendAnyway { .. });
            (id, is_at_it, dock.composer(id).is_some())
        }
    };
    let asked = dock.composer(id).and_then(|composer| composer.questions.asked());
    if dock.front() == Some(id) && asked.is_some_and(is_at_it) {
        return None;
    }
    host.dock_mut().quitting = Quitting::No;
    Some(if stays { Quit::Stay } else { Quit::GoOn })
}

/// The person quits without waiting for composer `id`'s message to go: it closes, kept in Drafts as it
/// stands; or, kept nowhere, asks first.
pub(crate) fn quit_now<H: ComposerHost>(host: &mut H, id: ComposerId) {
    stop_asking(host, id);
    if following::is_kept_somewhere(host, id) {
        close_as_is(host, id);
    } else {
        host.dock_mut().quitting = Quitting::Asking(id);
        ask(host, id, Asking::Close);
    }
}

/// The person doesn't quit after all: what they sent goes on waiting to go.
pub(crate) fn stay<H: ComposerHost>(host: &mut H) {
    host.dock_mut().quitting = Quitting::CalledOff;
}

#[cfg(test)]
mod tests;

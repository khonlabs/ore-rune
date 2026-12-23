//! (Tests only.) How the Outlook in memory sends the drafts it is asked to. It answers `202
//! Accepted` as it takes one on, and sends it at once, or in its own time ([`Pace`]), the message being
//! a draft yet meanwhile, or found nowhere. The copy it files in Sent keeps the draft's id, as
//! Microsoft says, and its Message-ID, or has others of its own ([`Copy`]). Asked to send what it was
//! asked already, it refuses, or sends it twice ([`Graph::send_twice`]). Where Microsoft doesn't say
//! which of these Graph does, or people saw otherwise, Ore is to be right whichever it is.

use ore_mime::message::HeaderSummary;

use super::routes::{Reply, accepted, not_found, refused};
use super::{DUMPSTER, Graph, Kept, Sent, State, What};

/// When Outlook sends what it is asked to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Pace {
    /// As it answers.
    #[default]
    AtOnce,
    /// Once it is told to ([`Graph::deliver`]): the message is a draft until then, which says that it
    /// was handed in to be sent when `marked`.
    Later { marked: bool },
    /// Once it is told to: the message is found nowhere until then.
    OutOfSight,
}

/// What of its draft the copy in Sent keeps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Copy {
    /// Its id and its Message-ID.
    #[default]
    Alike,
    /// Its id alone: it goes under a Message-ID of Outlook's own.
    Renamed,
    /// Its Message-ID alone: it is filed under another id.
    Anew,
}

/// How Outlook sends, and what it took on and is yet to send.
#[derive(Default)]
pub(super) struct Sending {
    pace: Pace,
    copy: Copy,
    /// It sends what it was asked to send already once more, rather than refuse.
    twice: bool,
    taken_on: Vec<TakenOn>,
}

/// A draft Outlook took on to send.
enum TakenOn {
    /// It keeps it by this id still.
    InDrafts(String),
    /// It keeps it out of sight.
    OutOfSight(String, Kept),
}

impl Graph {
    /// Sends what it is asked to from now on at `pace`.
    pub fn send_at(&self, pace: Pace) {
        self.lock().sending.pace = pace;
    }

    /// Files copies in Sent from now on that keep `copy` of their drafts.
    pub fn file_copies(&self, copy: Copy) {
        self.lock().sending.copy = copy;
    }

    /// Sends what it is asked to send again once more from now on.
    pub fn send_twice(&self) {
        self.lock().sending.twice = true;
    }

    /// Sends what it took on and is yet to send, but for drafts deleted since.
    pub fn deliver(&self) {
        let mut state = self.lock();
        for taken_on in std::mem::take(&mut state.sending.taken_on) {
            match taken_on {
                TakenOn::InDrafts(id) => {
                    let dumpster = format!("f-{DUMPSTER}");
                    if state.messages.get(&id).is_some_and(|kept| kept.folder != dumpster) {
                        send(&mut state, &id);
                    }
                }
                TakenOn::OutOfSight(id, kept) => {
                    let folder = kept.folder.clone();
                    state.messages.insert(id.clone(), kept);
                    state.record(&id, What::Came { folder });
                    send(&mut state, &id);
                }
            }
        }
    }
}

/// Takes on draft `id` to be sent, with the files added to it.
pub(super) fn take_on(state: &mut State, id: &str) -> Reply {
    let Some(kept) = state.messages.get_mut(id) else { return not_found() };
    let is_taken_on = |taken: &TakenOn| matches!(taken, TakenOn::InDrafts(taken) if taken == id);
    if !kept.draft || state.sending.taken_on.iter().any(is_taken_on) {
        if !state.sending.twice {
            return refused(400, "ErrorInvalidRequest", "Only drafts can be sent.");
        }
        state.sent.push(Sent { source: kept.source.clone(), files: kept.files.clone() });
        return accepted();
    }
    match state.sending.pace {
        Pace::AtOnce => send(state, id),
        Pace::Later { marked } => {
            kept.submitted = marked;
            state.sending.taken_on.push(TakenOn::InDrafts(id.to_owned()));
        }
        Pace::OutOfSight => {
            let kept = state.messages.remove(id).unwrap();
            state.record(id, What::Left { from: kept.folder.clone(), to: None });
            state.sending.taken_on.push(TakenOn::OutOfSight(id.to_owned(), kept));
        }
    }
    accepted()
}

/// Sends draft `id`, and files it in Sent Items.
fn send(state: &mut State, id: &str) {
    let copy = state.sending.copy;
    let kept = state.messages.get_mut(id).unwrap();
    (kept.draft, kept.submitted) = (false, false);
    if copy == Copy::Renamed {
        kept.source = renamed(&kept.source);
    }
    state.sent.push(Sent { source: kept.source.clone(), files: kept.files.clone() });
    if copy == Copy::Anew {
        let mut kept = state.messages.remove(id).unwrap();
        state.record(id, What::Left { from: kept.folder, to: None });
        kept.folder = "f-sentitems".to_owned();
        state.add(kept);
        return;
    }
    state.file(id, "f-sentitems");
    state.change(id, &["isDraft", "internetMessageId"], |_| {});
}

/// `source`, under a Message-ID of Outlook's own.
fn renamed(source: &[u8]) -> Vec<u8> {
    let ours = HeaderSummary::of_message(source).message_id.unwrap();
    String::from_utf8(source.to_vec()).unwrap().replacen(&ours, "OUTLOOKS-OWN@prod.outlook.test", 1).into_bytes()
}

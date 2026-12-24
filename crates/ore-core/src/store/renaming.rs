//! What an answer written here calls the message it answers, once that one goes by another
//! Message-ID. Gmail sends what Ore hands it under a Message-ID of its own, so an answer begun
//! before its server's copy comes names a message no one else ever saw, and would stand apart from
//! the conversation for everyone it goes to. From when the copy comes, each draft and each message
//! still in the outbox names it as it went, and so does what is saved or sent later from a composer
//! that opened before.

use std::collections::HashMap;
use std::sync::Arc;

use super::{Named, normalize_message_id, same_message_id};
use crate::message::ids;
use crate::{Draft, MailStore, Message, MessageId};

/// The Message-ID each message renamed since Ore opened has now, by the one it had, normalized.
pub(super) type Renamed = HashMap<String, Arc<str>>;

impl MailStore {
    /// Message `id` has the place of the one that went by the Message-ID `was`: what answers that
    /// one names `id` by the Message-ID it has. A draft joins its conversation, and its server's copy
    /// says so with its next save.
    pub(super) fn known_before_as(&mut self, id: MessageId, was: &str) {
        let Some(now) = self.message(id).and_then(|message| message.message_id.clone()) else { return };
        if same_message_id(was, &now) {
            return;
        }
        self.servers.renamed.insert(normalize_message_id(was), now);
        let renamed = &self.servers.renamed;
        for queued in self.outbox.values_mut() {
            if name_anew(renamed, &mut queued.draft) {
                self.journal.outbox.insert(queued.id);
            }
        }
        let drafts = self.drafts.iter_mut().filter_map(|(id, draft)| name_anew(renamed, draft).then_some(*id));
        let mut drafts: Vec<MessageId> = drafts.collect();
        // The first to join a conversation decides what the next finds.
        drafts.sort_unstable();
        for draft in drafts {
            self.file_anew(draft);
        }
    }

    /// Files draft `id`, which names what it answers otherwise than it did, in that one's
    /// conversation.
    fn file_anew(&mut self, id: MessageId) {
        let (Some(filed), Some(draft)) = (self.messages.get(&id), self.drafts.get(&id)) else { return };
        self.threads.leave(filed);
        let mut anew = Message::clone(filed);
        anew.in_reply_to = draft.in_reply_to.as_deref().map(Arc::from);
        anew.references = ids(&draft.references);
        let thread = self.join_conversation(id, Named::from(&anew), true);
        self.change(id, |message| *message = Message { thread, ..anew });
    }

    /// `draft`, which may have been begun before a message it answers was renamed, naming each as it
    /// is known now.
    pub(super) fn named_anew(&self, mut draft: Draft) -> Draft {
        name_anew(&self.servers.renamed, &mut draft);
        draft
    }
}

/// Has `draft` name each message in `renamed` that it answers by the Message-ID that one has now.
/// Whether it named any otherwise.
fn name_anew(renamed: &Renamed, draft: &mut Draft) -> bool {
    let mut any = false;
    for named in draft.in_reply_to.iter_mut().chain(&mut draft.references) {
        if let Some(now) = renamed.get(&normalize_message_id(named)) {
            *named = now.to_string();
            any = true;
        }
    }
    any
}

#[cfg(test)]
mod tests;

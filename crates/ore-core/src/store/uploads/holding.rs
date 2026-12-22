//! When a draft saved here goes up, and whether it does ([`Hold`]): a while after the save, longer for
//! one that comes to more, so writing with a film attached doesn't send the film at every pause; at
//! once when the person is done with it; and never while its server takes none that large.

use jiff::Timestamp;

use crate::request::{Effect, Event, step};
use crate::upload::is_light;
use crate::{Draft, DraftId, Hold, LimitSetBy, MailStore, MessageId, Stage, Stamp, Upload};

impl MailStore {
    /// Notes that the draft filed as message `id` was saved as `stamp` says, for its server to have
    /// that save: uploaded once its hold is over and the server has any save before it.
    pub(in crate::store) fn queue_upload(&mut self, id: MessageId, stamp: Stamp) {
        let (hold, stage) = match self.servers.uploads.get(&id) {
            Some(Upload::Going { hold, stage, .. }) => (*hold, *stage),
            Some(Upload::Refused { .. }) | None => (Hold::Done, Stage::first(stamp.date)),
        };
        self.hold_upload(id, stamp, hold.goes_on(stamp.date), stage);
    }

    /// Has the save `stamp` says of the draft filed as message `id` wait out `hold` before it is
    /// uploaded, uploading having come to `stage`. A draft its server would only turn down, larger
    /// than it takes, isn't sent at all, however often it is saved. One on its way is answered
    /// first: what comes back is of an earlier save, and may be kept.
    pub(super) fn hold_upload(&mut self, id: MessageId, stamp: Stamp, hold: Hold, mut stage: Stage) {
        let is_asked = matches!(stage, Stage::Asked { .. });
        let upload = match self.refusal(id).filter(|_| !is_asked) {
            Some(why) => Upload::Refused { why },
            None => {
                let size = self.drafts.get(&id).map_or(0, Draft::sent_size);
                step(&mut stage, Event::Again(hold.until(stamp.date, size)));
                Upload::Going { stamp, hold, stage }
            }
        };
        self.set_upload(id, upload);
    }

    /// Why uploading the draft filed as message `id` would be for nothing, as it is larger than its
    /// account's service takes. Where an administrator may let the account send more than Ore knows,
    /// its server is asked once, and what it said stands while the draft is that large.
    fn refusal(&self, id: MessageId) -> Option<String> {
        let draft = self.drafts.get(&id)?;
        let account = self.account(draft.account)?;
        let limit = draft.past_limit(account)?;
        match (limit.set_by, self.servers.uploads.get(&id)) {
            (LimitSetBy::Service, _) => {
                let (most, service) = (limit.files / 1_000_000, account.provider.name());
                Some(format!("Its files come to more than the {most} MB {service} takes in one message."))
            }
            (LimitSetBy::Administrator, Some(Upload::Refused { why })) => Some(why.clone()),
            (LimitSetBy::Administrator, _) => None,
        }
    }

    /// Has draft `id` uploaded from `now` on, the person being done with it: its composer is
    /// closed. One that waits for a later try keeps its wait, as its server is no nearer.
    pub fn finish_draft(&mut self, id: &DraftId, now: Timestamp) {
        let Some(id) = self.draft_message(id) else { return };
        let Some(&Upload::Going { stamp, mut stage, .. }) = self.servers.uploads.get(&id) else { return };
        if stage.tries() == 0 {
            step(&mut stage, Event::Hurry(now));
        }
        self.set_upload(id, Upload::Going { stamp, hold: Hold::Done, stage });
    }

    /// Has each draft whose upload waits out its hold uploaded from `now` on, but for one so large
    /// that it waits longer than other changes do: the person may come back to go on with it, and it
    /// goes once they are done ([`finish_draft`](Self::finish_draft)). One that waits for a later
    /// try keeps its wait: its server is no nearer.
    pub(in crate::store) fn release_uploads(&mut self, now: Timestamp) {
        for (id, upload) in &mut self.servers.uploads {
            if let Upload::Going { stage, .. } = upload
                && stage.tries() == 0
                && self.drafts.get(id).is_some_and(|draft| is_light(draft.sent_size()))
                && step(stage, Event::Hurry(now)) != Effect::None
            {
                self.journal.messages.insert(*id);
            }
        }
    }
}

#[cfg(test)]
mod tests;

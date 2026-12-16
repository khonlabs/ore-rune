//! One run of the autopilot, from the errand the person gave it to what came of it.

use ore_ai::autopilot::Advice;
use ore_ai::{AskId, Failure, Numbers};
use ore_core::MessageId;

/// Where a run stands.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Run {
    /// Nothing was asked of it.
    #[default]
    Idle,
    /// The model goes through the mail.
    Reading(Going),
    /// What it suggests, for the person to look over: none where it found nothing to do.
    Proposed(Vec<Proposal>),
    /// What the person approved is done: `did` conversations changed and `left` stayed as they
    /// were, with nothing in them to change any more. What waits for their answer is theirs still.
    Done { did: usize, left: usize, replies: Vec<Proposal> },
    /// It came to nothing, over this errand.
    Failed { errand: String, why: Failure },
}

/// An errand on its way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Going {
    /// The request its answer comes as.
    pub(crate) ask: AskId,
    /// What the person asked.
    pub(crate) errand: String,
    /// The numbers its answer names the mail by.
    pub(crate) numbers: Numbers,
    /// The conversations it goes through, each by its messages as they were then.
    pub(crate) conversations: Vec<Vec<MessageId>>,
}

/// What is suggested for one conversation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Proposal {
    /// The message the conversation was given by.
    pub(crate) message: MessageId,
    /// The messages of it the model went by: one that came since is no part of what is approved.
    pub(crate) conversation: Vec<MessageId>,
    pub(crate) advice: Advice,
    pub(crate) why: String,
    /// Whether the person would have it done, as they do until they say otherwise.
    pub(crate) approved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    /// An errand went to the model.
    Asked(Going),
    /// What the answer to `ask` suggests came, or why nothing does.
    Came { ask: AskId, proposed: Result<Vec<Proposal>, Failure> },
    /// The person would have this conversation's suggestion done, or not.
    Approve { message: MessageId, approved: bool },
    /// …and all suggestions of this kind.
    ApproveAll { advice: Advice, approved: bool },
    /// What was approved is done: it changed `did` conversations.
    CarriedOut { did: usize },
    /// Put it all aside: stop, or begin anew.
    Leave,
}

/// What the caller does for an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Effect {
    None,
    /// Nobody waits for this request any more.
    Stop(AskId),
}

pub(crate) fn step(run: &mut Run, event: Event) -> Effect {
    match (&mut *run, event) {
        (_, Event::Asked(going)) => *run = Run::Reading(going),
        (Run::Reading(going), Event::Came { ask, proposed }) if going.ask == ask => {
            *run = match proposed {
                Ok(proposals) => Run::Proposed(proposals),
                Err(why) => Run::Failed { errand: std::mem::take(&mut going.errand), why },
            };
        }
        (Run::Reading(going), Event::Leave) => {
            let ask = going.ask;
            *run = Run::Idle;
            return Effect::Stop(ask);
        }
        (_, Event::Leave) => *run = Run::Idle,
        (Run::Proposed(proposals), Event::Approve { message, approved }) => {
            let of = proposals.iter_mut().filter(|proposal| proposal.message == message);
            of.for_each(|proposal| proposal.approve(approved));
        }
        (Run::Proposed(proposals), Event::ApproveAll { advice, approved }) => {
            let of = proposals.iter_mut().filter(|proposal| proposal.advice == advice);
            of.for_each(|proposal| proposal.approve(approved));
        }
        (Run::Proposed(_), Event::CarriedOut { did }) => {
            let left = run.approved().count().saturating_sub(did);
            let replies = run.proposals().iter().filter(|proposal| proposal.advice == Advice::Reply).cloned().collect();
            *run = Run::Done { did, left, replies };
        }
        // An answer to an errand put aside, and a press on what has gone.
        (_, Event::Came { .. } | Event::Approve { .. } | Event::ApproveAll { .. } | Event::CarriedOut { .. }) => {}
    }
    Effect::None
}

impl Proposal {
    /// An answer is the person's to write: there is nothing of it to approve.
    fn approve(&mut self, approved: bool) {
        self.approved = approved && self.advice != Advice::Reply;
    }
}

impl Run {
    /// What is suggested, or waits for the person's answer still.
    pub(crate) fn proposals(&self) -> &[Proposal] {
        match self {
            Self::Proposed(proposals) | Self::Done { replies: proposals, .. } => proposals,
            Self::Idle | Self::Reading(_) | Self::Failed { .. } => &[],
        }
    }

    /// Those of them the person would have done.
    pub(crate) fn approved(&self) -> impl Iterator<Item = &Proposal> {
        self.proposals().iter().filter(|proposal| proposal.approved)
    }
}

#[cfg(test)]
mod tests;

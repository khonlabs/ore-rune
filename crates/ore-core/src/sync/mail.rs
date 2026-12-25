//! An account's mail in step with its server: what its passes read, by the scopes the server gives
//! ([`SyncScope`]), and what may be asked of them.
//!
//! A scope the server says changed, unasked (IMAP IDLE), is read next in a pass under way, or in a
//! short pass between full passes. Older mail the person asks for is read back the same way, a batch
//! at a time, before the pass's other scopes. A scope whose new mail is in, with much left to say of
//! old mail all the same, says the rest of it once every other has given its own new mail.

use jiff::Timestamp;

use super::{Effect, Job, Order, Pass, ServerError, Task};
use crate::{Rest, SyncScope};

/// Where keeping one account's mail in step with its server stands.
pub type State = super::State<MailTask>;

/// What happens to an account's mail syncing.
pub type Event = super::Event<MailTask>;

/// What may be asked of an account's mail syncing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The server said, unasked, that something changed in this scope: mail came or went, or a
    /// message's flags changed elsewhere (IMAP IDLE).
    Pushed(SyncScope),
    /// The person asked for mail in this scope older than the oldest it was read back to
    /// ([`MailStore::older_mail`](crate::MailStore::older_mail)): a batch of it is read next.
    Older(SyncScope),
}

/// What the worker is to read of an account's mail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetch {
    /// What changed in the scope since the store last read it.
    Sync(SyncScope),
    /// A batch of the mail in the scope older than the oldest the store read it back to.
    Older(SyncScope),
}

/// How reading a scope went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// A change set of it was applied, leaving `rest` to say
    /// ([`ChangeSet::rest`](crate::ChangeSet::rest)).
    Synced { rest: Rest },
    /// A change set of it named a mailbox the store doesn't know, and was refused.
    Unlisted,
}

/// What a pass over an account's mail does of its own: reading a scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MailTask {
    scope: SyncScope,
    way: Way,
    listing: Listing,
}

/// Which way a scope is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// On from where the store last read it up to: it may have new mail.
    On,
    /// On, its new mail being in: what it has left to say is of old mail, and waits for the others.
    Rest,
    /// Back: a batch of the mail older than the oldest it was read back to.
    Back,
}

/// How the mailboxes listed stand to what a read names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Listing {
    /// It named none the store didn't know.
    Known,
    /// It named one, and was refused: they are listed again before it is asked for once more.
    Again,
    /// They were listed again for it. One it still names that isn't among them fails it.
    Relisted,
}

impl State {
    /// Whether it reads `scope` back for older mail, now or later in the pass under way
    /// ([`Ask::Older`]).
    pub fn loads_older(&self, scope: &SyncScope) -> bool {
        self.tasks().any(|task| task.reads_back(scope))
    }
}

impl MailTask {
    fn new(scope: SyncScope, way: Way) -> Self {
        Self { scope, way, listing: Listing::Known }
    }

    fn reads_back(&self, scope: &SyncScope) -> bool {
        self.way == Way::Back && self.scope == *scope
    }
}

impl Task for MailTask {
    type Scope = SyncScope;
    type Ask = Ask;
    type Call = Fetch;
    type Answer = Answer;

    fn read(scope: SyncScope) -> Self {
        Self::new(scope, Way::On)
    }

    fn scope(&self) -> Option<&SyncScope> {
        match self.way {
            Way::On | Way::Rest => Some(&self.scope),
            Way::Back => None,
        }
    }

    fn effect(&self) -> Effect<Self> {
        match (self.listing, self.way) {
            (Listing::Again, _) => Effect::List { hurry: false },
            (Listing::Known | Listing::Relisted, Way::On | Way::Rest) => Effect::Do(Fetch::Sync(self.scope.clone())),
            (Listing::Known | Listing::Relisted, Way::Back) => Effect::Do(Fetch::Older(self.scope.clone())),
        }
    }

    fn plan(ask: Ask, pass: &mut Pass<Self>, under_way: Option<&Job<Self>>, _now: Timestamp) {
        match ask {
            Ask::Pushed(scope) => pass.read_again(scope),
            Ask::Older(scope) => {
                let mut tasks = under_way.into_iter().chain(&pass.plan).filter_map(Job::task);
                if !tasks.any(|task| task.reads_back(&scope)) {
                    pass.plan.push_front(Job::Task(Self::new(scope, Way::Back)));
                }
            }
        }
    }

    fn took(&self, result: Event, pass: &mut Pass<Self>) -> bool {
        let next = |listing| Job::Task(Self { listing, ..self.clone() });
        match (self.listing, result) {
            // One listed no more, gone or called otherwise by now, has nothing to be read.
            (Listing::Again, Event::Listed(scopes)) => {
                if scopes.contains(&self.scope) {
                    pass.plan.push_front(next(Listing::Relisted));
                }
            }
            (Listing::Known, Event::Did(Answer::Unlisted)) => pass.plan.push_front(next(Listing::Again)),
            (Listing::Relisted, Event::Did(Answer::Unlisted)) => {
                if let Some(scope) = self.scope() {
                    pass.skip(scope, ServerError::unlisted());
                }
            }
            (Listing::Known | Listing::Relisted, Event::Did(Answer::Synced { rest })) => match self.way {
                Way::On | Way::Rest => pass.read_rest(self, rest),
                // One batch of older mail at a time: the person asks again for more.
                Way::Back => {}
            },
            _ => return false,
        }
        true
    }
}

impl Pass<MailTask> {
    /// Whether it plans to read a scope on that may have new mail yet, of those `of` picks.
    fn plans_new(&self, of: impl Fn(&SyncScope) -> bool) -> bool {
        self.plan.iter().filter_map(Job::task).any(|task| task.way == Way::On && of(&task.scope))
    }

    /// Reads `scope` as the server said it changed, once every other scope planned has given its new
    /// mail: unless this pass plans to already.
    fn read_again(&mut self, scope: SyncScope) {
        if self.plans_new(|planned| *planned == scope) {
            return;
        }
        // Planned for the rest of its old mail alone, it goes before that of the others now.
        self.plan.retain(|job| job.scope() != Some(&scope));
        let rest = self.plan.iter().position(|job| job.task().is_some_and(|task| task.way == Way::Rest));
        self.plan.insert(rest.unwrap_or(self.plan.len()), Job::Task(MailTask::read(scope)));
    }

    /// Reads on the scope `task` read, which left `rest` to say. However much that is, what the person
    /// asked for meanwhile comes before it: the older mail they scrolled to, and, once each scope has
    /// given its new mail, what is to be handed over.
    fn read_rest(&mut self, task: &MailTask, rest: Rest) {
        let has_new = match rest {
            Rest::Nothing => return self.has_read(&task.scope),
            Rest::Refused(why) => return self.skip(&task.scope, why),
            Rest::Old => false,
            Rest::New => true,
        };
        if !self.plans_new(|_| true) {
            self.order = Order::HandOverFirst;
        }
        if has_new {
            let asked = self.plan.iter().take_while(|job| job.is_asked()).count();
            self.plan.insert(asked, Job::Task(MailTask { way: Way::On, ..task.clone() }));
        // Planned already, as the server said meanwhile that it changed, it is read on for that.
        } else if !self.plan.iter().any(|job| job.scope() == Some(&task.scope)) {
            self.plan.push_back(Job::Task(MailTask { way: Way::Rest, ..task.clone() }));
        }
    }
}

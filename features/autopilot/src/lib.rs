//! Autopilot: the assistant goes through the newest mail in the inbox and suggests what to do
//! with each conversation, and the person approves what they want of it. Nothing happens until
//! they do, all of it happens at once, and ⌘Z takes all of it back; mail is only ever filed,
//! flagged, read or put off, never thrown away or sent ([`ore_ai::autopilot`]). What waits for
//! the person's own answer it points out, with the way to have one drafted.
//!
//! It works in a pane beside the mail, so a suggestion can be checked against what it is about
//! with a press. How a run stands, from the errand to what came of it, is [`run`]'s.

#![forbid(unsafe_code)]

mod page;
mod run;

use std::collections::HashSet;

use ore_ai::autopilot::{Advice, Errand, suggestions};
use ore_ai::{AskId, Failure, Numbers, Offer, Reading, Setup, Source};
use ore_core::later::Snooze;
use ore_core::{Action, MailIntent, MailStore, MailboxId, MailboxRole, Message, MessageId, Scope};
use ore_ui::{Scheme, format};
use rune::{El, Image, TextEdit};

use run::{Effect, Event, Going, Proposal, Run};

/// What the autopilot needs from the app that embeds it.
pub trait AutopilotHost: 'static {
    fn store(&self) -> &MailStore;
    fn autopilot(&self) -> &Autopilot;
    fn autopilot_mut(&mut self) -> &mut Autopilot;
    /// The assistant as the person set it up.
    fn assistant(&self) -> &Setup;
    /// Opens Settings on AI, for the person to finish setting the assistant up.
    fn set_up_assistant(&mut self);
    /// The mailbox the person is in: its mail is gone through where it is an inbox.
    fn scope(&self) -> Scope;
    /// Asks the model for suggestions off the UI thread, as the request it gives back: reads what
    /// the messages say, and hands over the answer with [`suggested`].
    fn suggest(&mut self, wanted: Wanted) -> AskId;
    /// Stops working on `ask`: nothing more of it is handed back.
    fn stop(&mut self, ask: AskId);
    /// Does all of `changes`, as one the person can take back.
    fn carry_out(&mut self, changes: Vec<MailIntent>);
    /// Shows `message` in the reader.
    fn open(&mut self, message: MessageId);
    /// Opens `message` and has the assistant draft an answer to it.
    fn reply(&mut self, message: MessageId);
    /// The logo of who writes from `email`, once there is one.
    fn logo(&self, email: &str) -> Option<&Image>;
}

/// An errand for the model, and the mail it goes through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wanted {
    /// The messages the model reads, numbered. The host writes them out once it has read what
    /// each says.
    pub reading: Reading,
    /// What is asked, all but the mail written out.
    pub errand: Errand,
}

/// The autopilot's own state, one for the window.
#[derive(Debug, Default)]
pub struct Autopilot {
    /// What the person types to have it look for.
    field: TextEdit,
    /// The mail it goes through, where the person picked some: the newest in the inbox else.
    about: Vec<Source>,
    run: Run,
}

/// Puts the keyboard in the field, to say what to look for, where nothing was suggested yet.
pub fn focus<H: AutopilotHost>(host: &mut H) {
    let autopilot = host.autopilot_mut();
    autopilot.field.focused = matches!(autopilot.run, Run::Idle);
}

/// Has the next errand go through `about`, what the person picked, rather than the inbox. What
/// was suggested for other mail goes.
pub fn look_at<H: AutopilotHost>(host: &mut H, about: Vec<Source>) {
    if host.autopilot().about != about {
        step(host, Event::Leave);
        host.autopilot_mut().about = about;
    }
}

/// The inbox whose mail is gone through: the one the person is in, else every account's.
fn inbox<H: AutopilotHost>(host: &H) -> Scope {
    match host.scope() {
        Scope::Mailbox(id) if is_inbox(host.store(), id) => Scope::Mailbox(id),
        _ => Scope::AllInboxes,
    }
}

fn is_inbox(store: &MailStore, mailbox: MailboxId) -> bool {
    store.mailbox(mailbox).is_some_and(|mailbox| mailbox.role == MailboxRole::Inbox)
}

/// The mail an errand goes through; none where the inbox is empty.
fn sources<H: AutopilotHost>(host: &H) -> Vec<Source> {
    let about = &host.autopilot().about;
    if about.is_empty() { Source::newest(host.store(), inbox(host)).into_iter().collect() } else { about.clone() }
}

/// Goes through the mail for `errand`, in the person's words.
pub fn begin<H: AutopilotHost>(host: &mut H, errand: &str) {
    let errand = errand.trim();
    if host.assistant().offer() != Offer::Ready {
        return host.set_up_assistant();
    }
    let (store, setup, now) = (host.store(), host.assistant(), format::now());
    let mut numbers = Numbers::default();
    let reading = ore_ai::read(store, &sources(host), &mut numbers, now, &format::zone());
    if errand.is_empty() || reading.is_empty() || matches!(host.autopilot().run, Run::Reading(_)) {
        return;
    }
    let conversations = conversations(store, reading.messages());
    let wanted = Wanted {
        reading,
        errand: Errand {
            mail: String::new(),
            asked: errand.to_owned(),
            answer_in: setup.language,
            today: format::long_date(now),
            later: Snooze::offered(now, &format::zone()).into_iter().map(|(snooze, _)| snooze).collect(),
        },
    };
    let ask = host.suggest(wanted);
    host.autopilot_mut().field.replace_text(String::new());
    step(host, Event::Asked(Going { ask, errand: errand.to_owned(), numbers, conversations }));
}

/// The conversations `messages` are of, each by all its messages as it stands.
fn conversations(store: &MailStore, messages: impl Iterator<Item = MessageId>) -> Vec<Vec<MessageId>> {
    let mut seen = HashSet::new();
    let first = messages.filter(|&id| store.message(id).is_some_and(|message| seen.insert(message.thread)));
    first.map(|message| store.conversation_at(message)).collect()
}

/// The model's whole answer to `ask`, or why there is none. True when what the pane shows
/// changed: an answer no errand waits for changes nothing.
pub fn suggested<H: AutopilotHost>(host: &mut H, ask: AskId, answer: Result<String, Failure>) -> bool {
    let Run::Reading(going) = &host.autopilot().run else { return false };
    if going.ask != ask {
        return false;
    }
    let proposed = answer.map(|answer| proposals(host.store(), going, &answer));
    step(host, Event::Came { ask, proposed });
    true
}

/// What `answer` suggests for the mail `going` went through: one to a conversation, in the order
/// the person reads them, none for mail gone since or a time there is no putting off to.
fn proposals(store: &MailStore, going: &Going, answer: &str) -> Vec<Proposal> {
    let mut threads = HashSet::new();
    let mut proposals: Vec<Proposal> = Vec::new();
    for suggestion in suggestions(answer) {
        let Some(message) = going.numbers.message(suggestion.number).and_then(|id| store.message(id)) else { continue };
        let conversation = going.conversations.iter().find(|conversation| conversation.contains(&message.id));
        let Some(conversation) = conversation.filter(|_| stands(suggestion.advice)) else { continue };
        if !threads.insert(message.thread) {
            continue;
        }
        proposals.push(Proposal {
            message: message.id,
            conversation: conversation.clone(),
            advice: suggestion.advice,
            why: suggestion.why,
            approved: suggestion.advice != Advice::Reply,
        });
    }
    proposals.sort_by_key(|proposal| Advice::ALL.iter().position(|advice| *advice == proposal.advice));
    proposals
}

/// Moves the run on by `event`, and does what comes of it.
fn step<H: AutopilotHost>(host: &mut H, event: Event) {
    match run::step(&mut host.autopilot_mut().run, event) {
        Effect::None => {}
        Effect::Stop(ask) => host.stop(ask),
    }
}

/// Does what the person approved, as one change, and says what came of it.
fn carry_out<H: AutopilotHost>(host: &mut H) {
    let Changes { intents, conversations } = changes(host.store(), host.autopilot().run.approved());
    if !intents.is_empty() {
        host.carry_out(intents);
    }
    step(host, Event::CarriedOut { did: conversations });
}

/// What doing some proposals comes to.
#[derive(Debug, Default)]
struct Changes {
    /// An intent to each thing done.
    intents: Vec<MailIntent>,
    /// How many conversations they change.
    conversations: usize,
}

/// What doing `proposals` changes, on the mail each is about: what is true already is left out, and
/// so is mail to put off to a time that has come since.
fn changes<'a>(store: &MailStore, proposals: impl Iterator<Item = &'a Proposal>) -> Changes {
    let proposals: Vec<&Proposal> = proposals.collect();
    let mut changes = Changes::default();
    for advice in Advice::ALL {
        let Some(action) = action(advice) else { continue };
        let of = proposals.iter().filter(|proposal| proposal.advice == advice);
        let changed: Vec<Vec<MessageId>> =
            of.map(|proposal| changed(store, proposal)).filter(|messages| !messages.is_empty()).collect();
        if !changed.is_empty() {
            changes.conversations += changed.len();
            changes.intents.push(MailIntent::new(action, changed.concat()));
        }
    }
    changes
}

/// What doing `advice` now is. None for an answer, which is the person's to write, and for a time
/// there is no putting mail off to any more.
fn action(advice: Advice) -> Option<Action> {
    match advice {
        Advice::Reply => None,
        Advice::Flag => Some(Action::Flag(true)),
        Advice::Later(snooze) => snooze.at(format::now(), &format::zone()).map(|until| Action::Snooze { until }),
        Advice::Read => Some(Action::MarkRead(true)),
        Advice::Archive => Some(Action::Archive),
    }
}

/// Whether `advice` is any now: putting mail off to a time that has come is none.
fn stands(advice: Advice) -> bool {
    advice == Advice::Reply || action(advice).is_some()
}

/// The messages of the conversation `proposal` is for that doing it changes: what lies in the
/// inbox, for what takes it out of there; what is unread; the one it was given by alone, for a flag.
fn changed(store: &MailStore, proposal: &Proposal) -> Vec<MessageId> {
    let in_inbox = |message: &Message| message.mailboxes.iter().any(|&mailbox| is_inbox(store, mailbox));
    let changes = |message: &Message| match proposal.advice {
        Advice::Reply => false,
        Advice::Flag => message.id == proposal.message && !message.is_flagged(),
        Advice::Read => !message.is_read(),
        Advice::Later(_) | Advice::Archive => in_inbox(message),
    };
    let conversation = proposal.conversation.iter().filter_map(|&id| store.message(id));
    conversation.filter(|message| changes(message)).map(|message| message.id).collect()
}

/// The addresses of the senders whose faces the pane shows, for the host to have their logos
/// ready ([`AutopilotHost::logo`]).
pub fn faces<H: AutopilotHost>(host: &H) -> Vec<&str> {
    let (store, run) = (host.store(), &host.autopilot().run);
    run.proposals()
        .iter()
        .filter_map(|it| store.message(it.message))
        .map(|message| message.from.email.as_str())
        .collect()
}

/// The pane's page.
pub fn view<H: AutopilotHost>(host: &H, scheme: &Scheme) -> El {
    page::view(host, scheme)
}

#[cfg(test)]
mod tests;

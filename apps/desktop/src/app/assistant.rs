//! The assistant: an AI provider the person reaches with their own key. Ore asks it to sum up and
//! translate the conversation open in the reader, to write in the composer, to answer in the chat
//! beside the mail and to describe how the person writes; Settings chooses the provider, keeps
//! its key and lists its models ([`ore_ai`]).
//!
//! The window never waits on a provider, nor on the credential store, which can take as long as
//! the person takes to unlock it: workers of their own keep and forget keys, list models and ask,
//! a few at once, each request answered by its id to what asked it. A key is read from the store
//! for each request, on the worker, and never kept in the window: the setup there holds only
//! whether one is kept, as the preferences remember it, and for a compatible server which one it was
//! saved for, as it goes to no other. A request that should go with a key and finds none says so, and
//! Settings asks for one again.
//!
//! An answer is heard as the model writes it. The chat beside the mail shows it as it comes
//! ([`Assistant::written`]) and can leave it off ([`Assistant::stop`]): the worker then lets the
//! connection go, and the provider stops writing. A question the chat asks waits first for the
//! mail it is about to be read, and the files the person added from it, and a style to learn for
//! the mail the person sent ([`reads`]).
//!
//! A run that must leave the person's own alone (the demo, the scenes, tests) keeps its keys in
//! memory and reaches no provider ([`Offline`]).

mod coming;
mod reads;

use std::collections::HashMap;
use std::sync::Arc;

use ore_ai::{
    AskId, Call, Change, Endpoint, Failure, Language, Listening, Method, Provider, Ready, Setup, Task,
    as_far_as_it_goes,
};
use ore_core::{AccountId, MessageId, Secret};
use ore_feature_assistant::{self as chat, Asked};
use ore_feature_composer as composer;
use ore_feature_reader as reader;
use ore_feature_settings::{self as settings, Page, Unlearned};
use ore_keychain::Vault;
use ore_net::{FetchError, Http, Request, Response, THINKING};

use super::App;
use super::prefs::Preference;
use super::wake::Wake;
use super::workers::Workers;
use coming::Coming;
use reads::Reads;

/// The most requests at the providers and the credential store at once: a summary, a draft and
/// the models listed, say.
const AT_ONCE: usize = 3;

/// What an answer is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// The summary of the conversation open in the reader.
    Summary,
    /// A message of it said in the person's language.
    Translation,
    /// What a composer's assistant writes.
    Writing,
    /// An answer in the chat beside the mail.
    Chat,
    /// How the person writes, described from mail they sent.
    Style,
}

impl Purpose {
    /// Whether the person can leave an answer for it off while it is written: a worker then
    /// lets the connection go.
    fn can_stop(self) -> bool {
        matches!(self, Self::Chat | Self::Style)
    }
}

enum Job {
    Ask {
        ask: AskId,
        purpose: Purpose,
        ready: Ready,
        task: Box<Task>,
        coming: Arc<Coming>,
    },
    /// List the models `provider` offers at `endpoint`, with the key Ore keeps for it where `keyed`.
    List {
        ask: AskId,
        provider: Provider,
        endpoint: Endpoint,
        keyed: bool,
    },
    /// Keep `key` for `provider`, or forget the one it has for `None`: `changes` are what that makes of
    /// the setup once it is done.
    Key {
        provider: Provider,
        key: Option<Secret>,
        changes: Vec<Change>,
    },
}

/// What a worker did.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Done {
    /// `provider`'s answer to request `ask`.
    Answered { ask: AskId, purpose: Purpose, provider: Provider, answer: Result<String, Failure> },
    /// The models `provider` offers, as request `ask` listed them.
    Listed { ask: AskId, provider: Provider, listed: Result<Vec<String>, Failure> },
    /// `provider`'s key kept or forgotten, which makes `changes` to the setup; or why it wasn't.
    Keyed { provider: Provider, done: Result<Vec<Change>, Failure> },
}

impl Done {
    /// The provider whose key was to go with a request, and wasn't in the credential store.
    fn keyless(&self) -> Option<Provider> {
        match self {
            Self::Answered { provider, answer: Err(Failure::NoKey), .. }
            | Self::Listed { provider, listed: Err(Failure::NoKey), .. } => Some(*provider),
            _ => None,
        }
    }
}

/// The window's side of the assistant: how it is set up, and its workers.
pub(crate) struct Assistant {
    setup: Setup,
    workers: Workers<Job, Done>,
    /// The last request's id.
    asked: u64,
    /// The requests waiting for their mail to be read: the chat's questions, and styles to learn.
    reads: Reads,
    /// The answers being written that the person can leave off, by their requests, each with
    /// what it is for.
    coming: HashMap<AskId, (Purpose, Arc<Coming>)>,
    wake: Wake,
}

impl Assistant {
    /// The assistant as `setup` says, reaching its providers through `http` with the keys `vault`
    /// keeps, waking the window through `wake` with what its workers do.
    pub(crate) fn new(setup: Setup, http: Arc<dyn Http>, vault: Arc<dyn Vault>, wake: Wake) -> Self {
        let heard = wake.clone();
        let workers = Workers::new("ore-ai", AT_ONCE, wake.clone(), move |job| run(&*http, &*vault, &heard, job));
        Self { setup, workers, asked: 0, reads: Reads::default(), coming: HashMap::new(), wake }
    }

    pub(crate) fn setup(&self) -> &Setup {
        &self.setup
    }

    /// Asks the provider chosen for `task`, for `purpose`; one not ready answers that at once.
    pub(crate) fn ask(&mut self, purpose: Purpose, task: Task) -> AskId {
        let ask = self.next();
        self.send(ask, purpose, task);
        ask
    }

    /// Asks the chat's question `asked` once the mail it is about is read
    /// ([`App::read_for_chat`]).
    pub(crate) fn ask_about(&mut self, asked: Asked) -> AskId {
        let ask = self.next();
        self.reads.add(ask, asked);
        // A question about no mail, or mail read already, goes with the next look.
        self.wake.wake();
        ask
    }

    /// Learns how the person writes from `messages`, mail they sent, once it is read
    /// ([`App::read_for_assistant`]).
    pub(crate) fn learn_style(&mut self, messages: Vec<MessageId>) -> AskId {
        let ask = self.next();
        self.reads.add_style(ask, messages);
        // Mail read already, or none at all, is settled with the next look.
        self.wake.wake();
        ask
    }

    /// Stops working on `ask`, a question of the chat's or a style being learned: one waiting
    /// for its mail never goes, and an answer being written is left off. Nothing more of it is
    /// handed to what asked.
    pub(crate) fn stop(&mut self, ask: AskId) {
        self.reads.drop(ask);
        if let Some((_, coming)) = self.coming.remove(&ask) {
            coming.stop();
        }
    }

    /// What the model wrote of each of the chat's answers since the last look.
    pub(crate) fn written(&self) -> Vec<(AskId, String)> {
        let chats = self.coming.iter().filter(|(_, (purpose, _))| *purpose == Purpose::Chat);
        let written = chats.map(|(&ask, (_, coming))| (ask, coming.take()));
        written.filter(|(_, more)| !more.is_empty()).collect()
    }

    /// Asks the provider chosen for `task`, as request `ask`.
    fn send(&mut self, ask: AskId, purpose: Purpose, task: Task) {
        match self.setup.ready() {
            Some(ready) => {
                let coming = Arc::new(Coming::default());
                if purpose.can_stop() {
                    self.coming.insert(ask, (purpose, coming.clone()));
                }
                self.start(Job::Ask { ask, purpose, ready, task: Box::new(task), coming });
            }
            None => {
                let provider = self.setup.provider.unwrap_or(Provider::OpenAi);
                self.workers.answer(Done::Answered { ask, purpose, provider, answer: Err(Failure::NotSetUp) });
            }
        }
    }

    /// Lists the models `provider`, at `endpoint`, offers.
    pub(crate) fn list(&mut self, provider: Provider, endpoint: Endpoint) -> AskId {
        let ask = self.next();
        self.start(Job::List { ask, provider, endpoint, keyed: self.setup.has_key(provider) });
        ask
    }

    /// Keeps `key` for `provider`, as it is set up now, in place of any kept before.
    pub(crate) fn keep(&self, provider: Provider, key: Secret) {
        self.start(Job::Key { provider, key: Some(key), changes: self.setup.keeping_key(provider) });
    }

    /// Forgets `provider`'s key.
    pub(crate) fn forget(&self, provider: Provider) {
        self.start(Job::Key { provider, key: None, changes: vec![Change::Key(provider, false)] });
    }

    /// What the workers did since the last look; nothing more comes of what they answered.
    pub(crate) fn done(&mut self) -> Vec<Done> {
        let done: Vec<Done> = self.workers.finished().collect();
        for done in &done {
            if let Done::Answered { ask, .. } = done {
                self.coming.remove(ask);
            }
        }
        done
    }

    /// Whether every request has come back and been looked at, and no question waits for its
    /// mail.
    pub(crate) fn is_idle(&self) -> bool {
        self.workers.is_idle() && self.reads.is_empty()
    }

    fn next(&mut self) -> AskId {
        self.asked += 1;
        AskId(self.asked)
    }

    /// Hands `job` to a worker; when none can start, it fails with the next look.
    fn start(&self, job: Job) {
        if let Err(job) = self.workers.ask(job) {
            self.workers.answer(unstarted(job));
        }
    }
}

/// What came of `job`, which no worker could start.
fn unstarted(job: Job) -> Done {
    let why = "Ore couldn’t start asking".to_owned();
    match job {
        Job::Ask { ask, purpose, ready, .. } => {
            Done::Answered { ask, purpose, provider: ready.provider, answer: Err(Failure::Unreachable(why)) }
        }
        Job::List { ask, provider, .. } => Done::Listed { ask, provider, listed: Err(Failure::Unreachable(why)) },
        Job::Key { provider, key: Some(_), .. } => Done::Keyed { provider, done: Err(Failure::KeyUnsaved(why)) },
        Job::Key { provider, key: None, .. } => Done::Keyed { provider, done: Err(Failure::KeyUnremoved(why)) },
    }
}

/// Does `job` on a worker, waking the window through `wake` as an answer is written.
fn run(http: &dyn Http, vault: &dyn Vault, wake: &Wake, job: Job) -> Done {
    match job {
        Job::Ask { ask, purpose, ready, task, coming } => {
            let answer = key(vault, ready.provider, ready.keyed).and_then(|key| {
                let call = ore_ai::ask(&ready, key.as_ref(), &task.prompt());
                let mut listening = Listening::new(ready.provider);
                let status = http
                    .listen(&request(call), &mut |heard| {
                        let more = listening.hear(heard);
                        if !more.is_empty() {
                            coming.wrote(&more);
                            wake.wake();
                        }
                        !coming.is_stopped()
                    })
                    .map_err(unreached)?;
                listening.end(status)
            });
            Done::Answered { ask, purpose, provider: ready.provider, answer }
        }
        Job::List { ask, provider, endpoint, keyed } => {
            let listed = key(vault, provider, keyed).and_then(|key| {
                let (status, body) = send(http, ore_ai::list_models(provider, &endpoint, key.as_ref()))?;
                ore_ai::models(provider, status, &body)
            });
            Done::Listed { ask, provider, listed }
        }
        Job::Key { provider, key, changes } => {
            let done = match key {
                Some(key) => vault.keep(provider.name(), &key).map_err(|err| Failure::KeyUnsaved(err.to_string())),
                None => vault.forget(provider.name()).map_err(|err| Failure::KeyUnremoved(err.to_string())),
            };
            Done::Keyed { provider, done: done.map(|()| changes) }
        }
    }
}

/// The key `provider` is asked with, where Ore keeps one for it, `keyed`: a server it keeps none for
/// is asked without, and the store isn't opened.
fn key(vault: &dyn Vault, provider: Provider, keyed: bool) -> Result<Option<Secret>, Failure> {
    if !keyed {
        return Ok(None);
    }
    let kept = vault.secret(provider.name()).map_err(|err| Failure::KeyUnread(err.to_string()))?;
    kept.map(Some).ok_or(Failure::NoKey)
}

/// Makes `call` through `http`: the status it was answered with, and the answer.
fn send(http: &dyn Http, call: Call) -> Result<(u16, Vec<u8>), Failure> {
    let Response { status, body, .. } = http.send(&request(call)).map_err(unreached)?;
    Ok((status, body))
}

/// `call` as the request the web is asked with.
fn request(call: Call) -> Request {
    let method = match call.method {
        Method::Get => ore_net::Method::Get,
        Method::Post => ore_net::Method::Post,
    };
    Request { headers: call.headers, body: call.body, ..Request::new(method, call.url) }.quiet_for(THINKING)
}

fn unreached(err: FetchError) -> Failure {
    match err {
        FetchError::NotSecure => {
            Failure::Unreachable("Ore asks only over https, or plain http on this computer".to_owned())
        }
        FetchError::Status(status) => Failure::Refused(format!("it answered {status}")),
        FetchError::TooLarge => Failure::Garbled,
        FetchError::Unreachable(why) => Failure::Unreachable(why),
        FetchError::Unanswered(why) => Failure::Unanswered(why),
    }
}

/// Where no provider may be reached: the demo, the scenes and tests.
pub(crate) struct Offline;

impl Http for Offline {
    fn send(&self, _: &Request) -> Result<Response, FetchError> {
        Err(FetchError::Unreachable("the demo reaches no web service".to_owned()))
    }
}

impl App {
    /// Takes in `change`, made in Settings, and keeps it for the next launch. True when it
    /// changed anything.
    pub(crate) fn change_ai(&mut self, change: Change) -> bool {
        let changed = self.assistant.setup.apply(change.clone());
        if changed {
            if matches!(change, Change::Endpoint(_)) {
                // Ahead of the new address, which server the key is for: an earlier Ore didn't keep
                // that, and the key would read as the new one's.
                let server = self.assistant.setup.key_server().to_owned();
                self.preferences.keep(Preference::Ai(Change::KeyServer(server)));
            }
            self.preferences.keep(Preference::Ai(change));
        }
        changed
    }

    /// The language the person reads in, which mail is translated into: the one they named in
    /// Settings, else the first of their system's that the assistant knows, else English.
    pub(crate) fn reads_in(&self) -> Language {
        self.assistant.setup.language.or(self.system_language).unwrap_or(Language::English)
    }

    /// Opens Settings on AI, for the person to finish setting the assistant up.
    pub(crate) fn set_up_assistant(&mut self) {
        self.settings.open();
        self.settings.show(Page::Ai);
    }

    /// Learns how the person writes from account `id`, from the newest mail they sent from it,
    /// as the request it gives back.
    pub(crate) fn learn_style(&mut self, id: AccountId) -> AskId {
        let sent = ore_ai::style::sent(&self.store, id);
        self.assistant.learn_style(sent)
    }

    /// The bodies wanted for the assistant's requests that wait for their mail, beside those the
    /// reader shows.
    pub(crate) fn read_for_assistant(&self) -> Vec<MessageId> {
        self.assistant.reads.wanted()
    }

    /// Writes down what the bodies that came for the assistant's requests say. True when any had
    /// come, so others are wanted now.
    pub(crate) fn take_read_for_assistant(&mut self) -> bool {
        self.assistant.reads.take(&self.bodies)
    }

    /// Takes in what the assistant's workers did at `now`, each answer to what asked it and a key
    /// kept or forgotten into the setup, then lists the models Settings wants listed. Listed
    /// after, so a key taken in lists the models with it in the same look: one look later, the
    /// window could rest in between, nothing at work, until something else woke it. The chat
    /// follows what is chosen, its questions and the styles to learn go once their mail is read,
    /// its answers show as they are written, and its chats that changed go to the disk. True
    /// when what shows changed.
    pub(crate) fn poll_assistant(&mut self, now: f64) -> bool {
        let mut changed = chat::follow(self);
        self.read_files_for_assistant();
        for ready in self.assistant.reads.ready(&self.store) {
            changed |= self.ask_with(ready);
        }
        for (ask, more) in self.assistant.written() {
            changed |= chat::wrote(self, ask, &more);
        }
        for done in self.assistant.done() {
            changed |= self.take_answer(done, now);
        }
        changed |= self.list_models();
        self.keep_chats();
        changed
    }

    /// Asks what waited for the mail it is about, now `ready`. True when what the window shows changed.
    fn ask_with(&mut self, ready: reads::Ready) -> bool {
        match ready {
            reads::Ready::Chat { ask, task, left_out } => {
                self.assistant.send(ask, Purpose::Chat, task);
                chat::sent(self, ask, left_out)
            }
            reads::Ready::Style { ask, samples: Some(samples) } => {
                self.assistant.send(ask, Purpose::Style, Task::LearnStyle { samples });
                false
            }
            reads::Ready::Style { ask, samples: None } => settings::style_learned(self, ask, Err(Unlearned::TooFew)),
        }
    }

    /// Hands what came of a request to whoever asked it. True when what the window shows changed.
    fn take_answer(&mut self, done: Done, now: f64) -> bool {
        let keyless = done.keyless().is_some_and(|provider| settings::key_missing(self, provider));
        let changed = match done {
            Done::Answered { ask, purpose, answer, .. } => match purpose {
                Purpose::Summary => reader::summarized(self, ask, as_far_as_it_goes(answer)),
                Purpose::Translation => reader::translated(self, ask, as_far_as_it_goes(answer)),
                Purpose::Writing => composer::assisted(self, ask, answer, now),
                Purpose::Chat => chat::answered(self, ask, as_far_as_it_goes(answer)),
                Purpose::Style => {
                    settings::style_learned(self, ask, as_far_as_it_goes(answer).map_err(Unlearned::Failed))
                }
            },
            Done::Listed { ask, listed, .. } => settings::models_listed(self, ask, listed),
            Done::Keyed { provider, done } => {
                let kept = done.map(|changes| {
                    for change in changes {
                        self.change_ai(change);
                    }
                });
                settings::key_kept(self, provider, kept);
                true
            }
        };
        changed | keyless
    }

    /// Asks for the models of the provider Settings shows, where it wants them. True when it does: the
    /// page, shown, says they are loading.
    fn list_models(&mut self) -> bool {
        let Some(provider) = settings::wants_models(self) else { return false };
        let Ok(endpoint) = self.assistant.setup.reachable(provider) else { return false };
        let ask = self.assistant.list(provider, endpoint);
        self.settings.ai_mut().models_sent(ask);
        true
    }

    /// Has the disk read the files of the chat's questions whose mail is now read. What changed
    /// in the mail is saved first, so the disk, doing its jobs in order, finds the files of a
    /// message that only just came.
    fn read_files_for_assistant(&mut self) {
        let wanted = self.assistant.reads.files_wanted();
        if wanted.is_empty() {
            return;
        }
        self.save_changes();
        for (ask, files) in wanted {
            if !self.disk.read_files(ask, files) {
                self.files_read_for_assistant(ask, Vec::new());
            }
        }
    }

    /// Takes in what the disk read of the files of the chat's question `ask`, and says which it
    /// couldn't: the question goes without them, with this look.
    pub(crate) fn files_read_for_assistant(&mut self, ask: AskId, data: Vec<Option<Arc<[u8]>>>) {
        let left_out = self.assistant.reads.files_read(ask, data);
        match left_out.as_slice() {
            [] => {}
            [one] => self.tell(format!(
                "Couldn’t give the assistant {one}: the file isn’t on this computer, or isn’t what its mail says it is."
            )),
            several => self.tell(format!(
                "Couldn’t give the assistant {} files: they aren’t on this computer, or aren’t what their mail says they are.",
                several.len()
            )),
        }
    }

    /// Has the disk keep the chats with the assistant that changed since this was last asked, and
    /// forget those that are gone.
    pub(crate) fn keep_chats(&mut self) {
        let changes = self.assistant_panel.take_changes();
        self.disk.keep_chats(changes);
    }
}

#[cfg(test)]
mod tests;

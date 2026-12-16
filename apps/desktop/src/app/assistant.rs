//! The assistant: an AI provider the person reaches with their own key. Ore asks it to sum up and
//! translate the conversation open in the reader, to write in the composer, to answer in the chat
//! beside the mail and to describe how the person writes; Settings chooses the provider, keeps
//! its key and lists its models ([`ore_ai`]).
//!
//! The window never waits on a provider, nor on the credential store, which can take as long as
//! the person takes to unlock it: workers of their own keep and forget keys, list models and ask,
//! a few at once, each request answered by its id to what asked it. A key is read from the store
//! for each request, on the worker, and never kept in the window: the setup there holds only
//! whether one is kept, as the preferences remember it. A provider that finds no key for it says
//! so, and Settings asks for one again.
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

use ore_ai::{AskId, Call, Change, Endpoint, Failure, Language, Listening, Method, Provider, Ready, Setup, Task};
use ore_core::{AccountId, MessageId, Secret};
use ore_feature_assistant::{self as chat, Asked};
use ore_feature_autopilot::{self as autopilot, Wanted};
use ore_feature_composer as composer;
use ore_feature_reader as reader;
use ore_feature_settings::{self as settings, Page, Unlearned};
use ore_keychain::Vault;
use ore_net::{FetchError, Http, Request, Response};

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
    /// What the autopilot suggests doing with the inbox.
    Suggestions,
    /// How the person writes, described from mail they sent.
    Style,
}

impl Purpose {
    /// Whether the person can leave an answer for it off while it is written: a worker then
    /// lets the connection go.
    fn can_stop(self) -> bool {
        matches!(self, Self::Chat | Self::Suggestions | Self::Style)
    }
}

enum Job {
    Ask { ask: AskId, purpose: Purpose, ready: Ready, task: Box<Task>, coming: Arc<Coming> },
    List { ask: AskId, provider: Provider, endpoint: Endpoint },
    Keep { ask: AskId, provider: Provider, key: Secret },
    Forget { ask: AskId, provider: Provider },
}

/// What a worker did.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Done {
    /// `provider`'s answer to request `ask`.
    Answered { ask: AskId, purpose: Purpose, provider: Provider, answer: Result<String, Failure> },
    /// The models a provider offers, as request `ask` listed them.
    Listed { ask: AskId, listed: Result<Vec<String>, Failure> },
    /// `provider`'s key kept (`kept`) or forgotten, as request `ask`.
    Keyed { ask: AskId, provider: Provider, kept: bool, done: Result<(), Failure> },
}

/// The window's side of the assistant: how it is set up, and its workers.
pub(crate) struct Assistant {
    setup: Setup,
    workers: Workers<Job, Done>,
    /// The last request's id.
    asked: u64,
    /// How many requests the workers are at.
    working: usize,
    /// What came of requests no worker could start, for the next look.
    unstarted: Vec<Done>,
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
        Self {
            setup,
            workers,
            asked: 0,
            working: 0,
            unstarted: Vec::new(),
            reads: Reads::default(),
            coming: HashMap::new(),
            wake,
        }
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

    /// Asks the model for the suggestions `wanted` once the mail they are for is read
    /// ([`App::read_for_assistant`]).
    pub(crate) fn suggest(&mut self, wanted: Wanted) -> AskId {
        let ask = self.next();
        self.reads.add_errand(ask, wanted);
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

    /// Stops working on `ask`, a question of the chat's, an errand of the autopilot's or a style
    /// being learned: one waiting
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
                self.came(Done::Answered { ask, purpose, provider, answer: Err(Failure::NotSetUp) });
            }
        }
    }

    /// Lists the models `provider`, at `endpoint`, offers.
    pub(crate) fn list(&mut self, provider: Provider, endpoint: Endpoint) -> AskId {
        let ask = self.next();
        self.start(Job::List { ask, provider, endpoint });
        ask
    }

    /// Keeps `key` for `provider`, in place of any kept before.
    pub(crate) fn keep(&mut self, provider: Provider, key: Secret) -> AskId {
        let ask = self.next();
        self.start(Job::Keep { ask, provider, key });
        ask
    }

    /// Forgets `provider`'s key.
    pub(crate) fn forget(&mut self, provider: Provider) -> AskId {
        let ask = self.next();
        self.start(Job::Forget { ask, provider });
        ask
    }

    /// What the workers did since the last look.
    pub(crate) fn done(&mut self) -> Vec<Done> {
        let mut done = std::mem::take(&mut self.unstarted);
        let finished: Vec<Done> = self.workers.finished().collect();
        self.working -= finished.len();
        done.extend(finished);
        done
    }

    /// Whether every request has come back and been looked at, and no question waits for its
    /// mail.
    pub(crate) fn is_idle(&self) -> bool {
        self.working == 0 && self.unstarted.is_empty() && self.reads.is_empty()
    }

    fn next(&mut self) -> AskId {
        self.asked += 1;
        AskId(self.asked)
    }

    /// Hands `job` to a worker; when none can start, it fails with the next look.
    fn start(&mut self, job: Job) {
        match self.workers.ask(job) {
            Ok(()) => self.working += 1,
            Err(job) => self.came(unstarted(job)),
        }
    }

    fn came(&mut self, done: Done) {
        self.unstarted.push(done);
        self.wake.wake();
    }
}

/// What came of `job`, which no worker could start.
fn unstarted(job: Job) -> Done {
    let why = || Failure::Unreachable("Ore couldn’t start asking".to_owned());
    match job {
        Job::Ask { ask, purpose, ready, .. } => {
            Done::Answered { ask, purpose, provider: ready.provider, answer: Err(why()) }
        }
        Job::List { ask, .. } => Done::Listed { ask, listed: Err(why()) },
        Job::Keep { ask, provider, .. } => Done::Keyed { ask, provider, kept: true, done: Err(why()) },
        Job::Forget { ask, provider } => Done::Keyed { ask, provider, kept: false, done: Err(why()) },
    }
}

/// Does `job` on a worker, waking the window through `wake` as an answer is written.
fn run(http: &dyn Http, vault: &dyn Vault, wake: &Wake, job: Job) -> Done {
    match job {
        Job::Ask { ask, purpose, ready, task, coming } => {
            let answer = key(vault, ready.provider).and_then(|key| {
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
        Job::List { ask, provider, endpoint } => {
            let listed = key(vault, provider).and_then(|key| {
                let (status, body) = send(http, ore_ai::list_models(provider, &endpoint, key.as_ref()))?;
                ore_ai::models(provider, status, &body)
            });
            Done::Listed { ask, listed }
        }
        Job::Keep { ask, provider, key } => {
            let done = vault.keep(provider.name(), &key).map_err(unkept);
            Done::Keyed { ask, provider, kept: true, done }
        }
        Job::Forget { ask, provider } => {
            let done = vault.forget(provider.name()).map_err(unkept);
            Done::Keyed { ask, provider, kept: false, done }
        }
    }
}

/// The key `provider` is asked with: none for a server that takes none, which Ore asks without.
fn key(vault: &dyn Vault, provider: Provider) -> Result<Option<Secret>, Failure> {
    match vault.secret(provider.name()).map_err(unkept)? {
        None if provider.needs_key() => Err(Failure::NoKey),
        key => Ok(key),
    }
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
    Request { method, url: call.url, headers: call.headers, body: call.body }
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

fn unkept(err: ore_keychain::Error) -> Failure {
    Failure::Keychain(err.to_string())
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
            changed |= match ready {
                reads::Ready::Chat { ask, task, left_out } => {
                    self.assistant.send(ask, Purpose::Chat, task);
                    chat::sent(self, ask, left_out)
                }
                reads::Ready::Errand { ask, task } => {
                    self.assistant.send(ask, Purpose::Suggestions, task);
                    false
                }
                reads::Ready::Style { ask, samples: Some(samples) } => {
                    self.assistant.send(ask, Purpose::Style, Task::LearnStyle { samples });
                    false
                }
                reads::Ready::Style { ask, samples: None } => {
                    settings::style_learned(self, ask, Err(Unlearned::TooFew))
                }
            };
        }
        for (ask, more) in self.assistant.written() {
            changed |= chat::wrote(self, ask, &more);
        }
        for done in self.assistant.done() {
            changed |= match done {
                Done::Answered { ask, purpose, provider, answer } => {
                    if answer == Err(Failure::NoKey) {
                        self.change_ai(Change::Key(provider, false));
                    }
                    match purpose {
                        Purpose::Summary => reader::summarized(self, ask, answer),
                        Purpose::Translation => reader::translated(self, ask, answer),
                        Purpose::Writing => composer::assisted(self, ask, answer, now),
                        Purpose::Chat => {
                            self.assistant.coming.remove(&ask);
                            chat::answered(self, ask, answer)
                        }
                        Purpose::Suggestions => {
                            self.assistant.coming.remove(&ask);
                            autopilot::suggested(self, ask, answer)
                        }
                        Purpose::Style => {
                            self.assistant.coming.remove(&ask);
                            settings::style_learned(self, ask, answer.map_err(Unlearned::Failed))
                        }
                    }
                }
                Done::Listed { ask, listed } => settings::models_listed(self, ask, listed),
                Done::Keyed { ask, provider, kept, done } => {
                    if done.is_ok() {
                        self.change_ai(Change::Key(provider, kept));
                    }
                    settings::key_kept(self, ask, done)
                }
            };
        }
        if let Some(provider) = settings::wants_models(self)
            && let Ok(endpoint) = self.assistant.setup.reachable(provider)
        {
            let ask = self.assistant.list(provider, endpoint);
            self.settings.ai_mut().models_sent(ask);
            // The page, shown, says the models are loading.
            changed = true;
        }
        self.keep_chats();
        changed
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

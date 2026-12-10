//! The assistant: an AI provider the person reaches with their own key. Ore asks it to sum up the
//! conversation open in the reader and to write in the composer; Settings chooses the provider,
//! keeps its key and lists its models ([`ore_ai`]).
//!
//! The window never waits on a provider, nor on the credential store, which can take as long as
//! the person takes to unlock it: workers of their own keep and forget keys, list models and ask,
//! a few at once, each request answered by its id to what asked it. A key is read from the store
//! for each request, on the worker, and never kept in the window: the setup there holds only
//! whether one is kept, as the preferences remember it. A provider that finds no key for it says
//! so, and Settings asks for one again.
//!
//! A run that must leave the person's own alone (the demo, the scenes, tests) keeps its keys in
//! memory and reaches no provider ([`Offline`]).

use std::sync::Arc;

use ore_ai::{AskId, Call, Change, Endpoint, Failure, Listening, Method, Provider, Ready, Setup, Task};
use ore_core::Secret;
use ore_feature_composer as composer;
use ore_feature_reader as reader;
use ore_feature_settings::Page;
use ore_keychain::Vault;
use ore_net::{FetchError, Http, Request, Response};

use super::App;
use super::prefs::Preference;
use super::wake::Wake;
use super::workers::Workers;

/// The most requests at the providers and the credential store at once: a summary, a draft and
/// the models listed, say.
const AT_ONCE: usize = 3;

/// What an answer is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// The summary of the conversation open in the reader.
    Summary,
    /// What a composer's assistant writes.
    Writing,
}

enum Job {
    Ask { ask: AskId, purpose: Purpose, ready: Ready, task: Box<Task> },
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
    wake: Wake,
}

impl Assistant {
    /// The assistant as `setup` says, reaching its providers through `http` with the keys `vault`
    /// keeps, waking the window through `wake` with what its workers do.
    pub(crate) fn new(setup: Setup, http: Arc<dyn Http>, vault: Arc<dyn Vault>, wake: Wake) -> Self {
        let workers = Workers::new("ore-ai", AT_ONCE, wake.clone(), move |job| run(&*http, &*vault, job));
        Self { setup, workers, asked: 0, working: 0, unstarted: Vec::new(), wake }
    }

    pub(crate) fn setup(&self) -> &Setup {
        &self.setup
    }

    /// Asks the provider chosen for `task`, for `purpose`; one not ready answers that at once.
    pub(crate) fn ask(&mut self, purpose: Purpose, task: Task) -> AskId {
        let ask = self.next();
        match self.setup.ready() {
            Some(ready) => self.start(Job::Ask { ask, purpose, ready, task: Box::new(task) }),
            None => {
                let provider = self.setup.provider.unwrap_or(Provider::OpenAi);
                self.came(Done::Answered { ask, purpose, provider, answer: Err(Failure::NotSetUp) });
            }
        }
        ask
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

    /// Whether every request has come back and been looked at.
    pub(crate) fn is_idle(&self) -> bool {
        self.working == 0 && self.unstarted.is_empty()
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

/// Does `job` on a worker.
fn run(http: &dyn Http, vault: &dyn Vault, job: Job) -> Done {
    match job {
        Job::Ask { ask, purpose, ready, task } => {
            let answer = key(vault, ready.provider).and_then(|key| {
                let (status, body) = send(http, ore_ai::ask(&ready, key.as_ref(), &task.prompt()))?;
                let mut listening = Listening::new(ready.provider);
                listening.hear(&body);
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
    let method = match call.method {
        Method::Get => ore_net::Method::Get,
        Method::Post => ore_net::Method::Post,
    };
    let request = Request { method, url: call.url, headers: call.headers, body: call.body };
    let Response { status, body, .. } = http.send(&request).map_err(unreached)?;
    Ok((status, body))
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
        Err(FetchError::Unreachable("the demo reaches no AI provider".to_owned()))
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

    /// Opens Settings on AI, for the person to finish setting the assistant up.
    pub(crate) fn set_up_assistant(&mut self) {
        self.settings.open();
        self.settings.show(Page::Ai);
    }

    /// Takes in what the assistant's workers did at `now`, each answer to what asked it and a key
    /// kept or forgotten into the setup, then lists the models Settings wants listed. Listed
    /// after, so a key taken in lists the models with it in the same look: one look later, the
    /// window could rest in between, nothing at work, until something else woke it. True when
    /// what shows changed.
    pub(crate) fn poll_assistant(&mut self, now: f64) -> bool {
        let mut changed = false;
        for done in self.assistant.done() {
            changed |= match done {
                Done::Answered { ask, purpose, provider, answer } => {
                    if answer == Err(Failure::NoKey) {
                        self.change_ai(Change::Key(provider, false));
                    }
                    match purpose {
                        Purpose::Summary => reader::summarized(self, ask, answer),
                        Purpose::Writing => composer::assisted(self, ask, answer, now),
                    }
                }
                Done::Listed { ask, listed } => ore_feature_settings::models_listed(self, ask, listed),
                Done::Keyed { ask, provider, kept, done } => {
                    if done.is_ok() {
                        self.change_ai(Change::Key(provider, kept));
                    }
                    ore_feature_settings::key_kept(self, ask, done)
                }
            };
        }
        if let Some(provider) = ore_feature_settings::wants_models(self)
            && let Ok(endpoint) = self.assistant.setup.reachable(provider)
        {
            let ask = self.assistant.list(provider, endpoint);
            self.settings.ai_mut().models_sent(ask);
            // The page, shown, says the models are loading.
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests;

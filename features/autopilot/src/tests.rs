use ore_ai::{Change, Provider};
use ore_core::fixture;
use ore_core::later::Snooze;
use ore_ui::{Contrast, Theme};
use rune::{Cx, Env, Runtime};

use super::*;

struct Host {
    theme: Theme,
    store: MailStore,
    autopilot: Autopilot,
    setup: Setup,
    scope: Scope,
    wanted: Vec<Wanted>,
    stopped: Vec<AskId>,
    /// What was done, all of one press together.
    done: Vec<Vec<MailIntent>>,
    opened: Vec<MessageId>,
    replied: Vec<MessageId>,
    set_up: usize,
}

impl AutopilotHost for Host {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn autopilot(&self) -> &Autopilot {
        &self.autopilot
    }

    fn autopilot_mut(&mut self) -> &mut Autopilot {
        &mut self.autopilot
    }

    fn assistant(&self) -> &Setup {
        &self.setup
    }

    fn set_up_assistant(&mut self) {
        self.set_up += 1;
    }

    fn scope(&self) -> Scope {
        self.scope
    }

    fn suggest(&mut self, wanted: Wanted) -> AskId {
        self.wanted.push(wanted);
        AskId(self.wanted.len() as u64)
    }

    fn stop(&mut self, ask: AskId) {
        self.stopped.push(ask);
    }

    fn carry_out(&mut self, changes: Vec<MailIntent>) {
        self.done.push(changes);
    }

    fn open(&mut self, message: MessageId) {
        self.opened.push(message);
    }

    fn reply(&mut self, message: MessageId) {
        self.replied.push(message);
    }

    fn logo(&self, _: &str) -> Option<&Image> {
        None
    }
}

fn host() -> Host {
    let mut setup = Setup::default();
    setup.apply(Change::Provider(Some(Provider::Compatible)));
    setup.apply(Change::Endpoint("http://localhost:11434/v1".to_owned()));
    setup.apply(Change::Model(Provider::Compatible, "llama".to_owned()));
    Host {
        theme: Theme::ore(),
        store: fixture::demo(),
        autopilot: Autopilot::default(),
        setup,
        scope: Scope::AllInboxes,
        wanted: Vec::new(),
        stopped: Vec::new(),
        done: Vec::new(),
        opened: Vec::new(),
        replied: Vec::new(),
        set_up: 0,
    }
}

fn draw(host: &Host, _: &mut Cx<Host>) -> El {
    let scheme = host.theme.scheme(true, Contrast::Standard);
    rune_kit::root(super::view(host, scheme), Vec::new())
}

fn window(host: Host) -> Runtime<Host> {
    let mut rt = Runtime::new(host, draw, (440.0, 900.0), Env { system_dark: true, scale: 1.0 });
    rest(&mut rt);
    rt
}

fn rest(rt: &mut Runtime<Host>) {
    rt.settle_all();
    rt.frame(1.0 / 60.0);
}

fn click(rt: &mut Runtime<Host>, key: &str) {
    rt.click(key);
    rest(rt);
}

/// The first messages the model was given of `count` conversations, with their numbers.
fn given(host: &Host, count: usize) -> Vec<(u32, MessageId)> {
    let reading = &host.wanted.last().expect("an errand went").reading;
    let mut numbers = Numbers::default();
    let mut threads = Vec::new();
    let mut first = Vec::new();
    for message in reading.messages() {
        let number = numbers.of(message);
        let thread = host.store.message(message).unwrap().thread;
        if !threads.contains(&thread) {
            threads.push(thread);
            first.push((number, message));
        }
    }
    first.truncate(count);
    assert_eq!(first.len(), count, "the demo has as many conversations");
    first
}

/// A window on what the model suggests: to answer the first conversation, archive the second and
/// flag the third, none flagged yet.
fn proposed() -> (Runtime<Host>, [MessageId; 3]) {
    let mut rt = window(host());
    rt.update(|host, _| {
        let flagged: Vec<MessageId> = host.store.messages_in(Scope::Flagged).to_vec();
        host.store.apply(&MailIntent::new(Action::Flag(false), flagged), format::now()).unwrap();
        begin(host, "Tidy up");
    });
    let [(a, answer), (b, archive), (c, flag)] = given(&rt.state, 3)[..] else { unreachable!() };
    let said = format!("[{a}] reply: They ask when.\n[{b}] archive: Nothing to do.\n[{c}] flag: It is due.");
    rt.update(|host, _| assert!(suggested(host, AskId(1), Ok(said.clone()))));
    rest(&mut rt);
    (rt, [answer, archive, flag])
}

#[test]
fn what_it_suggests_waits_for_the_person_and_is_done_at_once_as_one_change() {
    let (mut rt, [answer, archive, flag]) = proposed();
    assert!(rt.state.done.is_empty(), "nothing is done of its own accord");
    click(&mut rt, "autopilot-approve");
    let [changes] = &rt.state.done[..] else { panic!("all of it together: {:?}", rt.state.done) };
    let actions: Vec<_> = changes.iter().map(|change| change.action.clone()).collect();
    assert_eq!(actions, [Action::Flag(true), Action::Archive]);
    assert!(changes[0].messages.contains(&flag) && changes[1].messages.contains(&archive));
    assert!(changes.iter().all(|change| !change.messages.contains(&answer)), "an answer is the person's");
    assert!(rt.find("autopilot-done").is_some());
}

#[test]
fn one_turned_down_is_left_as_it_is() {
    let (mut rt, [_, archive, flag]) = proposed();
    click(&mut rt, &format!("autopilot-approve-{}", archive.0));
    click(&mut rt, "autopilot-approve");
    let [changes] = &rt.state.done[..] else { panic!("{:?}", rt.state.done) };
    assert_eq!(changes.len(), 1);
    assert!(changes[0].messages.contains(&flag));
}

#[test]
fn a_suggestion_opens_its_message_and_an_answer_is_drafted_for_the_person() {
    let (mut rt, [answer, archive, _]) = proposed();
    click(&mut rt, &format!("autopilot-open-{}", archive.0));
    assert_eq!(rt.state.opened, [archive]);
    click(&mut rt, &format!("autopilot-reply-{}", answer.0));
    assert_eq!(rt.state.replied, [answer]);
    assert!(rt.state.done.is_empty());
}

#[test]
fn numbers_the_model_made_up_and_a_conversation_named_twice_are_passed_over() {
    let mut rt = window(host());
    rt.update(|host, _| begin(host, "Tidy up"));
    let [(number, message)] = given(&rt.state, 1)[..] else { unreachable!() };
    let said = format!("[999] archive: No such.\n[{number}] archive: Done with.\n[{number}] flag: Or not.");
    rt.update(|host, _| assert!(suggested(host, AskId(1), Ok(said.clone()))));
    let proposals = rt.state.autopilot.run.proposals();
    assert_eq!(proposals.len(), 1);
    assert_eq!((proposals[0].message, proposals[0].advice), (message, Advice::Archive));
}

#[test]
fn it_goes_through_the_inbox_the_person_is_in_and_every_one_from_elsewhere() {
    let accounts = |host: &Host| {
        let reading = &host.wanted.last().unwrap().reading;
        reading.messages().map(|id| host.store.message(id).unwrap().account).collect::<std::collections::HashSet<_>>()
    };
    let mut app = host();
    app.scope = Scope::Mailbox(fixture::WORK_INBOX);
    begin(&mut app, "Tidy up");
    assert_eq!(accounts(&app), [fixture::WORK].into());

    let mut app = host();
    app.scope = Scope::Mailbox(fixture::WORK_SENT);
    begin(&mut app, "Tidy up");
    assert_eq!(accounts(&app).len(), 2, "a folder isn't an inbox: every account's");
}

#[test]
fn an_errand_under_way_is_stopped_and_one_that_failed_is_tried_again() {
    let mut rt = window(host());
    click(&mut rt, "autopilot-tidy");
    assert_eq!(rt.state.wanted.len(), 1);
    assert!(matches!(rt.state.autopilot.run, Run::Reading(_)));
    click(&mut rt, "autopilot-stop");
    assert_eq!(rt.state.stopped, [AskId(1)]);

    click(&mut rt, "autopilot-tidy");
    rt.update(|host, _| assert!(suggested(host, AskId(2), Err(Failure::Busy("Busy.".to_owned())))));
    rest(&mut rt);
    click(&mut rt, "autopilot-retry");
    assert_eq!(rt.state.wanted.len(), 3);
    assert_eq!(rt.state.wanted[2].errand.asked, rt.state.wanted[1].errand.asked);
}

#[test]
fn without_the_assistant_set_up_it_sends_nothing_and_has_it_set_up() {
    let mut app = host();
    app.setup = Setup::default();
    begin(&mut app, "Tidy up");
    assert!(app.wanted.is_empty());
    assert_eq!(app.set_up, 1);
}

#[test]
fn putting_mail_off_and_marking_it_read_change_only_the_mail_they_would() {
    let store = fixture::demo();
    let inbox = store.messages_in(Scope::AllInboxes).into_owned();
    let unread = inbox.iter().copied().find(|&id| !store.message(id).unwrap().is_read()).expect("the demo has some");
    let read = inbox
        .iter()
        .copied()
        .find(|&id| store.conversation_at(id).iter().all(|&id| store.message(id).unwrap().is_read()));
    let proposal = |message, advice| {
        let conversation = store.conversation_at(message);
        Proposal { message, conversation, advice, why: String::new(), approved: true }
    };
    let changes = |proposal: Proposal| changes(&store, [&proposal].into_iter());
    let marked = changes(proposal(unread, Advice::Read));
    assert_eq!((marked.intents.len(), marked.conversations), (1, 1));
    assert!(marked.intents[0].messages.iter().all(|&id| !store.message(id).unwrap().is_read()));
    let marked = changes(proposal(read.expect("and some read"), Advice::Read));
    assert_eq!((marked.intents.len(), marked.conversations), (0, 0), "it is read");

    let later = changes(proposal(unread, Advice::Later(Snooze::Tomorrow))).intents;
    assert!(matches!(later[..], [MailIntent { action: Action::Snooze { .. }, .. }]), "{later:?}");
}

#[test]
fn a_reply_that_came_since_is_left_for_the_person_to_see() {
    let (mut rt, [_, archive, _]) = proposed();
    let before = rt.state.store.message(archive).unwrap().clone();
    let mut reply = ore_core::NewMessage::from(before.clone());
    reply.in_reply_to.clone_from(&before.message_id);
    reply.references = before.message_id.into_iter().collect();
    reply.message_id = Some("since@example.com".to_owned());
    reply.received = format::now();
    let mut came = None;
    rt.update(|host, _| came = Some(host.store.ingest(reply.clone()).unwrap()));
    let came = came.unwrap();
    assert!(rt.state.store.conversation(archive).contains(&came), "it is of that conversation");
    rest(&mut rt);

    click(&mut rt, "autopilot-approve");
    let changed: Vec<MessageId> = rt.state.done[0].iter().flat_map(|change| change.messages.clone()).collect();
    assert!(changed.contains(&archive) && !changed.contains(&came));
}

#[test]
fn what_the_person_did_themselves_since_isnt_counted_as_done() {
    let (mut rt, [_, archive, flag]) = proposed();
    rt.update(|host, _| {
        let conversation = host.store.conversation_at(archive);
        host.store.apply(&MailIntent::new(Action::Archive, conversation), format::now()).unwrap();
    });
    click(&mut rt, "autopilot-approve");
    assert_eq!(rt.state.done[0].len(), 1, "the flag is left to do");
    assert!(matches!(rt.state.autopilot.run, Run::Done { did: 1, left: 1, .. }));

    let (mut rt, _) = proposed();
    rt.update(|host, _| {
        let conversation = host.store.conversation_at(archive);
        host.store.apply(&MailIntent::new(Action::Archive, conversation), format::now()).unwrap();
        host.store.apply(&MailIntent::new(Action::Flag(true), vec![flag]), format::now()).unwrap();
    });
    click(&mut rt, "autopilot-approve");
    assert!(rt.state.done.is_empty(), "there is nothing for Undo to take back");
    assert!(matches!(rt.state.autopilot.run, Run::Done { did: 0, left: 2, .. }));
}

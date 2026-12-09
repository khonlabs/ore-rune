//! New mail, told of in the system's notifications. What counts as new mail, and when a burst
//! becomes one summary, is decided in the domain ([`ore_core::new_mail`]); this posts it, offers
//! what can be done from each notification, and takes a notification back once its mail has been
//! dealt with: read, filed, trashed or deleted, here or on another device. The alerts before
//! events go through it too ([`super::alerts`]), and their clicks are handed back to them.
//!
//! The system is reached on a worker of its own: on Linux the first call connects, for up to a few
//! seconds. New mail stays quiet while Ore's window has focus (the list shows it, and the icon
//! counts it), and while the person has turned notifications off; it is told of once either way,
//! never later. An alert shows whether or not Ore has focus: its event starts either way. The
//! person is asked to let Ore notify only once it has mail to tell of or events to alert of
//! ([`consent`]). A no heard a while ago is read again before it turns a notification away: the
//! person may have turned them back on in the system's settings, Ore elsewhere; what waits on
//! that read shows only if the system now says yes.

mod consent;
mod content;
mod notifier;

use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use ore_core::new_mail::{self, Announcement, Notice, Posted, Told};
use ore_core::{
    AccountId, Action, Answer, MailIntent, MailStore, MailboxId, MailboxRole, MessageId, Platform, Scope, Timestamp,
};
use ore_feature_composer::{self as composer, Request};
use ore_feature_message_list as message_list;
use ore_feature_settings::NotificationAccess;
use rune::Tx;
use rune_notify::{Click, Notification, Permission};

use super::alerts::{self, Act as AlertAct};
use super::wake::Wake;
use super::{APP_ID, App, Half};
use consent::{Consent, Effect, Event};
use content::Act;
#[cfg(test)]
pub(crate) use notifier::Asked;
pub(crate) use notifier::{MemoryNotifier, Notifier, SystemNotifier, register};

/// What the worker asks of the system.
enum Job {
    Read,
    Ask,
    Post(Notification),
    Remove(Vec<String>),
}

/// Notifications to show at once, and the mail they tell of: none for an alert.
struct Telling {
    notifications: Vec<Notification>,
    mail: Option<Announcement>,
}

/// What the system said, for the window to take in.
enum Heard {
    Permission(Permission),
    Click(Click),
}

/// The window's side of the notifications.
pub(crate) struct Notifications {
    notifier: Arc<dyn Notifier>,
    /// Where jobs go; `None` when no worker started.
    jobs: Option<Sender<Job>>,
    heard: Receiver<Heard>,
    /// Why no worker started, until it is told.
    unstarted: Option<String>,
    consent: Consent,
    /// What came while the system last said no, waiting on its answer to the read that asks again.
    held: Vec<Telling>,
    /// The messages told of, so none is told of twice.
    told: Told,
    /// The notifications showing, and the mail each tells of.
    posted: Posted,
    /// The store's revision when the notifications showing were last checked against it.
    checked: u64,
    /// Whether Ore's window has focus.
    focused: bool,
}

impl Notifications {
    /// Starts hearing `notifier`'s clicks and reaching it on a worker, which wakes the window
    /// through `wake` each time the system says something; first, reads what it lets Ore do.
    pub(crate) fn start(notifier: Arc<dyn Notifier>, wake: Wake) -> Self {
        let (tell, heard) = mpsc::channel();
        let teller = Teller { tell, wake };
        let clicks = teller.clone();
        notifier.on_click(Box::new(move |click| clicks.tell(Heard::Click(click))));
        let (jobs, inbox) = mpsc::channel();
        let worker = Worker { notifier: notifier.clone(), teller };
        let (jobs, unstarted) = match rune::task::serve("ore-notify", inbox, move |job| worker.run(job)) {
            Ok(()) => (Some(jobs), None),
            Err(err) => (None, Some(format!("Ore couldn’t start the thread that tells you of new mail: {err}."))),
        };
        let notifications = Self {
            notifier,
            jobs,
            heard,
            unstarted,
            consent: Consent::Reading,
            held: Vec::new(),
            told: Told::new(),
            posted: Posted::new(),
            checked: 0,
            focused: false,
        };
        notifications.send(Job::Read);
        notifications
    }

    /// Why no worker started, once.
    fn failure(&mut self) -> Option<String> {
        self.unstarted.take()
    }

    /// Whether the system shows Ore's notifications, as last heard: None until it first says.
    pub(crate) fn access(&self) -> Option<NotificationAccess> {
        self.consent.permission().map(access)
    }

    /// Whether the system has answered what Ore first asked of it, or would ask, for a snapshot
    /// or a test to wait on.
    pub(crate) fn is_settled(&self) -> bool {
        self.jobs.is_none() || self.consent.permission().is_some()
    }

    /// Ore's window took focus, or lost it. Back at the front, Ore reads again what the system
    /// lets it do: the person may have changed it meanwhile.
    pub(crate) fn focus(&mut self, focused: bool) {
        self.focused = focused;
        if focused {
            self.step(Event::Returned);
        }
    }

    /// Ore has mail to tell of, or events to alert of: the moment to ask the person, if they never
    /// were.
    fn want(&mut self) {
        self.step(Event::Wanted);
    }

    /// Steps the consent on `event`, asking of the system what that calls for, and says what it was.
    fn step(&mut self, event: Event) -> Effect {
        let effect = consent::step(&mut self.consent, event);
        match effect {
            Effect::None => {}
            Effect::Read => self.send(Job::Read),
            Effect::Ask => self.send(Job::Ask),
        }
        effect
    }

    /// Tells of the mail that `arrived` in `account` that is new mail as of `now`: `posting` it,
    /// or quietly, but never again either way.
    fn tell(&mut self, store: &MailStore, account: AccountId, arrived: &[MessageId], now: Timestamp, posting: bool) {
        let Some(announcement) = new_mail::announce(store, account, arrived, now, &mut self.told) else { return };
        if !posting || self.focused {
            return;
        }
        self.show(Telling { notifications: content::notifications(store, &announcement), mail: Some(announcement) });
    }

    /// Shows the alert `notification` where the system lets Ore, whether or not its window has
    /// focus.
    pub(super) fn alert(&mut self, notification: Notification) {
        self.show(Telling { notifications: vec![notification], mail: None });
    }

    /// Posts `telling` where the system lets Ore; where it last said no, holds it while that is
    /// read again.
    fn show(&mut self, telling: Telling) {
        if self.consent.allows() {
            self.post(telling);
        } else if self.step(Event::Refused) == Effect::Read {
            self.held.push(telling);
        }
    }

    fn post(&mut self, telling: Telling) {
        for notification in telling.notifications {
            self.send(Job::Post(notification));
        }
        if let Some(mail) = &telling.mail {
            self.posted.post(mail);
        }
    }

    /// Posts what was held on a no, the system having said again: if it now says yes. Never later.
    fn release(&mut self) {
        let held = std::mem::take(&mut self.held);
        if self.consent.allows() {
            for telling in held {
                self.post(telling);
            }
        }
    }

    /// Takes the notifications posted under `names` back.
    pub(super) fn remove(&self, names: Vec<String>) {
        self.send(Job::Remove(names));
    }

    /// Brings Ore's window forward, as what a notification opens shows there.
    pub(super) fn bring_to_front(&self) {
        self.notifier.bring_to_front();
    }

    /// Takes back the notifications none of whose mail still waits in an Inbox of `store`.
    fn take_back(&mut self, store: &MailStore) {
        if self.posted.is_empty() || store.revision() == self.checked {
            return;
        }
        self.checked = store.revision();
        let names: Vec<String> = self.posted.out_of_date(store).into_iter().map(content::name).collect();
        if !names.is_empty() {
            self.remove(names);
        }
    }

    /// What the system said since the last look: what it lets Ore do taken in, the clicks given.
    fn take_clicks(&mut self) -> Vec<Click> {
        let mut clicks = Vec::new();
        while let Ok(heard) = self.heard.try_recv() {
            match heard {
                Heard::Permission(permission) => {
                    self.step(Event::Heard(permission));
                    self.release();
                }
                Heard::Click(click) => clicks.push(click),
            }
        }
        clicks
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            // Sending fails only once the worker has gone, with nothing left to tell.
            jobs.send(job).ok();
        }
    }
}

impl App {
    /// This app, telling of new mail through `notifier`.
    #[cfg(test)]
    pub(crate) fn notifying_with(mut self, notifier: Arc<dyn Notifier>) -> Self {
        self.notify_through(notifier);
        self
    }

    /// Tells of new mail through `notifier` from now on, starting over with it.
    pub(crate) fn notify_through(&mut self, notifier: Arc<dyn Notifier>) {
        self.notifications = Notifications::start(notifier, self.wake.clone());
    }

    /// Tells of the new mail among what `arrived` in each account, as of `now`.
    pub(crate) fn tell_new_mail(&mut self, arrived: Vec<(AccountId, Vec<MessageId>)>, now: Timestamp) {
        let posting = self.choices.notify_new_mail;
        for (account, messages) in arrived {
            self.notifications.tell(&self.store, account, &messages, now, posting);
        }
    }

    /// Takes in what the system said, and does what each click on a notification asks. True when
    /// what the window shows changed: Settings shows whether the system shows Ore's
    /// notifications.
    pub(crate) fn hear_notifications(&mut self, tx: &mut Tx) -> bool {
        let access = self.notifications.access();
        let clicks = self.notifications.take_clicks();
        let changed = !clicks.is_empty() || self.notifications.access() != access;
        for click in clicks {
            self.answer_click(&click, tx);
        }
        changed
    }

    /// Has the notifications follow the mail and the calendars as they now stand: asks the person
    /// to let Ore notify once it has mail to tell of or events to alert of, and takes back the
    /// notifications whose mail has been dealt with.
    pub(crate) fn follow_notifications(&mut self) {
        if let Some(why) = self.notifications.failure() {
            self.tell(why);
        }
        if (self.choices.notify_new_mail && self.syncs.has_synced()) || self.alerts_wanted() {
            self.notifications.want();
        }
        self.notifications.take_back(&self.store);
    }

    /// Opens the system's settings at Ore's notifications, where the person turns them back on.
    /// Says so when that fails.
    pub(crate) fn open_notification_settings(&mut self, tx: &mut Tx) {
        let Some(page) = settings_page(Platform::current()) else { return };
        let asked = tx.open_url_then(&page, |app: &mut App, opened, _| {
            if let Err(err) = opened {
                app.tell(format!("Couldn’t open the system’s settings: {err}."));
            }
        });
        if let Err(err) = asked {
            self.tell(format!("Couldn’t open the system’s settings: {err}."));
        }
    }

    /// Does what `click` asks: a notification brings Ore forward on what it tells of; a button
    /// does what it says to its message, where Ore is, as the window would. An alert's click is
    /// the alerts' to answer.
    fn answer_click(&mut self, click: &Click, tx: &mut Tx) {
        if let Some(occurrence) = alerts::alert_of(&click.id) {
            return self.answer_alert(occurrence, click.action().and_then(AlertAct::of), tx);
        }
        let Some(notice) = content::notice(&click.id) else { return };
        match (notice, click.action().and_then(Act::of)) {
            (Notice::Summary(account), _) => self.show_inbox(account),
            (Notice::Message(message), None) => self.show_notified(message, None),
            (Notice::Message(message), Some(Act::Reply)) => self.show_notified(message, Some(Answer::Reply)),
            (Notice::Message(message), Some(Act::Read)) => self.act_on(message, Action::MarkRead(true)),
            (Notice::Message(message), Some(Act::Archive)) => self.act_on(message, Action::Archive),
            (Notice::Message(message), Some(Act::Trash)) => self.act_on(message, Action::Trash),
        }
    }

    /// Shows the mail, for what a notification opens not to sit behind Settings, which covers the
    /// window, or behind the calendar.
    fn show_mail(&mut self) {
        self.close_settings();
        self.show_half(Half::Mail);
    }

    /// Brings Ore forward on `account`'s Inbox: every Inbox where it has none.
    fn show_inbox(&mut self, account: AccountId) {
        self.show_mail();
        let inbox = self.store.mailbox_with_role(account, MailboxRole::Inbox).map(|inbox| inbox.id);
        self.open_scope(inbox.map_or(Scope::AllInboxes, Scope::Mailbox));
        self.notifications.bring_to_front();
    }

    /// Brings Ore forward on `message`, opened where the list shows it, and `answer`ing it. Gone
    /// since, Ore comes forward as it is.
    fn show_notified(&mut self, message: MessageId, answer: Option<Answer>) {
        self.show_mail();
        if let Some(scope) = self.scope_showing(message) {
            self.open_scope(scope);
            self.open_message(message);
            if let Some(answer) = answer {
                composer::open(self, Request::Answer(message, answer));
            }
        }
        self.notifications.bring_to_front();
    }

    /// The scope to open `message` in: the one the list shows when it is among its rows, else every
    /// Inbox while it waits in one, else a mailbox it is filed in. None once it is gone.
    fn scope_showing(&self, message: MessageId) -> Option<Scope> {
        let filed = &self.store.message(message)?.mailboxes;
        if message_list::rows(self).contains(&message) {
            return Some(self.scope);
        }
        let role = |mailbox: &MailboxId| self.store.mailbox(*mailbox).map(|mailbox| mailbox.role);
        if filed.iter().any(|mailbox| role(mailbox) == Some(MailboxRole::Inbox)) {
            return Some(Scope::AllInboxes);
        }
        Some(filed.first().map_or(Scope::AllMail, |mailbox| Scope::Mailbox(*mailbox)))
    }

    /// Does `action` to `message`, as the window would, Undo and all; nothing once it is gone.
    fn act_on(&mut self, message: MessageId, action: Action) {
        if self.store.message(message).is_some() {
            self.perform(MailIntent::one(action, message));
        }
    }
}

/// What `permission` comes to in Settings: whether Ore's notifications show.
fn access(permission: Permission) -> NotificationAccess {
    match permission {
        Permission::Denied => NotificationAccess::Denied,
        // Not asked yet: Ore asks once it has mail to tell of.
        Permission::NotDetermined => NotificationAccess::Allowed,
        allowed if allowed.is_allowed() => NotificationAccess::Allowed,
        // Unavailable, or an answer Ore doesn't know: none of its notifications show.
        _ => NotificationAccess::Unavailable,
    }
}

/// The link to `platform`'s settings at Ore's notifications, where it has one.
fn settings_page(platform: Platform) -> Option<String> {
    match platform {
        Platform::Mac => {
            Some(format!("x-apple.systempreferences:com.apple.Notifications-Settings.extension?id={APP_ID}"))
        }
        Platform::Windows => Some("ms-settings:notifications".to_owned()),
        Platform::Linux => None,
    }
}

/// The window's side of the channel the worker and the system's callbacks say things on.
#[derive(Clone)]
struct Teller {
    tell: Sender<Heard>,
    wake: Wake,
}

impl Teller {
    fn tell(&self, heard: Heard) {
        // Sending fails only once the window has gone, and with it anyone to tell.
        if self.tell.send(heard).is_ok() {
            self.wake.wake();
        }
    }
}

/// The worker's side: the system, and the window to tell what it said.
struct Worker {
    notifier: Arc<dyn Notifier>,
    teller: Teller,
}

impl Worker {
    fn run(&self, job: Job) -> ControlFlow<()> {
        match job {
            Job::Read => self.notifier.read(self.answer()),
            Job::Ask => self.notifier.ask(self.answer()),
            Job::Post(notification) => self.notifier.post(&notification),
            Job::Remove(names) => self.notifier.remove(&names),
        }
        ControlFlow::Continue(())
    }

    fn answer(&self) -> notifier::Answer {
        let teller = self.teller.clone();
        Box::new(move |permission| teller.tell(Heard::Permission(permission)))
    }
}

#[cfg(test)]
mod tests;

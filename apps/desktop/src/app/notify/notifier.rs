//! The system's notifications as Ore reaches them: the system's own, or, for a run that must leave
//! the person's alone (the demo, the scenes, tests), a stand-in in memory that keeps what it was
//! asked and answers as the system would.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
#[cfg(test)]
use std::time::Duration;

use rune_notify::{Click, Notification, Permission};

/// What hears a click on one of Ore's notifications, on whichever thread the system calls from.
pub(crate) type OnClick = Box<dyn Fn(Click) + Send + Sync>;
/// What hears whether the system lets Ore notify, on whichever thread the system answers from.
pub(crate) type Answer = Box<dyn FnOnce(Permission) + Send>;
/// What hears the names of Ore's notifications showing, on whichever thread the system answers from.
pub(crate) type Names = Box<dyn FnOnce(Vec<String>) + Send>;

/// The system's notifications. All but [`bring_to_front`](Notifier::bring_to_front) may wait on
/// the system (on Linux the first call connects, for up to a few seconds), so the window leaves
/// them to a worker.
pub(crate) trait Notifier: Send + Sync {
    /// Hands every click on one of Ore's notifications, or on one of its buttons, to `click`.
    fn on_click(&self, click: OnClick);
    /// Reads whether the system lets Ore notify, asking no one.
    fn read(&self, answer: Answer);
    /// Asks the person to let Ore notify, where the system asks: else reads it.
    fn ask(&self, answer: Answer);
    /// Shows `notification`, in place of any posted under its name, when the system lets Ore.
    fn post(&self, notification: &Notification);
    /// Takes the notifications posted under `names` out of the system's list.
    fn remove(&self, names: &[String]);
    /// Lists the notifications of Ore's in the system's list, an earlier run's too, but on Linux,
    /// where the system says nothing of those.
    fn showing(&self, names: Names);
    /// Brings Ore's window forward and focuses it. On the window's thread.
    fn bring_to_front(&self);
}

/// The system's own notifications, Ore's as the app registered itself (`register`).
pub(crate) struct SystemNotifier;

impl Notifier for SystemNotifier {
    fn on_click(&self, click: OnClick) {
        rune_notify::on_click(click);
    }

    fn read(&self, answer: Answer) {
        rune_notify::permission(answer);
    }

    fn ask(&self, answer: Answer) {
        rune_notify::request_permission(answer);
    }

    fn post(&self, notification: &Notification) {
        // Turned away only where the system can't post at all, which reading the permission says.
        rune_notify::post(notification);
    }

    fn remove(&self, names: &[String]) {
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        rune_notify::remove(&names);
    }

    fn showing(&self, names: Names) {
        rune_notify::delivered(|showing| names(showing.into_iter().map(|notification| notification.id).collect()));
    }

    fn bring_to_front(&self) {
        rune_notify::bring_to_front();
    }
}

/// Registers Ore with the system's notifications, as the app named `name` with the id `id`: before
/// any window opens. Where the system doesn't take it (on Windows, its registry refused),
/// reading the permission finds Ore can't notify, and Settings says so.
pub(crate) fn register(id: &str, name: &str) {
    rune_notify::register(&rune_notify::Identity::new(id, name)).ok();
}

/// What Ore asked of the notifications in memory, in order.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Asked {
    Read,
    Ask,
    Post(Box<Notification>),
    Remove(Vec<String>),
    Showing,
    BringToFront,
}

/// Notifications in memory: what Ore asked of them, those left showing, and the click to hand on. The person, asked,
/// lets Ore notify.
#[derive(Clone)]
pub(crate) struct MemoryNotifier(Arc<Shared>);

struct Shared {
    memory: Mutex<Memory>,
    /// Signalled each time Ore asks something, for a test to wait on the worker.
    asked: Condvar,
}

struct Memory {
    permission: Permission,
    asked: Vec<Asked>,
    /// The names of those an earlier run left showing.
    left: Vec<String>,
    click: Option<Arc<dyn Fn(Click) + Send + Sync>>,
}

impl MemoryNotifier {
    /// Notifications the person was never asked about.
    pub(crate) fn new() -> Self {
        Self::allowing(Permission::NotDetermined)
    }

    /// Notifications the system answers about with `permission` until the person is asked.
    pub(crate) fn allowing(permission: Permission) -> Self {
        let memory = Mutex::new(Memory { permission, asked: Vec::new(), left: Vec::new(), click: None });
        Self(Arc::new(Shared { memory, asked: Condvar::new() }))
    }

    /// What Ore asked so far, forgotten.
    #[cfg(test)]
    pub(crate) fn take_asked(&self) -> Vec<Asked> {
        std::mem::take(&mut self.lock().asked)
    }

    /// What Ore asked so far, forgotten, once `done` holds of it: Ore asks on a worker.
    #[cfg(test)]
    pub(crate) fn take_asked_once(&self, done: impl Fn(&[Asked]) -> bool) -> Vec<Asked> {
        let memory = self.lock();
        let waited = self.0.asked.wait_timeout_while(memory, Duration::from_secs(10), |memory| !done(&memory.asked));
        let (mut memory, timeout) = waited.unwrap_or_else(PoisonError::into_inner);
        assert!(!timeout.timed_out(), "Ore never asked as awaited; it asked {:?}", memory.asked);
        std::mem::take(&mut memory.asked)
    }

    /// The person lets Ore notify, or not, in the system's settings: `permission` from now on.
    #[cfg(test)]
    pub(crate) fn set_permission(&self, permission: Permission) {
        self.lock().permission = permission;
    }

    /// An earlier run left the notifications posted under `names` showing.
    #[cfg(test)]
    pub(crate) fn leave_showing(&self, names: Vec<String>) {
        self.lock().left = names;
    }

    /// The person clicks: on the notification posted under `name`, or on its button `action`.
    #[cfg(test)]
    pub(crate) fn click(&self, name: &str, action: Option<&str>) {
        let info = action.map(|action| vec![("rune.action".to_owned(), action.to_owned())]).unwrap_or_default();
        let click = self.lock().click.clone();
        if let Some(click) = click {
            click(Click { id: name.to_owned(), info });
        }
    }

    fn lock(&self) -> MutexGuard<'_, Memory> {
        self.0.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keeps `asked` as asked, for whoever waits on it.
    fn note(&self, memory: &mut Memory, asked: Asked) {
        memory.asked.push(asked);
        self.0.asked.notify_all();
    }
}

impl Default for MemoryNotifier {
    fn default() -> Self {
        Self::new()
    }
}

impl Notifier for MemoryNotifier {
    fn on_click(&self, click: OnClick) {
        self.lock().click = Some(Arc::from(click));
    }

    fn read(&self, answer: Answer) {
        let permission = {
            let mut memory = self.lock();
            self.note(&mut memory, Asked::Read);
            memory.permission
        };
        answer(permission);
    }

    fn ask(&self, answer: Answer) {
        let permission = {
            let mut memory = self.lock();
            self.note(&mut memory, Asked::Ask);
            if memory.permission == Permission::NotDetermined {
                memory.permission = Permission::Allowed;
            }
            memory.permission
        };
        answer(permission);
    }

    fn post(&self, notification: &Notification) {
        self.note(&mut self.lock(), Asked::Post(Box::new(notification.clone())));
    }

    fn remove(&self, names: &[String]) {
        self.note(&mut self.lock(), Asked::Remove(names.to_vec()));
    }

    fn showing(&self, names: Names) {
        let showing = {
            let mut memory = self.lock();
            self.note(&mut memory, Asked::Showing);
            memory.left.clone()
        };
        names(showing);
    }

    fn bring_to_front(&self) {
        self.note(&mut self.lock(), Asked::BringToFront);
    }
}

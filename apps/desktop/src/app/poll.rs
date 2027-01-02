//! The window's look at everything, each frame, and whenever another thread's work or the clock wakes
//! it. It goes in steps, each finding what those before it did: what came from outside is taken in,
//! the mail moves on by it, what the window shows follows the mail, and the pages it reads are
//! brought up to date last. Then the window sets its one alarm, for whatever is due next.

use ore_feature_composer as composer;
use ore_feature_message_list as message_list;
use ore_feature_outbox as outbox;
use ore_feature_reader as reader;
use ore_ui::format;
use rune::{Tx, WakeKey};

use crate::App;
use crate::shell;

/// The wake for whatever is due next by the clock. All a wake does is have the window look again, and
/// each look finds anew what is due, so one is enough.
const NEXT_DUE: WakeKey = WakeKey::new(1);

impl App {
    /// Looks at everything, `now` by the window's clock, and wakes the window for what is due next. The
    /// list moves on screen as what it shows does. True when what the window shows changed.
    pub(crate) fn poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let list = self.list_on_screen();
        let tiles = self.files.transfers().shown();
        let changed = self.take_news(now, tx)
            | self.move_mail_on(now, tx)
            | self.follow_mail(now, tx)
            | self.refresh_pages(now, tx)
            | self.follow_quit(now, tx)
            | self.poll_assistant(now);
        self.look_nearby();
        self.look_up_threads(now);
        self.move_list(list, tx);
        let invited = self.refresh_invitations();
        self.wake_for_next(now, tx);
        changed | invited | (self.files.transfers().shown() != tiles)
    }

    /// Takes in what other threads finished and what the system says, and keeps the drafts due. Before
    /// syncing moves on, so an account just added starts at once, and what a click on a notification
    /// asks of a server is asked in the same look. True when what the window shows changed.
    fn take_news(&mut self, now: f64, tx: &mut Tx) -> bool {
        let accented = self.take_accent();
        self.follow_appearance(tx);
        let read = self.take_disk(tx) | self.take_attached(now, tx);
        self.take_files(tx);
        let kept = composer::poll(self, now);
        let mailed = self.take_reports() | self.poll_snoozes() | self.poll_unsubscribing();
        let signed = self.take_signed_in(tx);
        self.take_keys();
        self.take_calls();
        accented | read | kept | mailed | signed | self.hear_notifications(tx)
    }

    /// Moves each account's syncing on, starts the mail due on its way and saves what changed. True when
    /// what the window shows changed.
    fn move_mail_on(&mut self, now: f64, tx: &mut Tx) -> bool {
        let moved = self.poll_sync(tx) | self.follow_conversation() | self.start_due(now);
        self.follow_notifications();
        // Before any body is asked for, so the disk, doing its jobs in order, finds it.
        self.save_changes();
        moved
    }

    /// Has all the window shows but its pages follow the mail and the clock: the Outbox (a question
    /// about a message or a draft gone closes), the list, the icon, Settings, the sidebar, the menu bar,
    /// the notices, the faces and the calendar. True when what the window shows changed.
    fn follow_mail(&mut self, now: f64, tx: &mut Tx) -> bool {
        let listed = outbox::refresh(self) | message_list::refresh(self, now) | self.follow_scheduled();
        if let Some(why) = self.preferences.failure() {
            self.tell(why);
        }
        self.follow_unread();
        let set = self.follow_mail_app() | self.poll_updates(tx);
        shell::settle_sidebar(self);
        shell::follow_menu_bar(self);
        self.tell_departed();
        let told = self.notices.poll(now, tx.window_visible());
        let faces = self.refresh_faces() | self.mark.settle();
        let ticked = self.poll_calendar();
        self.poll_alerts();
        listed | set | told | faces | ticked
    }

    /// Brings the bodies, pages and pictures the window shows up to date, `now` by its clock, and has what
    /// is asked of a conversation go once every body it needs has come. True when what the window shows
    /// changed.
    fn refresh_pages(&mut self, now: f64, tx: &mut Tx) -> bool {
        let read = self.refresh_bodies()
            | self.refresh_web_pages(now, tx)
            | reader::poll_transcript(self, tx)
            | reader::poll_summary(self)
            | reader::poll_translations(self);
        // After all that moved what the panes show.
        self.follow_calendar_pane();
        // What the reader asks about mail gone meanwhile goes with it: the window's keys wait on it. An
        // answer written under a conversation the reader no longer shows moves on from it.
        let closed = reader::follow_store(self) | composer::follow_reader(self);
        if composer::comes_up(self) {
            tx.animated();
        }
        read | closed
    }

    /// Wakes the window when something is next due, by its clock at `now`; not at all while nothing is.
    pub(super) fn wake_for_next(&self, now: f64, tx: &mut Tx) {
        match self.next_due(now) {
            Some(due) => tx.wake_at_key(NEXT_DUE, due),
            None => tx.cancel_wake(NEXT_DUE),
        }
    }

    /// When something is next due, by the window's clock at `now`: what each step of [`App::poll`] waits
    /// on the clock for.
    fn next_due(&self, now: f64) -> Option<f64> {
        let at = format::now();
        let dated = [
            self.syncs.next_wake(&self.store, &self.calendars),
            // A message's hold ends, or its next try is due.
            self.store.outbox_due(),
            self.store.snooze_due(),
            self.next_scheduled,
            message_list::dates_due(self),
            self.shows_calendar().then(|| self.calendar.half.next_minute()),
            self.alerts.next_due(),
        ];
        let timed = [
            // The person has paused typing: the draft is kept, the servers are searched.
            self.dock.next_due(),
            message_list::next_due(self),
            self.notices.next_due(),
            self.bodies.next_due(now),
            self.web_pages.next_due(now),
            self.syncs.next_lookup(now),
            self.progress_due(now),
            self.quitting.says_at(),
        ];
        let dated = dated.into_iter().flatten().map(|due| now + at.duration_until(due).as_secs_f64().max(0.0));
        timed.into_iter().flatten().chain(dated).min_by(f64::total_cmp)
    }
}

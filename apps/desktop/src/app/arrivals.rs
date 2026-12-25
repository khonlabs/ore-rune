//! The app's side of the disk thread: what it is asked to save and find, and what it finished,
//! taken in.

use ore_core::search::BodyHits;
use ore_feature_message_list::{self as message_list, BodySearch, ExcerptRequest};
use ore_ui::format;
use rune::Tx;

use super::disk::{Done, Loaded};
use super::{App, MailEvent, Notice, files};

impl App {
    /// Sends what changed in the mail and the calendars since the last save to the disk, for whatever it
    /// is asked next, a body or a search, to find it.
    pub(super) fn save_changes(&mut self) {
        self.disk.save(self.store.take_changes(), self.calendars.take_changes());
    }

    /// Has the disk find the bodies holding what `search` looks for, in the mail as it stands.
    pub(crate) fn find_in_bodies(&mut self, search: BodySearch) {
        self.save_changes();
        self.disk.find(search);
    }

    /// Has the disk cut the excerpts `request` asks for, from the mail as it stands.
    pub(crate) fn cut_excerpts(&mut self, request: ExcerptRequest) {
        self.save_changes();
        self.disk.excerpts(request);
    }

    /// Takes in what the disk finished. True when what the window shows changed.
    pub(super) fn take_disk(&mut self, tx: &mut Tx) -> bool {
        self.disk.finished().into_iter().fold(false, |changed, done| self.take_done(done, tx) | changed)
    }

    /// Puts what the mail file held in place of the empty stores the window opened with, and the
    /// person back where they were in it.
    fn opened(&mut self, loaded: Loaded) {
        let Loaded { mail, calendars, calendars_unread, chats, chats_unread } = loaded;
        self.store.replace(mail);
        self.resume_threads();
        // What the tabs had open is kept outside the mail file, which may be another than
        // they were kept of, begun anew or put back from a copy: let go of what isn't
        // in it before more mail comes, to which it would give the same ids.
        self.workspace.let_go(|message| self.store.message(message).is_none());
        // The chats kept are about this mail.
        ore_feature_assistant::restore(self, chats);
        // What an earlier run couldn't forget, it forgets now.
        for account in self.store.secrets_to_forget() {
            self.keys.sweep(account);
        }
        self.calendars = calendars;
        self.history.clear();
        self.tell_all(calendars_unread.into_iter().chain(chats_unread));
        self.notifications.look_back();
        self.tell_left_unsent();
        // Where the person was in it as Ore closed.
        self.arrive(self.workspace.tab().left().clone());
        self.step_mail(MailEvent::Loaded);
    }

    /// Takes in one thing the disk finished. True when what the window shows changed.
    pub(super) fn take_done(&mut self, done: Done, tx: &mut Tx) -> bool {
        match done {
            Done::Loaded(loaded) => {
                self.opened(*loaded);
                true
            }
            Done::InUse(path) => {
                self.step_mail(MailEvent::InUse(path));
                true
            }
            Done::Unopened(unopened) => {
                self.step_mail(MailEvent::Unopened(unopened));
                true
            }
            Done::Failed(why) => {
                let unnoted = self.disk.take_noting();
                self.hold_back(unnoted, &why);
                self.step_mail(MailEvent::Failed(why));
                true
            }
            // Quitting looks at these by itself, and asks about what isn't saved.
            Done::SaveFailed(why) => {
                let problem = format!("Couldn’t save your changes: {why}. Ore keeps them and tries again.");
                self.notices.say(Notice::Problem(problem));
                false
            }
            Done::SavedAgain | Done::Asked { .. } => false,
            Done::Noted(going) => self.hand_over(going),
            Done::Unnoted(going, why) => {
                self.hold_back(going, &format!("Ore couldn’t save it on this computer first: {why}."));
                true
            }
            Done::Body(message, Ok(Some(body))) => self.body_here(message, body),
            Done::Body(message, Ok(None)) => self.body_missing(message),
            Done::Body(message, Err(why)) => {
                self.tell(format!("Couldn’t read the message: {why}."));
                self.bodies.arrived(message, None);
                true
            }
            Done::WithoutBodies(without) => {
                self.fetch_nearby(without);
                false
            }
            Done::Invitation(message, Ok(bytes)) => self.invitations.arrived(message, bytes, &self.calendars),
            Done::Invitation(message, Err(why)) => {
                self.tell(format!("Couldn’t read the invitation the message carries: {why}."));
                self.invitations.arrived(message, None, &self.calendars)
            }
            Done::Found(search, Ok(hits)) => message_list::found(self, search, hits),
            // The search shows what it finds without the bodies.
            Done::Found(search, Err(why)) => {
                self.tell(format!("Couldn’t search the text of your mail: {why}."));
                message_list::found(self, search, BodyHits::default());
                true
            }
            Done::Excerpts(request, Ok(cut)) => message_list::excerpts_cut(self, request, cut),
            // The rows keep their previews.
            Done::Excerpts(request, Err(why)) => {
                self.tell(format!("Couldn’t show where your mail has the words: {why}."));
                let previews = vec![None; request.messages().len()];
                message_list::excerpts_cut(self, request, previews);
                true
            }
            Done::Written(id, written) => {
                // The disk knows a message as it was when asked: it may go on as another since.
                let written = written.map(|written| written.renamed(|message| self.store.goes_on_as(message)));
                self.step_files(files::Event::Written(id, written), tx);
                false
            }
            Done::Files(ask, data) => {
                self.files_read_for_assistant(ask, data);
                false
            }
            Done::Original(composer, original) => {
                self.original_read(composer, original);
                true
            }
            Done::Logo(domain, kept) => self.avatars.recalled(domain, kept, &mut self.disk, format::now()),
            Done::Closed => false,
        }
    }
}

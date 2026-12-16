//! Home: what a tab shows before it shows anything else. A large quiet page with one field on it,
//! which asks the assistant and searches the mail alike ([`omnibox`]), and under it the few
//! things there are to begin ([`Quick`]). What the person adds to what they ask, a conversation
//! open in another tab, one read lately, a file that came with either, goes along with the
//! question, and turns what there is to begin to it: summarize it, answer it, follow it up.
//!
//! Without the assistant the field still finds: search comes first in it, and nothing on the page
//! asks for a key.

#![forbid(unsafe_code)]

mod adding;
mod asking;
mod mark;
mod omnibox;
mod quick;

use ore_ai::{Offer, Source};
use ore_core::{MailStore, MessageId, Scope, Timestamp};
use ore_ui::{Scheme, space};
use rune::{El, Image, ScrollSpec, TextEdit, Transition, Tx, col, el};

use asking::Asking;
pub use omnibox::FIELD;
pub use quick::Quick;

/// The widest the field runs: a question of a line or two reads well across it.
const MEASURE: f32 = 64.0 * space::GRID;

/// What home needs from the app that embeds it.
pub trait HomeHost: 'static {
    fn store(&self) -> &MailStore;
    fn home(&self) -> &Home;
    fn home_mut(&mut self) -> &mut Home;
    /// What there is of the assistant.
    fn offer(&self) -> Offer;
    /// The conversations open in the window's other tabs, by the message open of each.
    fn tabs(&self) -> Vec<MessageId>;
    /// The conversations read last, the latest come to first.
    fn recents(&self) -> &[MessageId];
    /// The logo of who writes from `email`, once there is one.
    fn logo(&self, email: &str) -> Option<&Image>;
    /// Asks the assistant `question` about `about`, in a chat of its own; asks to have the
    /// assistant set up where it isn't.
    fn ask(&mut self, question: &str, about: Vec<Source>);
    /// Searches the mail for `words`, in the list.
    fn search(&mut self, words: &str);
    /// Opens the conversation of `message`.
    fn open(&mut self, message: MessageId);
    /// Shows `scope` in the list.
    fn show(&mut self, scope: Scope);
    /// Begins `quick`, about `about` where that is one conversation.
    fn begin(&mut self, quick: Quick, about: Vec<Source>);
    /// Starts the system's dictation once the field, about to take the keyboard, has it. False
    /// where the person starts it themselves: the page then says how.
    fn dictate(&mut self) -> bool;
    /// Has the conversation of `message` come back to the inbox at `until`.
    fn follow_up(&mut self, message: MessageId, until: Timestamp, tx: &mut Tx);
}

/// Home's own state: each tab has its own.
#[derive(Debug, Default)]
pub struct Home {
    field: TextEdit,
    /// What the field offers for what is typed in it.
    asking: Asking,
    /// What goes along with the question.
    attached: Vec<Source>,
    open: Open,
}

/// The menu open on the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Open {
    #[default]
    Nothing,
    /// What can be added to the question.
    Adding,
    /// When to follow up the conversation added.
    FollowUp,
    /// How to dictate, where the person starts it.
    Dictation,
}

impl Home {
    /// Takes what was typed and added, which went on with the question.
    fn take(&mut self) -> (String, Vec<Source>) {
        let taken = std::mem::take(self);
        (taken.field.text.trim().to_owned(), taken.attached)
    }

    /// The one conversation added, which what there is to begin is then about.
    fn conversation(&self) -> Option<MessageId> {
        let mut conversations = self.attached.iter().filter_map(|source| match source {
            Source::Conversation(message) => Some(*message),
            _ => None,
        });
        conversations.next().filter(|_| conversations.next().is_none())
    }
}

/// Puts the keyboard in home's field: where the person asks and searches.
pub fn focus<H: HomeHost>(host: &mut H) {
    host.home_mut().field.focused = true;
}

/// Whether the field is to have the keyboard.
pub fn wants_keyboard<H: HomeHost>(host: &H) -> bool {
    host.home().field.focused
}

/// Says how the person starts dictation, where [`HomeHost::dictate`] came to nothing.
pub fn explain_dictation<H: HomeHost>(host: &mut H) {
    host.home_mut().open = Open::Dictation;
}

/// Types `typed` in home's field, as the person would.
pub fn type_in<H: HomeHost>(host: &mut H, typed: &str) {
    host.home_mut().field.replace_text(typed.to_owned());
    asking::typed(host);
}

/// Adds the conversation of `message` to what the question is about, as picking it from the menu
/// does.
pub fn attach<H: HomeHost>(host: &mut H, message: MessageId) {
    adding::add(host, Source::Conversation(message));
}

/// The addresses of the senders whose faces the page shows, for the host to have their logos
/// ready ([`HomeHost::logo`]).
pub fn faces<H: HomeHost>(host: &H) -> Vec<&str> {
    let store = host.store();
    host.home()
        .asking
        .messages()
        .filter_map(|id| store.message(id))
        .map(|message| message.from.email.as_str())
        .collect()
}

/// The page, its menus in `layer`. What it holds stands a little over the middle, where the eye
/// rests, and scrolls in a pane too short for it.
pub fn view<H: HomeHost>(host: &H, scheme: &Scheme, layer: &mut Vec<El>) -> El {
    // What is typed takes the place of what there is to begin, which goes at once rather than
    // fade over the answers.
    let begin = host.home().asking.is_idle().then(|| quick::view(host, scheme, layer));
    let held = col()
        .w_full()
        .max_w(MEASURE)
        .gap(space::XL)
        .items_center()
        .child_exit(Transition::none())
        .child(mark::view(scheme))
        .child(omnibox::view(host, scheme, layer))
        .children(begin);
    let above = el().grow(4.0).min_h(space::LG);
    let below = el().grow(5.0).min_h(space::LG);
    let page = col().w_full().grow(1.0).px(space::LG).items_center().child(above).child(held).child(below);
    col().key("home").w_full().h_full().min_h(0.0).scroll(ScrollSpec::default()).child(page)
}

#[cfg(test)]
mod tests;

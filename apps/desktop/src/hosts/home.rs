//! Home, over the app's state: what the field finds, and what is begun from it.

use ore_ai::{Offer, Source};
use ore_core::{MailStore, MessageId, Scope, Timestamp};
use ore_feature_home::{Home, HomeHost, Quick};
use rune::{Image, Tx};

use crate::App;

impl HomeHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn home(&self) -> &Home {
        self.homes.of(self.workspace.tab().id)
    }

    fn home_mut(&mut self) -> &mut Home {
        self.homes.of_mut(self.workspace.tab().id)
    }

    fn offer(&self) -> Offer {
        self.assistant.setup().offer()
    }

    fn tabs(&self) -> Vec<MessageId> {
        let shown = self.workspace.tab().id;
        let others = self.workspace.tabs().iter().filter(|tab| tab.id != shown);
        others.filter_map(|tab| tab.left().selection.open()).collect()
    }

    fn recents(&self) -> &[MessageId] {
        self.recents.messages()
    }

    fn logo(&self, email: &str) -> Option<&Image> {
        App::logo(self, email)
    }

    fn ask(&mut self, question: &str, about: Vec<Source>) {
        self.ask_from_home(question, about);
    }

    fn search(&mut self, words: &str) {
        self.search_from_home(words);
    }

    fn open(&mut self, message: MessageId) {
        self.go_to(message);
    }

    fn show(&mut self, scope: Scope) {
        self.show_scope(scope);
    }

    fn begin(&mut self, quick: Quick, about: Vec<Source>) {
        self.begin_from_home(quick, about);
    }

    fn dictate(&mut self) -> bool {
        App::dictate(self)
    }

    fn follow_up(&mut self, message: MessageId, until: Timestamp, _: &mut Tx) {
        self.follow_up_at(message, until);
    }
}

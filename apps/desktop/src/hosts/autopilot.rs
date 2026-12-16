//! The autopilot, over the app's state: the model it asks, and the mail it files once the person
//! approves.

use ore_ai::{AskId, Setup, Starter};
use ore_core::{MailIntent, MailStore, MessageId, Scope};
use ore_feature_autopilot::{Autopilot, AutopilotHost, Wanted};
use rune::Image;

use crate::App;

impl AutopilotHost for App {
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
        self.assistant.setup()
    }

    fn set_up_assistant(&mut self) {
        App::set_up_assistant(self);
    }

    fn scope(&self) -> Scope {
        self.scope
    }

    fn suggest(&mut self, wanted: Wanted) -> AskId {
        self.assistant.suggest(wanted)
    }

    fn stop(&mut self, ask: AskId) {
        self.assistant.stop(ask);
    }

    fn carry_out(&mut self, changes: Vec<MailIntent>) {
        self.perform_together(&changes);
    }

    fn open(&mut self, message: MessageId) {
        self.go_to(message);
    }

    fn reply(&mut self, message: MessageId) {
        self.ask_about_open(message, Starter::Reply);
    }

    fn logo(&self, email: &str) -> Option<&Image> {
        App::logo(self, email)
    }
}

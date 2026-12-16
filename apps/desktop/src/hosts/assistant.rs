//! The assistant's chat, over the app's state: the model it asks, and the pane it shows in.

use ore_ai::AskId;
use ore_core::{Address, MailStore, MessageId, Selection};
use ore_feature_assistant::{Asked, AssistantHost, Drafted, Panel};
use ore_feature_workspace::Shows;

use crate::App;

impl AssistantHost for App {
    fn store(&self) -> &MailStore {
        &self.store
    }

    fn selection(&self) -> &Selection {
        &self.selection
    }

    fn panel(&self) -> &Panel {
        &self.assistant_panel
    }

    fn panel_mut(&mut self) -> &mut Panel {
        &mut self.assistant_panel
    }

    fn shows_panel(&self) -> bool {
        self.shows_pane(Shows::Chat)
    }

    fn show_panel(&mut self) {
        self.workspace.open(Shows::Chat);
    }

    fn hide_panel(&mut self) {
        self.workspace.close(Shows::Chat);
    }

    fn assistant(&self) -> &ore_ai::Setup {
        self.assistant.setup()
    }

    fn set_up_assistant(&mut self) {
        App::set_up_assistant(self);
    }

    fn reads_in(&self) -> ore_ai::Language {
        App::reads_in(self)
    }

    fn people_matching(&self, typed: &str, limit: usize) -> Vec<Address> {
        App::people_matching(self, typed, limit)
    }

    fn ask(&mut self, asked: Asked) -> AskId {
        self.assistant.ask_about(asked)
    }

    fn stop(&mut self, ask: AskId) {
        self.assistant.stop(ask);
    }

    fn show(&mut self, message: MessageId) {
        self.go_to(message);
    }

    fn can_insert(&self) -> bool {
        self.dock.takes_text()
    }

    fn write(&mut self, how: Drafted, text: String, now: f64) {
        self.write_drafted(how, text, now);
    }
}

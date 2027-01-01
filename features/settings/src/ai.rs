//! AI: the provider the assistant asks, with the person's own API key ([`key`]), the model it asks
//! ([`model`]), the language it answers and translates in, and how the person writes from each
//! account ([`style`]). Nothing is sent until the person chooses a provider; then only what they
//! ask the assistant about, when they ask.
//!
//! What is written in the page's fields, the compatible server's address and a model's name, is
//! taken into the setup once the person leaves the field, the page or Settings ([`keep_written`]).
//! Another provider, or another address, starts over: what was asked of the one before is let go,
//! so that nothing meant for it goes on to the new one.

use std::collections::HashMap;

use ore_ai::{Asking, AskingEvent, Change, Language, Provider, Setup};
use ore_ui::settings::{caption, section, setting, setting_with_detail};
use ore_ui::space;
use rune::{El, TextEdit, Tx, col};
use rune_kit::{ComboboxState, Kit, Select, SelectOption, TextInput};

use crate::{Page, SettingsHost};

pub(crate) mod key;
pub(crate) mod model;
pub(crate) mod style;

use key::KeyWork;
use style::Styles;

/// The provider choice that is none: the assistant is off.
const OFF: &str = "off";

/// The language choice that is none: the assistant follows the mail, and the computer.
const AUTOMATIC: &str = "auto";

/// How wide a field is beside its name.
const FIELD_WIDTH: f32 = 30.0 * space::GRID;

/// What lies over the page, one thing at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Over {
    /// The menu of providers.
    Providers,
    /// The menu of languages.
    Languages,
    /// The question whether to remove the provider's key.
    KeyRemoval,
}

/// What the page holds while the person sets the assistant up.
#[derive(Clone, Debug)]
pub struct AiPage {
    /// The key being written. It is here only until it goes to the credential store, or the person
    /// leaves the page.
    key: TextEdit,
    /// What is being done with a provider's key, or why the last of it failed, by the provider: each
    /// has its own, whichever is chosen by the time the credential store answers.
    keys: HashMap<Provider, KeyWork>,
    /// The compatible server's address, as written.
    endpoint: TextEdit,
    /// The chosen provider's model, as written where the provider lists none.
    model: TextEdit,
    /// The models the chosen provider lists.
    models: Asking<Vec<String>>,
    /// The search over the models listed.
    models_menu: ComboboxState,
    over: Option<Over>,
    /// How the person writes from each account: one being learned, one open to change.
    styles: Styles,
}

impl Default for AiPage {
    fn default() -> Self {
        Self {
            key: TextEdit::default().secure(),
            keys: HashMap::new(),
            endpoint: TextEdit::default(),
            model: TextEdit::default(),
            models: Asking::Idle,
            models_menu: ComboboxState::default(),
            over: None,
            styles: Styles::default(),
        }
    }
}

impl AiPage {
    /// Takes up `setup` as kept: the address and the model it holds fill their fields, which say
    /// what the setup does from then on, but for what is being written in them.
    pub fn load(&mut self, setup: &Setup) {
        self.endpoint.replace_text(setup.endpoint.clone());
        self.model.replace_text(model::chosen(setup).to_owned());
    }

    /// Puts away what is open over the page, the key being written and what went wrong, as the
    /// person leaves the page. The models are listed again when it next opens: by then the provider
    /// may offer others, or be back in reach.
    pub(crate) fn close(&mut self) {
        self.key.replace_text(String::new());
        self.keys.retain(|_, work| !matches!(work, KeyWork::Failed(_)));
        self.over = None;
        self.styles.close();
        self.relist();
    }

    /// Opens `menu`, or closes it where it is the one open.
    fn toggle(&mut self, menu: Over) {
        self.over = (self.over != Some(menu)).then_some(menu);
    }

    /// Lets go of the models listed, or being listed: they are listed anew once they are wanted.
    fn relist(&mut self) {
        self.models.step(AskingEvent::Stop);
        self.models_menu.close();
    }
}

pub(crate) fn view<H: SettingsHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> El {
    let setup = host.ai_setup();
    let page = host.settings().ai();
    let mut rows = vec![provider_row(host, k, layer)];
    let Some(provider) = setup.provider else {
        return section(k, "Assistant", rows);
    };
    if provider == Provider::Compatible {
        rows.push(endpoint_row::<H>(setup, page, k));
    }
    rows.push(key::view::<H>(setup, page, provider, k, layer));
    rows.push(model::view::<H>(setup, page, provider, k, layer));
    rows.push(language_row(host, k, layer));
    col()
        .w_full()
        .gap(space::LG)
        .child(section(k, "Assistant", rows))
        .child(style::view(host, provider, k))
        .child(section(k, "Privacy", vec![privacy(provider, k)]))
}

fn provider_row<H: SettingsHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> El {
    let label = "Provider";
    let mut options = vec![SelectOption::new(OFF, "Off")];
    options.extend(Provider::ALL.map(|provider| SelectOption::new(provider.name(), provider.title())));
    let chosen = host.ai_setup().provider.map_or(OFF, Provider::name);
    let control = Select::options("settings-ai-provider", &options)
        .current(Some(chosen))
        .label(label)
        .open(host.settings().ai().over == Some(Over::Providers))
        .on_toggle(|host: &mut H| host.settings_mut().ai_mut().toggle(Over::Providers))
        .on_close(|host: &mut H| host.settings_mut().ai_mut().over = None)
        .on_choose(|host: &mut H, id: &str, _| choose_provider(host, Provider::named(id)))
        .build(k, layer);
    let detail = "Ask about your mail, sum it up, translate it and write with a model of your choosing, on your own \
                  API key. Off, Ore sends nothing.";
    setting(k, label, detail, control)
}

fn endpoint_row<H: SettingsHost>(setup: &Setup, page: &AiPage, k: &Kit) -> El {
    let label = "Server address";
    let problem = match setup.endpoint(Provider::Compatible) {
        Err(problem) if !setup.endpoint.is_empty() => Some(problem),
        _ => None,
    };
    let control = written_field::<H>(&page.endpoint, |page| &mut page.endpoint)
        .label(label)
        .placeholder("http://localhost:11434/v1")
        .invalid(problem.is_some())
        .build(k)
        .key("settings-ai-endpoint");
    let detail = match problem {
        Some(problem) => caption(k, problem.to_string(), true),
        None => caption(
            k,
            "Where its OpenAI-compatible API is: on this computer, as Ollama or LM Studio serve one, or a service’s.",
            false,
        ),
    };
    setting_with_detail(k, label, detail.key("settings-ai-endpoint-detail"), control)
}

/// A field whose words, `written`, are taken into the setup as the person presses Return or leaves
/// it ([`keep_written`]).
fn written_field<H: SettingsHost>(written: &TextEdit, field: fn(&mut AiPage) -> &mut TextEdit) -> TextInput {
    TextInput::new(written)
        .width(Some(FIELD_WIDTH))
        .spellcheck(false)
        .on_edit(move |host: &mut H| field(host.settings_mut().ai_mut()))
        .on_submit(|host: &mut H, _: &mut Tx| keep_written(host))
        .on_focus_change(|host: &mut H, focused, _: &mut Tx| {
            if !focused {
                keep_written(host);
            }
        })
}

/// The language the assistant writes in and translates into: one of those it knows, each by the
/// name its writers give it, or none, to follow the mail and the computer.
fn language_row<H: SettingsHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> El {
    let label = "Language";
    let titles = Language::ALL.map(Language::title);
    let mut options = vec![SelectOption::new(AUTOMATIC, "Automatic")];
    options
        .extend(Language::ALL.iter().zip(&titles).map(|(language, title)| SelectOption::new(language.code(), title)));
    let chosen = host.ai_setup().language.map_or(AUTOMATIC, Language::code);
    let control = Select::options("settings-ai-language", &options)
        .current(Some(chosen))
        .label(label)
        .open(host.settings().ai().over == Some(Over::Languages))
        .on_toggle(|host: &mut H| host.settings_mut().ai_mut().toggle(Over::Languages))
        .on_close(|host: &mut H| host.settings_mut().ai_mut().over = None)
        .on_choose(|host: &mut H, id: &str, _| {
            host.settings_mut().ai_mut().over = None;
            host.change_ai(Change::Language(Language::coded(id)));
        })
        .build(k, layer);
    let detail = "What mail is translated into, and summaries and answers are written in. Automatic translates \
                  into this computer’s language and answers in the mail’s.";
    setting(k, label, detail, control)
}

/// What goes where, said plainly beside the provider it goes to.
fn privacy(provider: Provider, k: &Kit) -> El {
    let words = format!(
        "Only when you ask the assistant, Ore sends {} the mail you ask about or the draft you’re working on, and \
         nothing else. What it keeps of them, and for how long, is up to its terms.",
        provider.who()
    );
    setting_with_detail(k, "What’s sent", caption(k, words, false).key("settings-ai-privacy"), None)
}

/// Asks `provider` from now on, or none: the page starts over on it, its model in the field.
fn choose_provider<H: SettingsHost>(host: &mut H, provider: Option<Provider>) {
    host.settings_mut().ai_mut().over = None;
    // What is written is for the provider until now.
    keep_written(host);
    if !host.change_ai(Change::Provider(provider)) {
        return;
    }
    start_over(host);
    let model = model::chosen(host.ai_setup()).to_owned();
    let page = host.settings_mut().ai_mut();
    page.key.replace_text(String::new());
    page.model.replace_text(model);
}

/// Takes the address and the model into the setup as written, while the page shows. They stay in
/// their fields too: Rune tells a field that it lost the keyboard a frame after the field is gone.
pub(crate) fn keep_written<H: SettingsHost>(host: &mut H) {
    if host.settings().page() != Some(Page::Ai) {
        return;
    }
    let page = host.settings().ai();
    let (endpoint, model) = (page.endpoint.text.clone(), page.model.text.clone());
    if host.change_ai(Change::Endpoint(endpoint)) {
        start_over(host);
    }
    if let Some(provider) = host.ai_setup().provider {
        host.change_ai(Change::Model(provider, model));
    }
}

/// Lets go of what was asked of the provider, or the server, until now: the mail a style was to be
/// learned from goes to no other, and the models list again.
fn start_over<H: SettingsHost>(host: &mut H) {
    style::stop(host);
    host.settings_mut().ai_mut().relist();
}

#[cfg(test)]
mod tests;

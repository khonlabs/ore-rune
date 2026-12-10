//! AI: the provider the assistant asks, with the person's own API key, the model it asks, the
//! language it answers and translates in, and how the person writes from each account
//! ([`style`]). Nothing is sent until the person chooses a provider;
//! then only what they ask the assistant about, when they ask. The key goes from its field to the
//! system's credential store and is never shown again ([`SettingsHost::keep_key`]); the models are
//! listed by the provider once it can be reached ([`wants_models`]), and one is typed where it
//! lists none.

use ore_ai::{AskId, Asking, AskingEvent, Change, Failure, Language, Provider, Setup, Unready};
use ore_core::Secret;
use ore_core::document::Href;
use ore_ui::settings::{section, setting, setting_with_detail};
use ore_ui::space;
use rune::{El, TextEdit, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, Combobox, ComboboxOption, ComboboxState, ControlSize, Kit, Loader, Select, SelectOption,
    State as Enabled, TextInput,
};

use crate::{Page, SettingsHost};

pub(crate) mod style;

use style::Styles;

/// The provider choice that is none: the assistant is off.
const OFF: &str = "off";

/// The language choice that is none: the assistant follows the mail, and the computer.
const AUTOMATIC: &str = "auto";

/// A menu of the page's own, one open at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Provider,
    Language,
}

/// How wide a field is beside its name.
const FIELD_WIDTH: f32 = 30.0 * space::GRID;

/// What the page holds while the person sets the assistant up.
#[derive(Clone, Debug)]
pub struct AiPage {
    /// The key being written. It is here only until it goes to the credential store, and the
    /// field empties as it does.
    key: TextEdit,
    /// The compatible server's address, as written: taken into the setup once the person leaves
    /// the field.
    endpoint: TextEdit,
    /// The model, as written where the provider lists none.
    model: TextEdit,
    /// The menu that is open, of the provider's and the language's.
    menu: Option<Menu>,
    /// The search over the models listed.
    models_menu: ComboboxState,
    /// A key on its way into the credential store, or out of it.
    keeping: Asking<()>,
    /// The models the chosen provider lists.
    models: Asking<Vec<String>>,
    /// How the person writes from each account: one being learned, one open to change.
    pub(crate) styles: Styles,
}

impl Default for AiPage {
    fn default() -> Self {
        Self {
            key: TextEdit::default().secure(),
            endpoint: TextEdit::default(),
            model: TextEdit::default(),
            menu: None,
            models_menu: ComboboxState::default(),
            keeping: Asking::Idle,
            models: Asking::Idle,
            styles: Styles::default(),
        }
    }
}

impl AiPage {
    /// Takes up `setup` as kept: the address and model it holds fill their fields.
    pub fn load(&mut self, setup: &Setup) {
        self.endpoint.replace_text(setup.endpoint.clone());
        let model = setup.provider.map(|provider| setup.model(provider)).unwrap_or_default();
        self.model.replace_text(model.to_owned());
    }

    /// The models are being listed, as `ask`.
    pub fn models_sent(&mut self, ask: AskId) {
        self.models.step(AskingEvent::Sent(ask));
    }

    /// Closes what is open over the page, as Settings closes.
    pub(crate) fn close(&mut self) {
        self.menu = None;
        self.models_menu.close();
        self.styles.close();
    }

    /// Opens `menu`, or closes it where it is the one open.
    fn toggle(&mut self, menu: Menu) {
        self.menu = (self.menu != Some(menu)).then_some(menu);
    }

    /// Lists the models again, the next time they are wanted: the key or the address changed.
    fn relist(&mut self) {
        self.models.step(AskingEvent::Stop);
        self.models_menu.close();
    }
}

/// The provider whose models the page wants listed: it is shown, the provider can be reached, and
/// its models aren't listed or being listed. The host lists them and says so
/// ([`AiPage::models_sent`]), then hands them back with [`models_listed`].
pub fn wants_models<H: SettingsHost>(host: &H) -> Option<Provider> {
    let settings = host.settings();
    if settings.page() != Some(Page::Ai) || !matches!(settings.ai().models, Asking::Idle) {
        return None;
    }
    let setup = host.ai_setup();
    let provider = setup.provider?;
    setup.reachable(provider).is_ok().then_some(provider)
}

/// The models listing `ask` brought. True when the page changed.
pub fn models_listed<H: SettingsHost>(host: &mut H, ask: AskId, listed: Result<Vec<String>, Failure>) -> bool {
    host.settings_mut().ai_mut().models.step(AskingEvent::Came(ask, listed))
}

/// How keeping or forgetting a key, as `ask`, went: the host has changed the setup when it did
/// ([`Change::Key`]), and the models list again with the key as it is now. True when the page
/// changed.
pub fn key_kept<H: SettingsHost>(host: &mut H, ask: AskId, kept: Result<(), Failure>) -> bool {
    let page = host.settings_mut().ai_mut();
    if !page.keeping.waits_for(ask) {
        return false;
    }
    match kept {
        Ok(()) => {
            page.keeping.step(AskingEvent::Stop);
            page.relist();
        }
        Err(why) => {
            page.keeping.step(AskingEvent::Came(ask, Err(why)));
        }
    }
    true
}

pub(crate) fn view<H: SettingsHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> El {
    let setup = host.ai_setup();
    let page = host.settings().ai();
    let mut rows = vec![provider_row(host, k, layer)];
    let Some(provider) = setup.provider else {
        return col().w_full().gap(space::LG).child(section(k, "Assistant", rows));
    };
    if provider == Provider::Compatible {
        rows.push(endpoint_row::<H>(setup, page, k));
    }
    rows.push(key_row::<H>(setup, page, provider, k));
    rows.push(model_row(host, provider, k, layer));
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
        .open(host.settings().ai().menu == Some(Menu::Provider))
        .on_toggle(|host: &mut H| host.settings_mut().ai_mut().toggle(Menu::Provider))
        .on_close(|host: &mut H| host.settings_mut().ai_mut().menu = None)
        .on_choose(|host: &mut H, id: &str, _| choose_provider(host, Provider::named(id)))
        .build(k, layer);
    let detail = "Ask about your mail, sum it up, translate it and write with a model you bring your own key to. \
                  Off, Ore sends nothing.";
    setting(k, label, detail, control)
}

fn endpoint_row<H: SettingsHost>(setup: &Setup, page: &AiPage, k: &Kit) -> El {
    let label = "Server address";
    let problem = match setup.endpoint(Provider::Compatible) {
        Err(problem) if !setup.endpoint.is_empty() => Some(problem),
        _ => None,
    };
    let control = TextInput::new(&page.endpoint)
        .width(Some(FIELD_WIDTH))
        .label(label)
        .placeholder("http://localhost:11434/v1")
        .spellcheck(false)
        .invalid(problem.is_some())
        .on_edit(|host: &mut H| &mut host.settings_mut().ai_mut().endpoint)
        .on_submit(|host: &mut H, _: &mut Tx| keep_endpoint(host))
        .on_focus_change(|host: &mut H, focused, _: &mut Tx| {
            if !focused {
                keep_endpoint(host);
            }
        })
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

fn key_row<H: SettingsHost>(setup: &Setup, page: &AiPage, provider: Provider, k: &Kit) -> El {
    let label = "API key";
    let control = match (&page.keeping, setup.has_key(provider)) {
        (Asking::Waiting(_), _) => row()
            .gap(space::SM)
            .center_y()
            .child(Loader::new().size(space::MD).color(k.c.icon_faint).build(k))
            .child(text("Saving…").font(k.ty.ui).color(k.c.text_muted))
            .key("settings-ai-key-saving"),
        (_, true) => Button::new("Remove Key")
            .variant(ButtonVariant::Danger)
            .on_press(move |host: &mut H| forget_key(host, provider))
            .build(k)
            .key("settings-ai-key-remove"),
        (_, false) => {
            let field = TextInput::new(&page.key)
                .width(Some(FIELD_WIDTH - 9.0 * space::GRID))
                .label(label)
                .placeholder(if provider.needs_key() { "Paste your key" } else { "Optional" })
                .spellcheck(false)
                .on_edit(|host: &mut H| &mut host.settings_mut().ai_mut().key)
                .on_submit(move |host: &mut H, _: &mut Tx| keep_key(host, provider))
                .build(k)
                .key("settings-ai-key");
            let mut save = Button::new("Save").on_press(move |host: &mut H| keep_key(host, provider));
            if page.key.text.trim().is_empty() {
                save = save.state(Enabled::Disabled);
            }
            row().gap(space::SM).center_y().child(field).child(save.build(k).key("settings-ai-key-save"))
        }
    };
    let words = match (&page.keeping, setup.has_key(provider)) {
        (Asking::Failed(why), _) => caption(k, why.to_string(), true),
        (_, true) => caption(k, "Saved in this computer’s credential store, never in Ore’s files.", false),
        (_, false) if !provider.needs_key() => {
            caption(k, "Only if the server asks for one: one on this computer seldom does.", false)
        }
        (_, false) => caption(k, "Kept in this computer’s credential store, never in Ore’s files.", false),
    };
    let mut detail = col().gap(space::XS).child(words.key("settings-ai-key-detail"));
    if let (Some(page), false) = (provider.key_page().and_then(Href::parse), setup.has_key(provider)) {
        let link = Button::new(format!("Get a key from {}", provider.who()))
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .on_press(move |host: &mut H, tx: &mut Tx| host.open_link(&page, tx))
            .build(k)
            .key("settings-ai-key-page");
        detail = detail.child(row().child(link));
    }
    setting_with_detail(k, label, detail, control)
}

fn model_row<H: SettingsHost>(host: &H, provider: Provider, k: &Kit, layer: &mut Vec<El>) -> El {
    let label = "Model";
    let setup = host.ai_setup();
    let page = host.settings().ai();
    let chosen = setup.model(provider);
    let listed = page.models.answer().filter(|models| !models.is_empty());
    let control = match (&page.models, listed) {
        (Asking::Waiting(_), _) => row()
            .gap(space::SM)
            .center_y()
            .child(Loader::new().size(space::MD).color(k.c.icon_faint).build(k))
            .child(text("Loading models…").font(k.ty.ui).color(k.c.text_muted))
            .key("settings-ai-models-loading"),
        (_, Some(models)) => {
            let options: Vec<ComboboxOption> = models.iter().map(|model| ComboboxOption::new(model, model)).collect();
            let shown = if chosen.is_empty() { "Choose a model" } else { chosen };
            let trigger =
                Select::new::<&str>("settings-ai-model-value", &[]).current(Some(shown)).label(label).trigger(k);
            Combobox::new("settings-ai-model", &page.models_menu, &options, |host: &mut H| {
                &mut host.settings_mut().ai_mut().models_menu
            })
            .label(label)
            .current((!chosen.is_empty()).then_some(chosen))
            .trigger(trigger)
            .search_placeholder("Search models")
            .empty_message("No model by that name")
            .on_choose(move |host: &mut H, id: &str, _| choose_model(host, provider, id))
            .build(k, layer)
        }
        (_, None) => TextInput::new(&page.model)
            .width(Some(FIELD_WIDTH))
            .label(label)
            .placeholder("Model name")
            .spellcheck(false)
            .on_edit(|host: &mut H| &mut host.settings_mut().ai_mut().model)
            .on_submit(move |host: &mut H, _: &mut Tx| keep_typed_model(host, provider))
            .on_focus_change(move |host: &mut H, focused, _: &mut Tx| {
                if !focused {
                    keep_typed_model(host, provider);
                }
            })
            .build(k)
            .key("settings-ai-model-name"),
    };
    let unready = setup.reachable(provider).err();
    let words = match (&page.models, unready) {
        (_, Some(Unready::NoKey)) => caption(k, "Add your API key to choose from the models it offers.", false),
        (_, Some(Unready::NoEndpoint(_))) => caption(k, "Enter the server’s address to choose from its models.", false),
        (Asking::Failed(why), _) => caption(k, format!("{why} Type the model’s name instead."), true),
        (Asking::Answered(models), _) if models.is_empty() => {
            caption(k, "It lists no models. Type the name of the one to use.", false)
        }
        (_, _) if chosen.is_empty() => caption(k, "The assistant is ready once you choose one.", false),
        _ => caption(k, "Larger models write better; smaller ones answer faster and cost less.", false),
    };
    let mut detail = col().gap(space::XS).child(words.key("settings-ai-model-detail"));
    if matches!(page.models, Asking::Failed(_)) {
        let again = Button::new("Try Again")
            .variant(ButtonVariant::GhostMuted)
            .control_size(ControlSize::Small)
            .on_press(|host: &mut H| host.settings_mut().ai_mut().relist())
            .build(k)
            .key("settings-ai-models-again");
        detail = detail.child(row().child(again));
    }
    setting_with_detail(k, label, detail, control)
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
        .open(host.settings().ai().menu == Some(Menu::Language))
        .on_toggle(|host: &mut H| host.settings_mut().ai_mut().toggle(Menu::Language))
        .on_close(|host: &mut H| host.settings_mut().ai_mut().menu = None)
        .on_choose(|host: &mut H, id: &str, _| {
            host.settings_mut().ai_mut().menu = None;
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

fn caption(k: &Kit, words: impl Into<String>, warns: bool) -> El {
    text(words.into()).font(k.ty.caption()).color(if warns { k.c.warning.fg } else { k.c.text_muted }).wrap()
}

/// Asks `provider` from now on, or none: the page starts over on it, its model in the field.
fn choose_provider<H: SettingsHost>(host: &mut H, provider: Option<Provider>) {
    host.settings_mut().ai_mut().menu = None;
    if !host.change_ai(Change::Provider(provider)) {
        return;
    }
    let model = provider.map(|provider| host.ai_setup().model(provider).to_owned()).unwrap_or_default();
    let page = host.settings_mut().ai_mut();
    page.key.replace_text(String::new());
    page.model.replace_text(model);
    page.keeping.step(AskingEvent::Stop);
    page.relist();
}

/// Sends the key written to the credential store for `provider`, the field emptied as it goes.
fn keep_key<H: SettingsHost>(host: &mut H, provider: Provider) {
    let page = host.settings_mut().ai_mut();
    let written = page.key.text.trim().to_owned();
    if written.is_empty() || page.keeping.is_waiting() {
        return;
    }
    page.key.replace_text(String::new());
    let ask = host.keep_key(provider, Secret::new(written));
    host.settings_mut().ai_mut().keeping.step(AskingEvent::Sent(ask));
}

fn forget_key<H: SettingsHost>(host: &mut H, provider: Provider) {
    if host.settings().ai().keeping.is_waiting() {
        return;
    }
    let ask = host.forget_key(provider);
    host.settings_mut().ai_mut().keeping.step(AskingEvent::Sent(ask));
}

/// Takes the address written into the setup: the models list again from there.
fn keep_endpoint<H: SettingsHost>(host: &mut H) {
    let written = host.settings().ai().endpoint.text.clone();
    if host.change_ai(Change::Endpoint(written)) {
        host.settings_mut().ai_mut().relist();
    }
}

fn choose_model<H: SettingsHost>(host: &mut H, provider: Provider, model: &str) {
    host.change_ai(Change::Model(provider, model.to_owned()));
    host.settings_mut().ai_mut().model.replace_text(model.to_owned());
}

fn keep_typed_model<H: SettingsHost>(host: &mut H, provider: Provider) {
    let written = host.settings().ai().model.text.clone();
    host.change_ai(Change::Model(provider, written));
}

#[cfg(test)]
mod tests;

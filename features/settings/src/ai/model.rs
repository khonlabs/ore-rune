//! Model: which of the provider's models the assistant asks. The provider lists them once it can be
//! reached, each time the page opens ([`wants_models`]); where it lists none, the person types the
//! name of one. Why the list didn't come, and what to do about it, stands in the row.

use ore_ai::{AskId, Asking, AskingEvent, Change, Failure, Provider, Setup, Unready};
use ore_ui::settings::{caption, setting_with_detail};
use ore_ui::{space, widgets};
use rune::{El, col, row};
use rune_kit::{Button, Combobox, ComboboxOption, ControlSize, Kit, Select};

use super::{AiPage, FIELD_WIDTH, written_field};
use crate::{Page, SettingsHost};

impl AiPage {
    /// The models are being listed, as `ask`.
    pub fn models_sent(&mut self, ask: AskId) {
        self.models.step(AskingEvent::Sent(ask));
    }

    /// The models the provider listed to choose from; none while it listed none.
    fn listed(&self) -> Option<&[String]> {
        self.models.answer().map(Vec::as_slice).filter(|models| !models.is_empty())
    }
}

/// The model of the provider chosen; empty while there is none.
pub(super) fn chosen(setup: &Setup) -> &str {
    setup.provider.map_or("", |provider| setup.model(provider))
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

pub(super) fn view<H: SettingsHost>(
    setup: &Setup,
    page: &AiPage,
    provider: Provider,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let label = "Model";
    let chosen = setup.model(provider);
    let control = match (&page.models, page.listed()) {
        (Asking::Waiting(_), _) => widgets::working(k, "Loading models…").key("settings-ai-models-loading"),
        (_, Some(models)) => {
            let options: Vec<ComboboxOption> = models.iter().map(|model| ComboboxOption::new(model, model)).collect();
            let shown = if chosen.is_empty() { "Choose a model" } else { chosen };
            // A server may name its models by their whole path: no wider than a field, for the words.
            let trigger = Select::new::<&str>("settings-ai-model-value", &[])
                .current(Some(shown))
                .label(label)
                .trigger(k)
                .max_w(FIELD_WIDTH);
            Combobox::new("settings-ai-model", &page.models_menu, &options, |host: &mut H| {
                &mut host.settings_mut().ai_mut().models_menu
            })
            .label(label)
            .current((!chosen.is_empty()).then_some(chosen))
            .trigger(trigger)
            .search_placeholder("Search models")
            .empty_message("No model by that name")
            .on_choose(move |host: &mut H, id: &str, _| choose(host, provider, id))
            .build(k, layer)
        }
        (_, None) => written_field::<H>(&page.model, |page| &mut page.model)
            .label(label)
            .placeholder("Model name")
            .build(k)
            .key("settings-ai-model-name"),
    };
    let (words, warns) = says(setup, page, provider);
    let mut detail = col().gap(space::XS).child(caption(k, words, warns).key("settings-ai-model-detail"));
    if matches!(page.models, Asking::Answered(_) | Asking::Failed(_)) && page.listed().is_none() {
        let again = Button::new("List Again")
            .control_size(ControlSize::Small)
            .on_press(|host: &mut H| host.settings_mut().ai_mut().relist())
            .build(k)
            .key("settings-ai-models-again");
        detail = detail.child(row().child(again));
    }
    setting_with_detail(k, label, detail, control)
}

/// What the row says of the model, or of the list to choose it from, and whether it warns.
fn says(setup: &Setup, page: &AiPage, provider: Provider) -> (String, bool) {
    let chosen = setup.model(provider);
    let quiet = |words: &str| (words.to_owned(), false);
    match (setup.reachable(provider), &page.models) {
        (Err(Unready::NoKey), _) => quiet("Add your API key to choose from the models it offers."),
        (Err(Unready::NoEndpoint(_)), _) => quiet("Enter the server’s address to choose from its models."),
        (_, Asking::Failed(why)) => (unlisted(why, setup.has_key(provider)), true),
        (_, Asking::Answered(models)) if models.is_empty() => {
            quiet("It lists no models. Type the name of the one to use.")
        }
        _ if chosen.is_empty() => quiet("The assistant is ready once you choose one."),
        (_, Asking::Answered(models)) if models.iter().all(|model| model != chosen) => {
            let who = provider.who();
            (format!("“{chosen}” isn’t on the list from {who}. It may still answer; if not, choose another."), true)
        }
        _ => quiet("Larger models write better; smaller ones answer faster and cost less."),
    }
}

/// Why the models weren't listed, and what the person can do: where the key is at fault, that is what
/// to set right; elsewhere the model can be named without a list. `keyed` says whether the list was
/// asked for with a key.
fn unlisted(why: &Failure, keyed: bool) -> String {
    match why {
        Failure::KeyRefused(_) if keyed => format!("{why} Remove it above and save another."),
        Failure::KeyRefused(_) => "The server asks for an API key. Save yours above.".to_owned(),
        Failure::KeyUnread(_) => why.to_string(),
        // No model was asked for: what isn't there is the list.
        Failure::NoModel(_) => "There is no list of models at this address. Type the model’s name instead.".to_owned(),
        _ => format!("{why} Type the model’s name instead."),
    }
}

fn choose<H: SettingsHost>(host: &mut H, provider: Provider, model: &str) {
    host.change_ai(Change::Model(provider, model.to_owned()));
    host.settings_mut().ai_mut().model.replace_text(model.to_owned());
}

#[cfg(test)]
mod tests;

//! API key: the person's own, for the provider chosen. It goes from its field to the system's
//! credential store and is never shown again ([`SettingsHost::keep_key`]); the page knows only
//! whether there is one ([`Setup::has_key`]). The store may take as long as the person takes to
//! unlock it, and they may choose another provider meanwhile, so what is being done with a key
//! belongs to its provider. Removing one is asked about first.

use ore_ai::{Change, Failure, Provider, Setup};
use ore_core::Secret;
use ore_core::document::Href;
use ore_ui::settings::{caption, setting_with_detail};
use ore_ui::space;
use ore_ui::widgets::{self, Answer, Confirm};
use rune::{El, Tx, col, row};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextInput};

use super::{AiPage, FIELD_WIDTH, Over};
use crate::SettingsHost;

/// What is being done with a provider's key, until the credential store answers; or why the last of
/// it failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum KeyWork {
    Saving,
    Removing,
    Failed(Failure),
}

/// How saving or removing `provider`'s key went: the host has changed the setup when it did
/// ([`Change::Key`]), and the models list again with the key as it is now.
pub fn key_kept<H: SettingsHost>(host: &mut H, provider: Provider, done: Result<(), Failure>) {
    let keys = &mut host.settings_mut().ai_mut().keys;
    match done {
        Ok(()) => {
            keys.remove(&provider);
            relist(host, provider);
        }
        Err(why) => {
            keys.insert(provider, KeyWork::Failed(why));
        }
    }
}

/// A request found no key of `provider`'s in the credential store, whatever the setup says: the
/// setup says so too from now on, and the page asks for one again. True when that is news.
pub fn key_missing<H: SettingsHost>(host: &mut H, provider: Provider) -> bool {
    let news = host.change_ai(Change::Key(provider, false));
    if news {
        relist(host, provider);
    }
    news
}

/// Lists the models again with `provider`'s key as it is now, where it is the provider chosen.
fn relist<H: SettingsHost>(host: &mut H, provider: Provider) {
    if host.ai_setup().provider == Some(provider) {
        host.settings_mut().ai_mut().relist();
    }
}

pub(super) fn view<H: SettingsHost>(
    setup: &Setup,
    page: &AiPage,
    provider: Provider,
    k: &Kit,
    layer: &mut Vec<El>,
) -> El {
    let (work, has_key) = (page.keys.get(&provider), setup.has_key(provider));
    let control = match work {
        Some(KeyWork::Saving) => widgets::working(k, "Saving…").key("settings-ai-key-saving"),
        Some(KeyWork::Removing) => widgets::working(k, "Removing…").key("settings-ai-key-removing"),
        _ if has_key => {
            if page.over == Some(Over::KeyRemoval) {
                confirm_removal::<H>(provider, k, layer);
            }
            Button::new("Remove…").on_press(ask_removal::<H>).build(k).key("settings-ai-key-remove")
        }
        _ => field::<H>(setup, page, provider, k),
    };
    let words = match work {
        Some(KeyWork::Failed(why)) => caption(k, why.to_string(), true),
        _ if has_key => caption(k, "Saved in this computer’s credential store, never in Ore’s files.", false),
        _ if provider.needs_key() => {
            caption(k, "Goes to this computer’s credential store, never to Ore’s files.", false)
        }
        _ if takes_key(setup, provider) => {
            caption(k, "Only if the server asks for one, and for this server alone.", false)
        }
        _ => caption(k, "Enter the server’s address first: its key goes to that server alone.", false),
    };
    let mut detail = col().gap(space::XS).child(words.key("settings-ai-key-detail"));
    if let (Some(page), false) = (provider.key_page().and_then(Href::parse), has_key) {
        let link = Button::new(format!("Get a key from {}", provider.who()))
            .control_size(ControlSize::Small)
            .on_press(move |host: &mut H, tx: &mut Tx| host.open_link(&page, tx))
            .build(k)
            .key("settings-ai-key-page");
        detail = detail.child(row().child(link));
    }
    setting_with_detail(k, "API key", detail, control)
}

/// The field the key is written in, and Save beside it, as wide together as the page's other fields.
fn field<H: SettingsHost>(setup: &Setup, page: &AiPage, provider: Provider, k: &Kit) -> El {
    let written = TextInput::new(&page.key)
        .width(None)
        .label("API key")
        .placeholder(if provider.needs_key() { "Paste your key" } else { "Optional" })
        .spellcheck(false)
        .on_edit(|host: &mut H| &mut host.settings_mut().ai_mut().key)
        .on_submit(move |host: &mut H, _: &mut Tx| save(host, provider))
        .build(k)
        .key("settings-ai-key");
    let save = Button::new("Save")
        .disabled(page.key.text.trim().is_empty() || !takes_key(setup, provider))
        .on_press(move |host: &mut H| save(host, provider))
        .build(k)
        .key("settings-ai-key-save");
    row()
        .w(FIELD_WIDTH)
        .gap(space::SM)
        .center_y()
        .child(col().grow(1.0).min_w(0.0).child(written))
        .child(save)
        .key("settings-ai-key-field")
}

/// Whether there is a server of `provider`'s to save a key for.
fn takes_key(setup: &Setup, provider: Provider) -> bool {
    setup.endpoint(provider).is_ok()
}

/// Sends the key written to the credential store for `provider`, the field emptied as it goes.
fn save<H: SettingsHost>(host: &mut H, provider: Provider) {
    let written = host.settings().ai().key.text.trim().to_owned();
    if written.is_empty() || !takes_key(host.ai_setup(), provider) {
        return;
    }
    let page = host.settings_mut().ai_mut();
    page.key.replace_text(String::new());
    page.keys.insert(provider, KeyWork::Saving);
    host.keep_key(provider, Secret::new(written));
}

fn ask_removal<H: SettingsHost>(host: &mut H) {
    host.settings_mut().ai_mut().over = Some(Over::KeyRemoval);
}

/// The question before `provider`'s key is removed: most providers show a key only as it is made, so
/// one removed may be one to make anew.
fn confirm_removal<H: SettingsHost>(provider: Provider, k: &Kit, layer: &mut Vec<El>) {
    let after = if provider.needs_key() {
        "The assistant stops until you save another."
    } else {
        "The assistant asks the server without one."
    };
    let says = format!("{after} The key itself stays good: to end it, revoke it where you got it.");
    Confirm {
        key: "settings-ai-remove-key",
        title: format!("Remove your API key for {}?", provider.who()),
        body: Some(widgets::dialog_text(k, says)),
        go: Answer { says: "Remove Key", key: "settings-ai-remove-key-confirm", variant: ButtonVariant::Danger },
        stay: Answer { says: "Cancel", key: "settings-ai-remove-key-cancel", variant: ButtonVariant::Submit },
        stay_first: false,
    }
    .build(
        k,
        move |host: &mut H| remove(host, provider),
        |host: &mut H, _: &mut Tx| host.settings_mut().ai_mut().over = None,
        layer,
    );
}

fn remove<H: SettingsHost>(host: &mut H, provider: Provider) {
    let page = host.settings_mut().ai_mut();
    page.over = None;
    page.keys.insert(provider, KeyWork::Removing);
    host.forget_key(provider);
}

#[cfg(test)]
mod tests;

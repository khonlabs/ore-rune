//! The chats kept, listed from the panel's bar: the ones something was answered in, the one
//! last asked in first. Choosing one goes back to it, opening the conversation it is about where
//! it is about one; the chat stays beside whatever is open until the person chooses other mail.
//! The list also deletes the chat that shows, and, once the person says so again, every chat.

use ore_ai::{AskId, Source};
use ore_core::{MailStore, Timestamp};
use ore_ui::{format, icons, space};
use rune::{El, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem};

use crate::chat::{Chat, ChatId};
use crate::panel::LIST_WIDTH;
use crate::{Aside, AssistantHost, Panel, Staying, follow};

/// The most chats the list shows: the ones last asked in. An older one shows again beside the
/// mail it is about.
const LISTED: usize = 12;

impl Panel {
    /// The chats something was answered in, the one last asked in first.
    fn kept(&self) -> Vec<&Chat> {
        let mut kept: Vec<&Chat> = self.chats.iter().filter(|chat| !chat.exchanges().is_empty()).collect();
        kept.sort_by_key(|chat| std::cmp::Reverse((chat.kept().used(), chat.id().0)));
        kept
    }
}

/// What a chat's row says: what it is about, and under it what was first asked and when it was
/// last asked in. A chat about no mail goes by its first question.
fn row_of(chat: &Chat, store: &MailStore, now: Timestamp) -> (String, String) {
    let asked = chat.exchanges().first().map(|first| first.question.as_str()).unwrap_or_default();
    let asked = asked.split_whitespace().collect::<Vec<_>>().join(" ");
    let when = chat.kept().used().map(|used| format::short_date(used, now)).unwrap_or_default();
    match chat.about() {
        Some(about) => (about.title(store), format!("{asked} · {when}")),
        None => (asked, when),
    }
}

/// The bar's button that lists the chats kept, and its menu; none while no chat is kept.
pub(crate) fn button<H: AssistantHost>(host: &H, k: &Kit, layer: &mut Vec<El>) -> Option<El> {
    let panel = host.panel();
    let kept = panel.kept();
    if kept.is_empty() {
        return None;
    }
    let open = panel.aside == Aside::History;
    let trigger = IconButton::new(&icons::CLOCK)
        .variant(IconButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .label("Chat History")
        .help("Go back to an earlier chat")
        .expanded(open)
        .on_press(move |host: &mut H| host.panel_mut().aside = if open { Aside::Nothing } else { Aside::History })
        .build(k)
        .key("assistant-history");
    let (store, now) = (host.store(), format::now());
    let mut menu = Menu::new("assistant-history-menu")
        .label("Chat history")
        .trigger(trigger)
        .open(open)
        .max_width(LIST_WIDTH)
        .on_close(|host: &mut H| host.panel_mut().aside = Aside::Nothing)
        .group_label("Chats");
    for chat in kept.iter().take(LISTED) {
        let (id, (title, detail)) = (chat.id(), row_of(chat, store, now));
        menu = menu.item(
            MenuItem::new(title)
                .key(format!("assistant-history-{}", id.0))
                .description(detail)
                .checked(Some(id) == panel.shown)
                .on_select(move |host: &mut H| resume(host, id)),
        );
    }
    menu = menu.separator();
    if panel.shown_chat().is_some_and(|chat| !chat.exchanges().is_empty()) {
        menu = menu.item(
            MenuItem::new("Delete This Chat")
                .key("assistant-history-delete")
                .danger(true)
                .on_select(|host: &mut H| delete(host)),
        );
    }
    menu = menu.item(
        MenuItem::new("Delete All Chats…")
            .key("assistant-history-delete-all")
            .danger(true)
            .on_select(|host: &mut H| host.panel_mut().aside = Aside::DeletingAll),
    );
    Some(menu.build(k, layer))
}

/// The question whether to delete every chat kept, under the header, while it is asked.
pub(crate) fn deleting_all<H: AssistantHost>(host: &H, k: &Kit) -> Option<El> {
    let panel = host.panel();
    if panel.aside != Aside::DeletingAll {
        return None;
    }
    let kept = panel.kept().len();
    let asked = if kept == 1 { "Delete the chat kept?".to_owned() } else { format!("Delete all {kept} chats kept?") };
    let cancel = Button::new("Cancel")
        .variant(ButtonVariant::GhostMuted)
        .control_size(ControlSize::Small)
        .on_press(|host: &mut H| {
            let panel = host.panel_mut();
            panel.aside = Aside::Nothing;
            if let Some(chat) = panel.shown_chat_mut() {
                chat.field.focused = true;
            }
        })
        .build(k)
        .key("assistant-history-keep");
    let delete = Button::new("Delete")
        .variant(ButtonVariant::Danger)
        .control_size(ControlSize::Small)
        .help("Delete every chat with the assistant, for good")
        .on_press(|host: &mut H| delete_all(host))
        .build(k)
        .key("assistant-history-delete-all-confirm");
    Some(
        row()
            .key("assistant-history-deleting")
            .w_full()
            .px(space::MD)
            .pb(space::SM)
            .gap(space::SM)
            .center_y()
            .role("alertdialog")
            .label("Delete all chats")
            .child(text(asked).font(k.ty.small).color(k.c.text_base).wrap().grow(1.0).min_w(0.0))
            .child(cancel)
            .child(delete),
    )
}

/// Goes back to the chat `id`: it shows, the keyboard in its field, and stays until the person
/// chooses other mail. One about a conversation opens it in the reader.
fn resume<H: AssistantHost>(host: &mut H, id: ChatId) {
    let Some(at) = host.panel().chats.iter().position(|chat| chat.id() == id) else { return };
    let about = host.panel().chats[at].about().cloned();
    let staying = match about {
        Some(Source::Conversation(open)) => {
            host.show(open);
            Staying::Beside(open)
        }
        Some(Source::Messages { .. } | Source::Person(_) | Source::Search(_) | Source::File { .. }) | None => {
            Staying::Since(host.selection().clone())
        }
    };
    let panel = host.panel_mut();
    panel.show(Some(at), about);
    panel.staying = Some(staying);
    if let Some(chat) = panel.shown_chat_mut() {
        chat.field.focused = true;
    }
}

/// Deletes the chat that shows, a question on its way stopped; the panel goes on with the chat
/// about what is chosen.
fn delete<H: AssistantHost>(host: &mut H) {
    let panel = host.panel_mut();
    let shown = panel.shown.take();
    let asking: Vec<AskId> =
        panel.chats.iter().filter(|chat| Some(chat.id()) == shown).filter_map(Chat::waiting).collect();
    panel.chats.retain(|chat| Some(chat.id()) != shown);
    go_on(host, asking);
}

/// Deletes every chat, the questions on their way stopped; the panel goes on with a new one.
fn delete_all<H: AssistantHost>(host: &mut H) {
    let panel = host.panel_mut();
    panel.shown = None;
    let asking: Vec<AskId> = panel.chats.iter().filter_map(Chat::waiting).collect();
    panel.chats.clear();
    go_on(host, asking);
}

/// After chats were deleted: has the host stop the questions of theirs that were on their way
/// (`asking`), and shows the chat about what is chosen, the keyboard in its field.
fn go_on<H: AssistantHost>(host: &mut H, asking: Vec<AskId>) {
    for ask in asking {
        host.stop(ask);
    }
    let panel = host.panel_mut();
    panel.aside = Aside::Nothing;
    panel.staying = None;
    follow(host);
    if let Some(chat) = host.panel_mut().shown_chat_mut() {
        chat.field.focused = true;
    }
}

#[cfg(test)]
mod tests;

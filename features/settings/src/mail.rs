//! Mail: how the message list and the messages read from it show, which tabs the Inbox has, what a
//! message brings from the web, and how long one sent can be taken back. Each choice takes effect as
//! it is made.

use std::time::Duration;

use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::density::Density;
use ore_core::document::RemoteContent;
use ore_core::newer::Reveal;
use ore_core::renderer::Renderer;
use ore_core::{Category, Tabs};
use ore_ui::settings::{Setting, caption, section, setting};
use ore_ui::space;
use rune::{El, col};
use rune_kit::{Kit, SegmentedControl};

use crate::{Choice, Choices, SettingsHost, UNDO_SEND_CHOICES, undo_send_title};

pub(crate) fn view<H: SettingsHost>(host: &H, k: &Kit) -> El {
    let choices = host.choices();
    col()
        .w_full()
        .gap(space::LG)
        .child(section(k, "Message List", message_list::<H>(choices, k)))
        .child(inbox_tabs::<H>(choices.inbox_tabs, k))
        .child(section(k, "Reading", reading(host, choices, k)))
        .child(section(k, "Sending", vec![undo_send::<H>(choices.undo_send, k)]))
}

/// What a row of the message list is and shows, and how mail newer than its top comes in.
fn message_list<H: SettingsHost>(choices: &Choices, k: &Kit) -> Vec<El> {
    let rows = Setting {
        key: "settings-list-density",
        name: "Rows",
        detail: "Full shows who wrote, the subject and the start of each message. Compact fits each on one line, \
                 without the start.",
    };
    let group_conversations = Setting {
        key: "settings-group-conversations",
        name: "Group into conversations",
        detail: "A conversation is one row, and archiving, deleting or marking it acts on every message of it \
                 there. Off, each message has a row of its own.",
    };
    let newer_mail = Setting {
        key: "settings-newer-mail",
        name: "New mail above",
        detail: "For mail that comes in while you’re further down the list: a button takes you up to it, or the \
                 list scrolls up on its own.",
    };
    vec![
        rows.picker(k, &Density::ALL, Density::title, choices.list_density, |host: &mut H, density| {
            host.make_choice(Choice::ListDensity(density));
        }),
        group_conversations.switch(k, choices.group_conversations, |host: &mut H, on| {
            host.make_choice(Choice::GroupConversations(on));
        }),
        newer_mail.picker(k, &Reveal::ALL, Reveal::title, choices.newer_mail, |host: &mut H, reveal| {
            host.make_choice(Choice::NewerMail(reveal));
        }),
    ]
}

/// A switch for each category's tab beside Primary's, which shows while any is on and takes the
/// mail of those off. With all off, the Inbox is one list.
fn inbox_tabs<H: SettingsHost>(tabs: Tabs, k: &Kit) -> El {
    let others = Category::ALL.into_iter().filter(|category| *category != Category::Primary);
    let switches = others.map(|category| {
        let key = format!("settings-inbox-tab-{}", category.name());
        let tab = Setting { key: &key, name: category.title(), detail: category.detail() };
        tab.switch(k, tabs.has(category), move |host: &mut H, on| {
            let tabs = host.choices().inbox_tabs.with(category, on);
            host.make_choice(Choice::InboxTabs(tabs));
        })
    });
    let off = "Mail of a tab that’s off goes to Primary. With every tab off, the Inbox is one list.";
    col()
        .w_full()
        .gap(space::SM)
        .child(section(k, "Inbox Tabs", switches.collect()))
        .child(caption(k, off, false).px(space::MD))
}

/// How a conversation shows once open, and what its messages bring from the web.
fn reading<H: SettingsHost>(host: &H, choices: &Choices, k: &Kit) -> Vec<El> {
    let conversation_view = Setting {
        key: "settings-conversation-view",
        name: "Conversations as",
        detail: "A thread shows each message in full. A chat shows what each says without the history it quotes, \
                 yours on the right.",
    };
    let remote_content = Setting {
        key: "settings-remote-content",
        name: "Load remote content",
        detail: "Pictures on the web tell senders when and where you opened their message. Off, you load them a \
                 message at a time. Mail in Junk never loads them on its own.",
    };
    let sender_logos = Setting {
        key: "settings-sender-logos",
        name: "Show sender logos",
        detail: "Mail from a company shows its logo in place of the sender’s initials. Ore asks Google for it by \
                 the company’s web address alone.",
    };
    let mut rows = vec![conversation_view.picker(
        k,
        &ConversationView::ALL,
        ConversationView::title,
        choices.conversation_view,
        |host: &mut H, view| host.make_choice(Choice::ConversationView(view)),
    )];
    rows.extend(chat_order::<H>(choices, k));
    rows.extend(renderer(host, choices.renderer, k));
    rows.extend([
        remote_content.switch(k, choices.remote_content == RemoteContent::Load, |host: &mut H, on| {
            host.make_choice(Choice::RemoteContent(if on { RemoteContent::Load } else { RemoteContent::Ask }));
        }),
        sender_logos.switch(k, choices.sender_logos, |host: &mut H, on| host.make_choice(Choice::SenderLogos(on))),
    ]);
    rows
}

/// Which end of a chat is newest; none while conversations show as threads, which it says nothing of.
fn chat_order<H: SettingsHost>(choices: &Choices, k: &Kit) -> Option<El> {
    let newest_first = Setting {
        key: "settings-chat-newest-first",
        name: "Newest message on top",
        detail: "A chat starts at its latest message, as the message list does. Off, it ends there.",
    };
    (choices.conversation_view == ConversationView::Chat).then(|| {
        newest_first.switch(k, choices.chat_order.is_newest_first(), |host: &mut H, on| {
            host.make_choice(Choice::ChatOrder(ChatOrder::newest_first(on)));
        })
    })
}

/// What shows the mail its senders designed; none where the system has no web view to.
fn renderer<H: SettingsHost>(host: &H, chosen: Renderer, k: &Kit) -> Option<El> {
    let renderer = Setting {
        key: "settings-renderer",
        name: "Show designed mail with",
        detail: "Ore draws newsletters, receipts and the like itself. Web View shows them in your system’s \
                 browser engine. Automatic uses it only for mail Ore can’t draw in full.",
    };
    host.has_web_view().then(|| {
        renderer.picker(k, &Renderer::ALL, Renderer::title, chosen, |host: &mut H, renderer| {
            host.make_choice(Choice::Renderer(renderer));
        })
    })
}

fn undo_send<H: SettingsHost>(chosen: Duration, k: &Kit) -> El {
    let labels: Vec<String> = UNDO_SEND_CHOICES
        .iter()
        .map(|hold| if hold.is_zero() { "Off".to_owned() } else { format!("{} s", hold.as_secs()) })
        .collect();
    let picked = UNDO_SEND_CHOICES.iter().position(|&hold| hold == chosen);
    let mut control = SegmentedControl::new(&labels, picked).label("Undo send delay").fit();
    for (at, &hold) in UNDO_SEND_CHOICES.iter().enumerate() {
        control = control.help(at, undo_send_title(hold));
    }
    let control = control
        .on_pick(|host: &mut H, picked, _| {
            if let Some(&hold) = UNDO_SEND_CHOICES.get(picked) {
                host.make_choice(Choice::UndoSend(hold));
            }
        })
        .build(k)
        .key("settings-undo-send");
    setting(k, "Undo send delay", "How long you have to take a message back after sending it.", control)
}

#[cfg(test)]
mod tests;

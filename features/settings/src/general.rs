//! General: the choices that hold for the whole app, each taking effect as it is made (whether the
//! window works in tabs, and the tabs of the Inbox: which categories have one), under the
//! app that opens email links where the system tells, and over which Ore this is and its updates
//! where the copy keeps itself current.

use std::time::Duration;

use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::density::Density;
use ore_core::document::RemoteContent;
use ore_core::newer::Reveal;
use ore_core::renderer::Renderer;
use ore_core::{Category, Platform, Tabs};
use ore_ui::{PaneStyle, space};
use rune::{El, col};
use rune_kit::{Kit, SegmentedControl};

use crate::{Appearance, Choice, Choices, SettingsHost, Spot, UNDO_SEND_CHOICES, undo_send_title};
use crate::{mail_app, notifications, updates};
use ore_ui::settings::{Setting, marked, section, setting};

pub(crate) fn view<H: SettingsHost>(host: &H, k: &Kit) -> El {
    let choices = host.choices();
    let mut page = col().w_full().gap(space::LG);
    if let Some(mail_app) = host.mail_app() {
        page = page.child(section(k, "System", vec![mail_app::view::<H>(mail_app, k)]));
    }
    page = page
        .child(section(k, "Appearance", appearance::<H>(choices, k)))
        .child(section(k, "Window", vec![window_tabs(host, choices.window_tabs, k)]))
        .child(section(k, "Reading", reading(host, choices, k)))
        .child(section(k, "Inbox Tabs", inbox_tabs::<H>(choices.inbox_tabs, k)))
        .child(section(k, "Notifications", notifications::rows(host, k)));
    if let Some(icon) = AppIcon::on(Platform::current()) {
        page = page.child(section(k, icon.place, vec![unread_badge::<H>(icon, choices.unread_badge, k)]));
    }
    page = page.child(section(k, "Sending", vec![undo_send::<H>(choices.undo_send, k)]));
    if let Some(updates) = host.updates() {
        page = page.child(section(k, "Updates", vec![updates::view::<H>(updates, k)]));
    }
    page
}

/// Where Ore's icon is, which can count the mail unread, in the platform's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AppIcon {
    /// What the platform calls where the icon sits.
    pub(crate) place: &'static str,
    /// What the count does there.
    pub(crate) detail: &'static str,
}

impl AppIcon {
    /// Ore's icon on `platform`; none where nothing shows a count on it.
    pub(crate) fn on(platform: Platform) -> Option<Self> {
        match platform {
            Platform::Mac => {
                Some(Self { place: "Dock", detail: "Unread messages across all inboxes appear on Ore’s Dock icon." })
            }
            Platform::Windows => Some(Self {
                place: "Taskbar",
                detail: "Unread messages across all inboxes appear on Ore’s taskbar button.",
            }),
            Platform::Linux => None,
        }
    }
}

/// How the window looks: light or dark, how its panes meet, and how much of each message the
/// message list's rows show.
fn appearance<H: SettingsHost>(choices: &Choices, k: &Kit) -> Vec<El> {
    let theme =
        Setting { key: "settings-appearance", name: "Theme", detail: "Match the system, or always use light or dark." };
    let panes = Setting {
        key: "settings-panes",
        name: "Panes",
        detail: "Separate sets each pane apart on the window, rounded. Joined lays the sidebar and the panes \
                 edge to edge, a line between them, for a calmer window with fewer layers.",
    };
    let list_density = Setting {
        key: "settings-list-density",
        name: "Message list",
        detail: "Full shows who wrote, the subject and the start of each message. Compact fits each on one \
                 line, without the preview, so more fit at a glance.",
    };
    vec![
        theme.picker(k, &Appearance::ALL, Appearance::title, choices.appearance, |host: &mut H, appearance| {
            host.make_choice(Choice::Appearance(appearance));
        }),
        panes.picker(k, &PaneStyle::ALL, PaneStyle::title, choices.panes, |host: &mut H, panes| {
            host.make_choice(Choice::Panes(panes));
        }),
        list_density.picker(k, &Density::ALL, Density::title, choices.list_density, |host: &mut H, density| {
            host.make_choice(Choice::ListDensity(density));
        }),
    ]
}

/// Whether the window works in tabs: marked while the person was sent here to turn them off.
fn window_tabs<H: SettingsHost>(host: &H, on: bool, k: &Kit) -> El {
    let tabs = Setting {
        key: "settings-window-tabs",
        name: "Tabs",
        detail: "Work in tabs across the top of the window, each with panes of its own. Off, the window keeps \
                 the tab you’re in and closes the others.",
    };
    let row = tabs.switch(k, on, |host: &mut H, on| host.make_choice(Choice::WindowTabs(on)));
    let row = row.key(Spot::WindowTabs.key());
    if host.settings().spot() == Some(Spot::WindowTabs) { marked(k, row) } else { row }
}

/// How mail shows: what a message brings from the web, and how messages make conversations.
fn reading<H: SettingsHost>(host: &H, choices: &Choices, k: &Kit) -> Vec<El> {
    let remote_content = Setting {
        key: "settings-remote-content",
        name: "Load remote content",
        detail: "Pictures on the web tell senders when and where you opened their message. Off, you load \
                 them a message at a time. Mail in Junk never loads them.",
    };
    let sender_logos = Setting {
        key: "settings-sender-logos",
        name: "Show sender logos",
        detail: "Mail from a company shows its logo in place of the sender’s initials. Ore asks Google for \
                 it by the company’s web address alone.",
    };
    let group_conversations = Setting {
        key: "settings-group-conversations",
        name: "Group into conversations",
        detail: "The message list shows a conversation as one row, and archiving, deleting or marking it acts \
                 on every message of it there. Off, each message has a row of its own.",
    };
    let newer_mail = Setting {
        key: "settings-newer-mail",
        name: "New mail above",
        detail: "Mail that comes in while you read further down the message list lands above, out of view. \
                 A button takes you up to it, or the list scrolls up on its own. Nothing opens.",
    };
    let conversation_view = Setting {
        key: "settings-conversation-view",
        name: "Default conversation view",
        detail: "A thread shows each message in full. A chat shows what each says, without the history it \
                 quotes, yours on the right. Switch over any conversation too.",
    };
    let newest_first = Setting {
        key: "settings-chat-newest-first",
        name: "Chat: newest first",
        detail: "The latest message at the top of a chat, as the message list has it. Off, at the bottom.",
    };
    let mut rows = vec![remote_content.switch(k, choices.remote_content == RemoteContent::Load, |host: &mut H, on| {
        host.make_choice(Choice::RemoteContent(if on { RemoteContent::Load } else { RemoteContent::Ask }));
    })];
    rows.extend(renderer(host, choices.renderer, k));
    rows.extend([
        sender_logos.switch(k, choices.sender_logos, |host: &mut H, on| host.make_choice(Choice::SenderLogos(on))),
        group_conversations.switch(k, choices.group_conversations, |host: &mut H, on| {
            host.make_choice(Choice::GroupConversations(on));
        }),
        newer_mail.picker(k, &Reveal::ALL, Reveal::title, choices.newer_mail, |host: &mut H, reveal| {
            host.make_choice(Choice::NewerMail(reveal));
        }),
        conversation_view.picker(
            k,
            &ConversationView::ALL,
            ConversationView::title,
            choices.conversation_view,
            |host: &mut H, view| host.make_choice(Choice::ConversationView(view)),
        ),
        newest_first.switch(k, choices.chat_order.is_newest_first(), |host: &mut H, on| {
            host.make_choice(Choice::ChatOrder(ChatOrder::newest_first(on)));
        }),
    ]);
    rows
}

/// What shows the mail its senders designed; none where the system has no web view to.
fn renderer<H: SettingsHost>(host: &H, chosen: Renderer, k: &Kit) -> Option<El> {
    let renderer = Setting {
        key: "settings-renderer",
        name: "Show designed mail with",
        detail: "Ore draws newsletters, receipts and the like itself. Web View shows them in your system’s \
                 browser engine. Automatic uses it only for mail Ore can’t draw in full.",
    };
    let picker = || {
        renderer.picker(k, &Renderer::ALL, Renderer::title, chosen, |host: &mut H, renderer| {
            host.make_choice(Choice::Renderer(renderer));
        })
    };
    host.has_web_view().then(picker)
}

/// A switch for each category's tab beside Primary's, which shows while any is on and takes the
/// mail of those off. With all off, the Inbox is one list.
fn inbox_tabs<H: SettingsHost>(tabs: Tabs, k: &Kit) -> Vec<El> {
    let others = Category::ALL.into_iter().filter(|category| *category != Category::Primary);
    others
        .map(|category| {
            let tab = Setting {
                key: &format!("settings-inbox-tab-{}", category.name()),
                name: category.title(),
                detail: &format!("{} Off, it goes to Primary.", category.detail()),
            };
            tab.switch(k, tabs.has(category), move |host: &mut H, on| {
                host.make_choice(Choice::InboxTabs(tabs.with(category, on)));
            })
        })
        .collect()
}

fn unread_badge<H: SettingsHost>(icon: AppIcon, on: bool, k: &Kit) -> El {
    let badge = Setting { key: "settings-unread-badge", name: "Show unread count", detail: icon.detail };
    badge.switch(k, on, |host: &mut H, on| host.make_choice(Choice::UnreadBadge(on)))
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

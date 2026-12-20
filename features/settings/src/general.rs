//! General: the choices that hold for the whole app, each taking effect as it is made (whether the
//! window works in tabs, and the tabs of the Inbox: which categories have one), under the
//! app that opens email links where the system tells, and over which Ore this is and its updates
//! where the copy keeps itself current.

use std::time::Duration;

use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::density::Density;
use ore_core::document::RemoteContent;
use ore_core::newer::Reveal;
use ore_core::{Category, Platform, Tabs};
use ore_ui::{PaneStyle, space};
use rune::{El, col};
use rune_kit::{Kit, SegmentedControl, Switch};

use crate::{Appearance, Choice, SettingsHost, Spot, UNDO_SEND_CHOICES, undo_send_title};
use crate::{mail_app, notifications, updates};
use ore_ui::settings::{marked, section, setting};

pub(crate) fn view<H: SettingsHost>(host: &H, k: &Kit) -> El {
    let choices = host.choices();
    let mut page = col().w_full().gap(space::LG);
    if let Some(mail_app) = host.mail_app() {
        page = page.child(section(k, "System", vec![mail_app::view::<H>(mail_app, k)]));
    }
    page = page
        .child(section(
            k,
            "Appearance",
            vec![
                appearance::<H>(choices.appearance, k),
                panes::<H>(choices.panes, k),
                list_density::<H>(choices.list_density, k),
            ],
        ))
        .child(section(k, "Window", vec![window_tabs(host, choices.window_tabs, k)]))
        .child(section(
            k,
            "Reading",
            vec![
                remote_content::<H>(choices.remote_content, k),
                sender_logos::<H>(choices.sender_logos, k),
                group_conversations::<H>(choices.group_conversations, k),
                newer_mail::<H>(choices.newer_mail, k),
                conversation_view::<H>(choices.conversation_view, k),
                chat_order::<H>(choices.chat_order, k),
            ],
        ))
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

fn appearance<H: SettingsHost>(chosen: Appearance, k: &Kit) -> El {
    let titles = Appearance::ALL.map(Appearance::title);
    let picked = Appearance::ALL.iter().position(|&appearance| appearance == chosen);
    let control = SegmentedControl::new(&titles, picked)
        .label("Theme")
        .fit()
        .on_pick(|host: &mut H, picked, _| {
            if let Some(&appearance) = Appearance::ALL.get(picked) {
                host.make_choice(Choice::Appearance(appearance));
            }
        })
        .build(k)
        .key("settings-appearance");
    setting(k, "Theme", "Match the system, or always use light or dark.", control)
}

/// How the window's panes meet: set apart on the window, or joined edge to edge.
fn panes<H: SettingsHost>(chosen: PaneStyle, k: &Kit) -> El {
    let titles = PaneStyle::ALL.map(PaneStyle::title);
    let picked = PaneStyle::ALL.iter().position(|&panes| panes == chosen);
    let control = SegmentedControl::new(&titles, picked)
        .label("Panes")
        .fit()
        .on_pick(|host: &mut H, picked, _| {
            if let Some(&panes) = PaneStyle::ALL.get(picked) {
                host.make_choice(Choice::Panes(panes));
            }
        })
        .build(k)
        .key("settings-panes");
    let detail = "Separate sets each pane apart on the window, rounded. Joined lays the sidebar and the panes \
                  edge to edge, a line between them, for a calmer window with fewer layers.";
    setting(k, "Panes", detail, control)
}

/// How much of each message the message list's rows show: three lines, or one.
fn list_density<H: SettingsHost>(chosen: Density, k: &Kit) -> El {
    let titles = Density::ALL.map(Density::title);
    let picked = Density::ALL.iter().position(|&density| density == chosen);
    let control = SegmentedControl::new(&titles, picked)
        .label("Message list")
        .fit()
        .on_pick(|host: &mut H, picked, _| {
            if let Some(&density) = Density::ALL.get(picked) {
                host.make_choice(Choice::ListDensity(density));
            }
        })
        .build(k)
        .key("settings-list-density");
    let detail = "Full shows who wrote, the subject and the start of each message. Compact fits each on one \
                  line, without the preview, so more fit at a glance.";
    setting(k, "Message list", detail, control)
}

/// Whether the window works in tabs: marked while the person was sent here to turn them off.
fn window_tabs<H: SettingsHost>(host: &H, on: bool, k: &Kit) -> El {
    let control = Switch::new(on)
        .label("Tabs")
        .hide_label()
        .on_toggle(move |host: &mut H| host.make_choice(Choice::WindowTabs(!on)))
        .build(k)
        .key("settings-window-tabs");
    let detail = "Work in tabs across the top of the window, each with panes of its own. Off, the window keeps \
                  the tab you’re in and closes the others.";
    let row = setting(k, "Tabs", detail, control).key(Spot::WindowTabs.key());
    if host.settings().spot() == Some(Spot::WindowTabs) { marked(k, row) } else { row }
}

fn remote_content<H: SettingsHost>(chosen: RemoteContent, k: &Kit) -> El {
    let loads = chosen == RemoteContent::Load;
    let control = Switch::new(loads)
        .label("Load remote content")
        .hide_label()
        .on_toggle(move |host: &mut H| {
            let flipped = if loads { RemoteContent::Ask } else { RemoteContent::Load };
            host.make_choice(Choice::RemoteContent(flipped));
        })
        .build(k)
        .key("settings-remote-content");
    let detail = "Pictures on the web tell senders when and where you opened their message. Off, you load \
                  them a message at a time. Mail in Junk never loads them.";
    setting(k, "Load remote content", detail, control)
}

fn unread_badge<H: SettingsHost>(icon: AppIcon, on: bool, k: &Kit) -> El {
    let control = Switch::new(on)
        .label("Show unread count")
        .hide_label()
        .on_toggle(move |host: &mut H| host.make_choice(Choice::UnreadBadge(!on)))
        .build(k)
        .key("settings-unread-badge");
    setting(k, "Show unread count", icon.detail, control)
}

fn sender_logos<H: SettingsHost>(on: bool, k: &Kit) -> El {
    let control = Switch::new(on)
        .label("Show sender logos")
        .hide_label()
        .on_toggle(move |host: &mut H| host.make_choice(Choice::SenderLogos(!on)))
        .build(k)
        .key("settings-sender-logos");
    let detail = "Mail from a company shows its logo in place of the sender’s initials. Ore asks Google for \
                  it by the company’s web address alone.";
    setting(k, "Show sender logos", detail, control)
}

fn group_conversations<H: SettingsHost>(on: bool, k: &Kit) -> El {
    let control = Switch::new(on)
        .label("Group into conversations")
        .hide_label()
        .on_toggle(move |host: &mut H| host.make_choice(Choice::GroupConversations(!on)))
        .build(k)
        .key("settings-group-conversations");
    let detail = "The message list shows a conversation as one row, and archiving, deleting or marking it acts \
                  on every message of it there. Off, each message has a row of its own.";
    setting(k, "Group into conversations", detail, control)
}

fn newer_mail<H: SettingsHost>(chosen: Reveal, k: &Kit) -> El {
    let titles = Reveal::ALL.map(Reveal::title);
    let picked = Reveal::ALL.iter().position(|&reveal| reveal == chosen);
    let control = SegmentedControl::new(&titles, picked)
        .label("New mail above")
        .fit()
        .on_pick(|host: &mut H, picked, _| {
            if let Some(&reveal) = Reveal::ALL.get(picked) {
                host.make_choice(Choice::NewerMail(reveal));
            }
        })
        .build(k)
        .key("settings-newer-mail");
    let detail = "Mail that comes in while you read further down the message list lands above, out of view. \
                  A button takes you up to it, or the list scrolls up on its own. Nothing opens.";
    setting(k, "New mail above", detail, control)
}

fn conversation_view<H: SettingsHost>(chosen: ConversationView, k: &Kit) -> El {
    let titles = ConversationView::ALL.map(ConversationView::title);
    let picked = ConversationView::ALL.iter().position(|&view| view == chosen);
    let control = SegmentedControl::new(&titles, picked)
        .label("Default conversation view")
        .fit()
        .on_pick(|host: &mut H, picked, _| {
            if let Some(&view) = ConversationView::ALL.get(picked) {
                host.make_choice(Choice::ConversationView(view));
            }
        })
        .build(k)
        .key("settings-conversation-view");
    let detail = "A thread shows each message in full. A chat shows what each says, without the history it \
                  quotes, yours on the right. Switch over any conversation too.";
    setting(k, "Default conversation view", detail, control)
}

fn chat_order<H: SettingsHost>(chosen: ChatOrder, k: &Kit) -> El {
    let newest_first = chosen.is_newest_first();
    let control = Switch::new(newest_first)
        .label("Chat: newest first")
        .hide_label()
        .on_toggle(move |host: &mut H| host.make_choice(Choice::ChatOrder(ChatOrder::newest_first(!newest_first))))
        .build(k)
        .key("settings-chat-newest-first");
    let detail = "The latest message at the top of a chat, as the message list has it. Off, at the bottom.";
    setting(k, "Chat: newest first", detail, control)
}

/// A switch for each category's tab beside Primary's, which shows while any is on and takes the
/// mail of those off. With all off, the Inbox is one list.
fn inbox_tabs<H: SettingsHost>(tabs: Tabs, k: &Kit) -> Vec<El> {
    let others = Category::ALL.into_iter().filter(|category| *category != Category::Primary);
    others
        .map(|category| {
            let on = tabs.has(category);
            let control = Switch::new(on)
                .label(category.title())
                .hide_label()
                .on_toggle(move |host: &mut H| host.make_choice(Choice::InboxTabs(tabs.with(category, !on))))
                .build(k)
                .key(format!("settings-inbox-tab-{}", category.name()));
            let detail = format!("{} Off, it goes to Primary.", category.detail());
            setting(k, category.title(), &detail, control)
        })
        .collect()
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

//! What the person chooses in Settings for the whole app: how it looks and how its panes meet,
//! whether the window works in
//! tabs, how much of each message the message list's rows show, whether pictures on the web load
//! unasked, what shows the mail its senders designed, whether conversations read as threads or as
//! chats and which end of a chat is newest, how the list brings them mail newer than its top while
//! they read further down, which tabs the Inbox has, how long a message sent can be taken back,
//! whether Ore's icon counts the mail unread, which new mail Ore tells of and whether it alerts
//! before events in the system's notifications, and whether single keys act on mail. The host
//! keeps them between launches, in the plain terms each names itself by, and hands them back as
//! Ore starts; it carries each out where it applies.

use std::time::Duration;

use ore_core::Tabs;
use ore_core::chat::{ChatOrder, ConversationView};
use ore_core::density::Density;
use ore_core::document::RemoteContent;
use ore_core::new_mail::Notify;
use ore_core::newer::Reveal;
use ore_core::renderer::Renderer;
use ore_ui::PaneStyle;
use rune::ColorScheme;

/// The person's choices, each at its default until they change it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choices {
    pub appearance: Appearance,
    /// How the window's panes meet: each set apart on the window, or joined edge to edge.
    pub panes: PaneStyle,
    /// Whether the window works in tabs, a strip of them across its top, each a row of panes of its
    /// own. Off, it has the one row of panes.
    pub window_tabs: bool,
    /// How much of each message the message list's rows show: three lines, or one.
    pub list_density: Density,
    pub remote_content: RemoteContent,
    /// What shows the mail its senders designed, where the system has a web view to.
    pub renderer: Renderer,
    /// Whether a person writing from a company's domain shows its logo in place of their initials.
    pub sender_logos: bool,
    /// How conversations read: as a thread or as a chat. The reader's switch changes it too.
    pub conversation_view: ConversationView,
    /// Which end of a chat the newest message is at.
    pub chat_order: ChatOrder,
    /// How the message list brings the person mail newer than its top, come in while they read
    /// further down: a button to go up to it, or going up on its own.
    pub newer_mail: Reveal,
    /// How long a message sent is held for the person to take it back: one of
    /// [`UNDO_SEND_CHOICES`].
    pub undo_send: Duration,
    /// Whether Ore's icon (in the Dock on a Mac, on the taskbar on Windows) shows how many
    /// messages are unread in the inboxes, as All Inboxes counts them.
    pub unread_badge: bool,
    /// Which new mail Ore tells of in the system's notifications, where the system lets it.
    pub notify_new_mail: Notify,
    /// Whether Ore alerts before events in the system's notifications, as their reminders ask,
    /// where the system lets it.
    pub event_alerts: bool,
    /// Whether the message list shows one row a conversation, as Gmail does, rather than one a
    /// message.
    pub group_conversations: bool,
    /// Which categories have tabs of their own over an inbox's rows, beside All and Primary.
    pub inbox_tabs: Tabs,
    /// Whether single keys (e archives, r replies…) act on mail while nothing takes typing. The
    /// chords with ⌘ always work.
    pub single_keys: bool,
}

impl Choices {
    /// The defaults: the system's appearance, panes set apart, tabs, rows of the list in full,
    /// pictures on the web on request, designed mail drawn by Ore, senders' logos,
    /// conversations as threads and the list by conversation, Gmail's tabs over the Inbox
    /// (Promotions, Social, Updates), the newest message at the top of a chat, a button for mail
    /// newer than the top of the list, five seconds to take a message back, the unread count on the icon, notifications of new mail in Primary, alerts
    /// before events, single keys on.
    pub const DEFAULT: Self = Self {
        appearance: Appearance::System,
        panes: PaneStyle::Separate,
        window_tabs: true,
        list_density: Density::Full,
        remote_content: RemoteContent::Ask,
        renderer: Renderer::Ore,
        sender_logos: true,
        conversation_view: ConversationView::Thread,
        group_conversations: true,
        inbox_tabs: Tabs::DEFAULT,
        chat_order: ChatOrder::NewestFirst,
        newer_mail: Reveal::Button,
        undo_send: UNDO_SEND_CHOICES[1],
        unread_badge: true,
        notify_new_mail: Notify::Primary,
        event_alerts: true,
        single_keys: true,
    };
}

/// One choice the person made, which [`Choices::apply`] takes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Appearance(Appearance),
    Panes(PaneStyle),
    WindowTabs(bool),
    ListDensity(Density),
    RemoteContent(RemoteContent),
    Renderer(Renderer),
    SenderLogos(bool),
    ConversationView(ConversationView),
    GroupConversations(bool),
    InboxTabs(Tabs),
    ChatOrder(ChatOrder),
    NewerMail(Reveal),
    UndoSend(Duration),
    UnreadBadge(bool),
    NotifyNewMail(Notify),
    EventAlerts(bool),
    SingleKeys(bool),
}

impl Choices {
    pub fn apply(&mut self, choice: Choice) {
        match choice {
            Choice::Appearance(appearance) => self.appearance = appearance,
            Choice::Panes(panes) => self.panes = panes,
            Choice::WindowTabs(on) => self.window_tabs = on,
            Choice::ListDensity(density) => self.list_density = density,
            Choice::RemoteContent(remote_content) => self.remote_content = remote_content,
            Choice::Renderer(renderer) => self.renderer = renderer,
            Choice::SenderLogos(on) => self.sender_logos = on,
            Choice::ConversationView(view) => self.conversation_view = view,
            Choice::GroupConversations(on) => self.group_conversations = on,
            Choice::InboxTabs(tabs) => self.inbox_tabs = tabs,
            Choice::ChatOrder(order) => self.chat_order = order,
            Choice::NewerMail(reveal) => self.newer_mail = reveal,
            Choice::UndoSend(undo_send) => self.undo_send = undo_send,
            Choice::UnreadBadge(on) => self.unread_badge = on,
            Choice::NotifyNewMail(notify) => self.notify_new_mail = notify,
            Choice::EventAlerts(on) => self.event_alerts = on,
            Choice::SingleKeys(on) => self.single_keys = on,
        }
    }
}

impl Default for Choices {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Whether Ore is light or dark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    /// As the system is, following it as it changes.
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    /// Every appearance, in the order Settings offers them.
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// Whether Ore is dark, the system being dark or not.
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }

    /// The window's own scheme, for its frame and the system's menus to match.
    pub fn color_scheme(self) -> ColorScheme {
        match self {
            Self::System => ColorScheme::System,
            Self::Light => ColorScheme::Light,
            Self::Dark => ColorScheme::Dark,
        }
    }

    /// What Settings calls it.
    pub fn title(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// The name it is kept under. Never changed: a choice an earlier Ore kept reads by it.
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// The appearance kept as `name`, if it is one.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|appearance| appearance.name() == name)
    }
}

/// How long Settings offers to hold a message sent, for the person to take it back, before it
/// goes: not at all, or 5 to 30 seconds.
pub const UNDO_SEND_CHOICES: [Duration; 5] =
    [Duration::ZERO, Duration::from_secs(5), Duration::from_secs(10), Duration::from_secs(20), Duration::from_secs(30)];

/// What Settings calls a hold: "Off", "5 seconds".
pub fn undo_send_title(hold: Duration) -> String {
    match hold.as_secs() {
        0 => "Off".to_owned(),
        seconds => format!("{seconds} seconds"),
    }
}

#[cfg(test)]
mod tests;

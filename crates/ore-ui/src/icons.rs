//! Ore's 16 pt line icons, drawn in `currentColor` so they take the colour their element gives.

use rune::Icon;

pub static INBOX: Icon = Icon {
    name: "ore-inbox",
    view: 16.0,
    body: r#"<path d="M2.5 9V12.5H13.5V9M2.5 9L4.25 3.5H11.75L13.5 9M2.5 9H5.75L6.5 10.5H9.5L10.25 9H13.5" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

pub static DRAFTS: Icon = Icon {
    name: "ore-drafts",
    view: 16.0,
    body: r#"<path d="M10.5 3L13 5.5L6 12.5H3.5V10L10.5 3Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

pub static SENT: Icon = Icon {
    name: "ore-sent",
    view: 16.0,
    body: r#"<path d="M13.5 2.5L2.5 7L7 9L9 13.5L13.5 2.5Z M7 9L13.5 2.5" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

pub static ARCHIVE: Icon = Icon {
    name: "ore-archive",
    view: 16.0,
    body: r#"<rect x="2.5" y="3" width="11" height="3" rx="0.75" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M3.5 6V12.25C3.5 12.66 3.84 13 4.25 13H11.75C12.16 13 12.5 12.66 12.5 12.25V6M6.5 8.5H9.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

pub static TRASH: Icon = Icon {
    name: "ore-trash",
    view: 16.0,
    body: r#"<path d="M2.5 4.5H13.5M6.5 4.5V3H9.5V4.5M4 4.5L4.75 13H11.25L12 4.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A bin with a cross in it: "delete forever".
pub static DELETE_FOREVER: Icon = Icon {
    name: "ore-delete-forever",
    view: 16.0,
    body: r#"<path d="M2.5 4.5H13.5M6.5 4.5V3H9.5V4.5M4 4.5L4.75 13H11.25L12 4.5M6.75 7.25L9.25 9.75M9.25 7.25L6.75 9.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static FOLDER: Icon = Icon {
    name: "ore-folder",
    view: 16.0,
    body: r#"<path d="M2.5 4.5V12.5H13.5V6H8L6.5 4.5H2.5Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// A tag, for the labels the person puts on mail.
pub static LABEL: Icon = Icon {
    name: "ore-label",
    view: 16.0,
    body: r#"<path d="M2.5 3.5V8L8 13.5L13.5 8L8 2.5H3.5C2.95 2.5 2.5 2.95 2.5 3.5Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><circle cx="5.5" cy="5.5" r="1" fill="currentColor"/>"#,
};

pub static FLAG: Icon = Icon {
    name: "ore-flag",
    view: 16.0,
    body: r#"<path d="M3.5 14V2.5M3.5 3H12L10 6L12 9H3.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

pub static FLAG_FILLED: Icon = Icon {
    name: "ore-flag-filled",
    view: 16.0,
    body: r#"<path d="M3.5 14V2.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/><path d="M3.5 3H12L10 6L12 9H3.5Z" fill="currentColor"/>"#,
};

/// A closed envelope, which stands for mail itself as well as for a message not read yet.
const ENVELOPE: &str = r#"<rect x="2.5" y="3.5" width="11" height="9" rx="1.25" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M3 4.5L8 8.5L13 4.5" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#;

/// A closed envelope: "mark as unread".
pub static UNREAD: Icon = Icon { name: "ore-unread", view: 16.0, body: ENVELOPE };

/// A closed envelope: the mail half of the window.
pub static MAIL: Icon = Icon { name: "ore-mail", view: 16.0, body: ENVELOPE };

/// A page of a calendar, its rings on top: the calendar half of the window.
pub static CALENDAR: Icon = Icon {
    name: "ore-calendar",
    view: 16.0,
    body: r#"<rect x="2.5" y="3.5" width="11" height="10" rx="1.25" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M2.5 6.5H13.5M5.5 2V4.5M10.5 2V4.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/><circle cx="5.5" cy="9" r="0.75" fill="currentColor"/><circle cx="8" cy="9" r="0.75" fill="currentColor"/><circle cx="10.5" cy="9" r="0.75" fill="currentColor"/><circle cx="5.5" cy="11.25" r="0.75" fill="currentColor"/><circle cx="8" cy="11.25" r="0.75" fill="currentColor"/>"#,
};

/// A plus: something new, as an event.
pub static ADD: Icon = Icon {
    name: "ore-add",
    view: 16.0,
    body: r#"<path d="M8 3V13M3 8H13" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// Junk: a warning sign.
pub static JUNK: Icon = Icon {
    name: "ore-junk",
    view: 16.0,
    body: r#"<path d="M5.5 2.5H10.5L13.5 5.5V10.5L10.5 13.5H5.5L2.5 10.5V5.5L5.5 2.5Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M8 5V8.5M8 10.75V11" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// All Mail: a tray with the trays above it.
pub static ALL_MAIL: Icon = Icon {
    name: "ore-all-mail",
    view: 16.0,
    body: r#"<path d="M2.5 9V13H13.5V9L12 5.5H4L2.5 9ZM2.5 9H5.75L6.5 10.5H9.5L10.25 9H13.5M4.5 3.5H11.5M5.5 1.75H10.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Important: a label marker.
pub static IMPORTANT: Icon = Icon {
    name: "ore-important",
    view: 16.0,
    body: r#"<path d="M2.5 4H10.5L13.5 8L10.5 12H2.5L5 8L2.5 4Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// Important, marked: the label marker filled.
pub static IMPORTANT_FILLED: Icon = Icon {
    name: "ore-important-filled",
    view: 16.0,
    body: r#"<path d="M2.5 4H10.5L13.5 8L10.5 12H2.5L5 8L2.5 4Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="currentColor"/>"#,
};

/// An attached file.
pub static PAPERCLIP: Icon = Icon {
    name: "ore-paperclip",
    view: 16.0,
    body: r#"<path d="M12 7.25L7.5 11.75C6.4 12.85 4.6 12.85 3.5 11.75C2.4 10.65 2.4 8.85 3.5 7.75L8.5 2.75C9.25 2 10.5 2 11.25 2.75C12 3.5 12 4.75 11.25 5.5L6.6 10.15C6.2 10.55 5.55 10.55 5.15 10.15C4.75 9.75 4.75 9.1 5.15 8.7L9 4.85" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A magnifying glass: search.
pub static SEARCH: Icon = Icon {
    name: "ore-search",
    view: 16.0,
    body: r#"<circle cx="7" cy="7" r="4.25" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M10.25 10.25L13.5 13.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// A page with a folded corner: a file.
pub static FILE: Icon = Icon {
    name: "ore-file",
    view: 16.0,
    body: r#"<path d="M4 2.5H9.5L12.5 5.5V13.5H4V2.5ZM9.5 2.5V5.5H12.5" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// An arrow down into a tray: save a copy to this computer.
pub static SAVE: Icon = Icon {
    name: "ore-save",
    view: 16.0,
    body: r#"<path d="M8 2.5V9.5M5 6.5L8 9.5L11 6.5M2.5 10.5V12.75C2.5 13.16 2.84 13.5 3.25 13.5H12.75C13.16 13.5 13.5 13.16 13.5 12.75V10.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A paper plane, filled: send this message.
pub static SEND: Icon = Icon {
    name: "ore-send",
    view: 16.0,
    body: r#"<path d="M13.5 2.5L2.5 7L7 9L9 13.5L13.5 2.5Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="currentColor"/>"#,
};

/// Two arrows out to opposite corners: fill the window.
pub static FULL_SIZE: Icon = Icon {
    name: "ore-full-size",
    view: 16.0,
    body: r#"<path d="M9 7L13 3M13 3H9.75M13 3V6.25M7 9L3 13M3 13H6.25M3 13V9.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Two arrows in from opposite corners: back from filling the window.
pub static EXIT_FULL_SIZE: Icon = Icon {
    name: "ore-exit-full-size",
    view: 16.0,
    body: r#"<path d="M13 3L9.25 6.75M9.25 6.75H12.25M9.25 6.75V3.75M3 13L6.75 9.25M6.75 9.25H3.75M6.75 9.25V12.25" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// An arrow turning back: answer the sender.
pub static REPLY: Icon = Icon {
    name: "ore-reply",
    view: 16.0,
    body: r#"<path d="M6.5 4L3 7.5L6.5 11M3 7.5H9.5C11.43 7.5 13 9.07 13 11V12.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Two arrows turning back: answer everyone the message went to.
pub static REPLY_ALL: Icon = Icon {
    name: "ore-reply-all",
    view: 16.0,
    body: r#"<path d="M8.5 4L5 7.5L8.5 11M5.5 4L2 7.5L5.5 11M5 7.5H10C11.93 7.5 13.5 9.07 13.5 11V12.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// An arrow going on: send the message on to someone else.
pub static FORWARD: Icon = Icon {
    name: "ore-forward",
    view: 16.0,
    body: r#"<path d="M9.5 4L13 7.5L9.5 11M13 7.5H6.5C4.57 7.5 3 9.07 3 11V12.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A pencil over a page: write a new message.
pub static COMPOSE: Icon = Icon {
    name: "ore-compose",
    view: 16.0,
    body: r#"<path d="M7.5 3.5H4.25C3.84 3.5 3.5 3.84 3.5 4.25V11.75C3.5 12.16 3.84 12.5 4.25 12.5H11.75C12.16 12.5 12.5 12.16 12.5 11.75V8.5M11.25 2.75L13.25 4.75L8.25 9.75H6.25V7.75L11.25 2.75Z" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A triangle with a mark: something needs the person, as a message that couldn't be sent.
pub static WARNING: Icon = Icon {
    name: "ore-warning",
    view: 16.0,
    body: r#"<path d="M7.13 3.03C7.52 2.36 8.48 2.36 8.87 3.03L13.6 11.25C13.98 11.92 13.5 12.75 12.73 12.75H3.27C2.5 12.75 2.02 11.92 2.4 11.25L7.13 3.03Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M8 6.25V8.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/><circle cx="8" cy="10.75" r="0.75" fill="currentColor"/>"#,
};

/// A check in a circle: done, as Ore being the app that opens email links.
pub static DONE: Icon = Icon {
    name: "ore-done",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M5.6 8.2L7.2 9.8L10.4 6.4" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A question in a circle: no one knows yet, as whether a message lost on its way arrived.
pub static QUESTION: Icon = Icon {
    name: "ore-question",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M6.5 6.5C6.5 5.67 7.17 5 8 5C8.83 5 9.5 5.67 9.5 6.5C9.5 7.25 8.9 7.6 8.45 7.9C8.15 8.1 8 8.35 8 8.75V9" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/><circle cx="8" cy="11" r="0.75" fill="currentColor"/>"#,
};

/// A clock face: something waits for its time, as a message to be tried again.
pub static CLOCK: Icon = Icon {
    name: "ore-clock",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M8 5V8L10 9.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A cloud struck through: a server out of reach, as an account offline.
pub static OFFLINE: Icon = Icon {
    name: "ore-offline",
    view: 16.0,
    body: r#"<path d="M5 11.75H11.25C12.49 11.75 13.5 10.74 13.5 9.5C13.5 8.33 12.6 7.37 11.46 7.26C11.2 5.55 9.72 4.25 7.95 4.25C6.4 4.25 5.09 5.25 4.62 6.63C3.42 6.85 2.5 7.9 2.5 9.15C2.5 10.58 3.62 11.75 5 11.75Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M3 2.5L13 13.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// A cloud: mail a service keeps for the person, as iCloud Mail.
pub static CLOUD: Icon = Icon {
    name: "ore-cloud",
    view: 16.0,
    body: r#"<path d="M4.58 12.27H11.71C13.12 12.27 14.27 11.12 14.27 9.71C14.27 8.38 13.24 7.28 11.94 7.16C11.65 5.21 9.96 3.73 7.94 3.73C6.18 3.73 4.68 4.87 4.15 6.44C2.78 6.69 1.73 7.89 1.73 9.31C1.73 10.94 3.01 12.27 4.58 12.27Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// Four tiles in a square: mail that comes with a suite of apps, as Outlook.
pub static TILES: Icon = Icon {
    name: "ore-tiles",
    view: 16.0,
    body: r#"<rect x="2.5" y="2.5" width="4.75" height="4.75" rx="1" stroke="currentColor" stroke-width="1.2" fill="none"/><rect x="8.75" y="2.5" width="4.75" height="4.75" rx="1" stroke="currentColor" stroke-width="1.2" fill="none"/><rect x="2.5" y="8.75" width="4.75" height="4.75" rx="1" stroke="currentColor" stroke-width="1.2" fill="none"/><rect x="8.75" y="8.75" width="4.75" height="4.75" rx="1" stroke="currentColor" stroke-width="1.2" fill="none"/>"#,
};

/// Two servers stacked: a mail server the person names, as any provider's IMAP and SMTP.
pub static SERVER: Icon = Icon {
    name: "ore-server",
    view: 16.0,
    body: r#"<rect x="2.5" y="2.75" width="11" height="4.5" rx="1.25" stroke="currentColor" stroke-width="1.2" fill="none"/><rect x="2.5" y="8.75" width="11" height="4.5" rx="1.25" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M8 5H11M8 11H11" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/><circle cx="5" cy="5" r="0.75" fill="currentColor"/><circle cx="5" cy="11" r="0.75" fill="currentColor"/>"#,
};

/// A key: signing in, as an account Ore needs the person to sign in to again.
pub static KEY: Icon = Icon {
    name: "ore-key",
    view: 16.0,
    body: r#"<circle cx="5.5" cy="10.5" r="2.75" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M7.45 8.55L12.75 3.25M10.75 5.25L12.5 7M9.25 6.75L10.5 8" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A person with a plus beside them: Add Account.
pub static ADD_ACCOUNT: Icon = Icon {
    name: "ore-add-account",
    view: 16.0,
    body: r#"<circle cx="6.5" cy="5.25" r="2.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M2.25 13.25C2.25 10.9 4.15 9.25 6.5 9.25C7.4 9.25 8.25 9.5 8.95 9.95M12 9.5V14M9.75 11.75H14.25" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Two people side by side.
const PEOPLE: &str = r#"<circle cx="6" cy="5.5" r="2.25" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M2 13C2 10.79 3.79 9.25 6 9.25C8.21 9.25 10 10.79 10 13M10.25 3.4C10.49 3.3 10.74 3.25 11 3.25C12.1 3.25 13 4.15 13 5.25C13 6.35 12.1 7.25 11 7.25M11.75 9.4C13.2 9.75 14.25 11.05 14.25 12.6" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#;

/// Two people side by side: an event's guests, as Find a Time lays their days out.
pub static GUESTS: Icon = Icon { name: "ore-guests", view: 16.0, body: PEOPLE };

/// A page of a calendar with a plus beside it: Add Calendar.
pub static ADD_CALENDAR: Icon = Icon {
    name: "ore-add-calendar",
    view: 16.0,
    body: r#"<path d="M7.5 11.5H3.75C3.06 11.5 2.5 10.94 2.5 10.25V4.75C2.5 4.06 3.06 3.5 3.75 3.5H9.25C9.94 3.5 10.5 4.06 10.5 4.75V8.5M2.5 6.5H10.5M5 2V4.5M8 2V4.5M12 9.5V14M9.75 11.75H14.25" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A gear: Settings.
pub static SETTINGS: Icon = Icon {
    name: "ore-settings",
    view: 16.0,
    body: r#"<path d="M6.9 3.43L7.2 2.05H8.8L9.1 3.43L10.46 3.99L11.64 3.23L12.77 4.36L12.01 5.54L12.57 6.9L13.95 7.2V8.8L12.57 9.1L12.01 10.46L12.77 11.64L11.64 12.77L10.46 12.01L9.1 12.57L8.8 13.95H7.2L6.9 12.57L5.54 12.01L4.36 12.77L3.23 11.64L3.99 10.46L3.43 9.1L2.05 8.8V7.2L3.43 6.9L3.99 5.54L3.23 4.36L4.36 3.23L5.54 3.99Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><circle cx="8" cy="8" r="2" stroke="currentColor" stroke-width="1.2" fill="none"/>"#,
};

const CHEVRON_LEFT: &str = r#"<path d="M10 3.5L5.5 8L10 12.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#;
const CHEVRON_RIGHT: &str = r#"<path d="M6 3.5L10.5 8L6 12.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#;
const CHEVRON_DOWN: &str = r#"<path d="M3.5 6L8 10.5L12.5 6" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#;

/// A chevron pointing back: to the page this one was opened from.
pub static BACK: Icon = Icon { name: "ore-back", view: 16.0, body: CHEVRON_LEFT };

/// A chevron pointing on: a row opens a page of its own.
pub static DISCLOSURE: Icon = Icon { name: "ore-disclosure", view: 16.0, body: CHEVRON_RIGHT };

/// A chevron pointing left: the period before this one, as last week.
pub static PREVIOUS: Icon = Icon { name: "ore-previous", view: 16.0, body: CHEVRON_LEFT };

/// A chevron pointing right: the period after this one, as next week.
pub static NEXT: Icon = Icon { name: "ore-next", view: 16.0, body: CHEVRON_RIGHT };

/// A chevron pointing down: a button that opens a menu to choose from, as the calendar's views
/// fold into when the header is narrow.
pub static DROP_DOWN: Icon = Icon { name: "ore-drop-down", view: 16.0, body: CHEVRON_DOWN };

/// An arrow pointing up: up to what is newer, at the top of a list.
pub static NEWER: Icon = Icon {
    name: "ore-newer",
    view: 16.0,
    body: r#"<path d="M8 13V3.5M3.75 7.75L8 3.5L12.25 7.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Two columns of dots: a handle that drags its row to a new place.
pub static GRIP: Icon = Icon {
    name: "ore-grip",
    view: 16.0,
    body: r#"<circle cx="6" cy="4" r="1" fill="currentColor"/><circle cx="10" cy="4" r="1" fill="currentColor"/><circle cx="6" cy="8" r="1" fill="currentColor"/><circle cx="10" cy="8" r="1" fill="currentColor"/><circle cx="6" cy="12" r="1" fill="currentColor"/><circle cx="10" cy="12" r="1" fill="currentColor"/>"#,
};

/// An airplane: an event out of the office.
pub static AWAY: Icon = Icon {
    name: "ore-away",
    view: 16.0,
    body: r#"<path d="M8 2.25C8.55 2.25 9 2.7 9 3.25V6.5L13.5 9V10.5L9 9.25V11.75L10.5 12.75V13.75L8 13.1L5.5 13.75V12.75L7 11.75V9.25L2.5 10.5V9L7 6.5V3.25C7 2.7 7.45 2.25 8 2.25Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// Headphones: time kept for focus.
pub static FOCUS: Icon = Icon {
    name: "ore-focus",
    view: 16.0,
    body: r#"<path d="M3 10V8C3 5.24 5.24 3 8 3C10.76 3 13 5.24 13 8V10" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/><rect x="2.5" y="9.5" width="2.75" height="4" rx="1" stroke="currentColor" stroke-width="1.2" fill="none"/><rect x="10.75" y="9.5" width="2.75" height="4" rx="1" stroke="currentColor" stroke-width="1.2" fill="none"/>"#,
};

/// A wrapped present: a birthday.
pub static BIRTHDAY: Icon = Icon {
    name: "ore-birthday",
    view: 16.0,
    body: r#"<rect x="2.5" y="6" width="11" height="2.5" rx="0.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M3.5 8.5V13.5H12.5V8.5M8 6V13.5M8 6C7.25 4.25 6.25 3.25 5.25 3.5C4.25 3.75 4.5 6 8 6ZM8 6C8.75 4.25 9.75 3.25 10.75 3.5C11.75 3.75 11.5 6 8 6Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// A house: working from home.
pub static HOME: Icon = Icon {
    name: "ore-home",
    view: 16.0,
    body: r#"<path d="M2.5 7.5L8 3L13.5 7.5M4 6.25V13H12V6.25M6.75 13V10H9.25V13" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A building: working from an office.
pub static OFFICE: Icon = Icon {
    name: "ore-office",
    view: 16.0,
    body: r#"<path d="M3.5 13.5V3H9.5V13.5M9.5 6.5H12.5V13.5M2.5 13.5H13.5M5.5 5.5H7.5M5.5 8H7.5M5.5 10.5H7.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A map pin: a place, as working somewhere else.
pub static PLACE: Icon = Icon {
    name: "ore-place",
    view: 16.0,
    body: r#"<path d="M8 14C8 14 12.5 9.75 12.5 6.5C12.5 4.01 10.49 2 8 2C5.51 2 3.5 4.01 3.5 6.5C3.5 9.75 8 14 8 14Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><circle cx="8" cy="6.5" r="1.75" stroke="currentColor" stroke-width="1.2" fill="none"/>"#,
};

/// Three dots in a row: something left out here, to be shown.
pub static ELLIPSIS: Icon = Icon {
    name: "ore-ellipsis",
    view: 16.0,
    body: r#"<circle cx="3.5" cy="8" r="1.25" fill="currentColor"/><circle cx="8" cy="8" r="1.25" fill="currentColor"/><circle cx="12.5" cy="8" r="1.25" fill="currentColor"/>"#,
};

/// A chevron pointing up: fold what was opened away again.
pub static FOLD: Icon = Icon {
    name: "ore-fold",
    view: 16.0,
    body: r#"<path d="M3.5 10L8 5.5L12.5 10" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A chevron pointing down: open what was folded away.
pub static UNFOLD: Icon = Icon {
    name: "ore-unfold",
    view: 16.0,
    body: r#"<path d="M3.5 6L8 10.5L12.5 6" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A padlock: what only its owner can change, as a calendar the person can only read.
pub static LOCK: Icon = Icon {
    name: "ore-lock",
    view: 16.0,
    body: r#"<rect x="3.5" y="7" width="9" height="6.5" rx="1.25" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M5.5 7V5.25C5.5 3.87 6.62 2.75 8 2.75C9.38 2.75 10.5 3.87 10.5 5.25V7" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// A tick on its own, bold enough for a small box: a calendar whose events show.
pub static CHECK: Icon = Icon {
    name: "ore-check",
    view: 16.0,
    body: r#"<path d="M3.75 8.5L6.75 11.5L12.25 5" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A cross: close what lies beside the page.
pub static CLOSE: Icon = Icon {
    name: "ore-close",
    view: 16.0,
    body: r#"<path d="M4.5 4.5L11.5 11.5M11.5 4.5L4.5 11.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// A film camera: a call to join by video.
pub static VIDEO: Icon = Icon {
    name: "ore-video",
    view: 16.0,
    body: r#"<rect x="2" y="4.5" width="8.5" height="7" rx="1.25" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M10.5 7L13.75 5.25V10.75L10.5 9" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// An arrow turning once round: ask again what changed, as Get Mail and Refresh Calendars.
pub static REFRESH: Icon = Icon {
    name: "ore-refresh",
    view: 16.0,
    body: r#"<path d="M13.5 8A5.5 5.5 0 1 1 8 2.5C9.54 2.5 11.01 3.11 12.12 4.17L13.5 5.5M13.5 2.5V5.5H10.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Two arrows chasing each other round: an event that repeats.
pub static REPEAT: Icon = Icon {
    name: "ore-repeat",
    view: 16.0,
    body: r#"<path d="M3 7.5V7C3 5.62 4.12 4.5 5.5 4.5H12.5M10.5 2.5L12.5 4.5L10.5 6.5M13 8.5V9C13 10.38 11.88 11.5 10.5 11.5H3.5M5.5 13.5L3.5 11.5L5.5 9.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A globe: somewhere else in the world, as an event in a time zone of its own.
pub static GLOBE: Icon = Icon {
    name: "ore-globe",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M2.5 8H13.5M8 2.5C6.5 4 5.75 6 5.75 8C5.75 10 6.5 12 8 13.5C9.5 12 10.25 10 10.25 8C10.25 6 9.5 4 8 2.5Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// A telephone handset: a number to dial into a call.
pub static PHONE: Icon = Icon {
    name: "ore-phone",
    view: 16.0,
    body: r#"<path d="M5.6 2.75H4.25C3.42 2.75 2.75 3.42 2.75 4.25C2.75 9.08 6.92 13.25 11.75 13.25C12.58 13.25 13.25 12.58 13.25 11.75V10.4L10.75 9.4L9.5 10.65C7.78 9.9 6.1 8.22 5.35 6.5L6.6 5.25L5.6 2.75Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// Two links of a chain: a web address.
pub static LINK: Icon = Icon {
    name: "ore-link",
    view: 16.0,
    body: r#"<path d="M7 9C7.75 9.75 8.95 9.75 9.7 9L12 6.7C12.75 5.95 12.75 4.75 12 4C11.25 3.25 10.05 3.25 9.3 4L8.5 4.8M9 7C8.25 6.25 7.05 6.25 6.3 7L4 9.3C3.25 10.05 3.25 11.25 4 12C4.75 12.75 5.95 12.75 6.7 12L7.5 11.2" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A folded map: where a place is, in a maps app.
pub static MAP: Icon = Icon {
    name: "ore-map",
    view: 16.0,
    body: r#"<path d="M2.5 4.25L6 2.75L10 4.25L13.5 2.75V11.75L10 13.25L6 11.75L2.5 13.25V4.25Z M6 2.75V11.75M10 4.25V13.25" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// A bell: a reminder that comes before an event.
pub static BELL: Icon = Icon {
    name: "ore-bell",
    view: 16.0,
    body: r#"<path d="M4 11V7.5C4 5.29 5.79 3.5 8 3.5C10.21 3.5 12 5.29 12 7.5V11L13 12H3L4 11Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M6.75 13.75C7 14.2 7.47 14.5 8 14.5C8.53 14.5 9 14.2 9.25 13.75M8 2V3.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// A bell struck through: a conversation muted, whatever comes to it kept out of the inbox.
pub static MUTE: Icon = Icon {
    name: "ore-mute",
    view: 16.0,
    body: r#"<path d="M4 11V7.5C4 5.29 5.79 3.5 8 3.5C10.21 3.5 12 5.29 12 7.5V11L13 12H3L4 11Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M6.75 13.75C7 14.2 7.47 14.5 8 14.5C8.53 14.5 9 14.2 9.25 13.75M8 2V3.5M2.5 2.5L13.5 13.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// An arrow out of a box: open what this is about somewhere else, as an event on its calendar's
/// own pages, or an answer written under its conversation popped out to the corner.
pub static OPEN_OUTSIDE: Icon = Icon {
    name: "ore-open-outside",
    view: 16.0,
    body: r#"<path d="M7 3.5H4.5C3.95 3.5 3.5 3.95 3.5 4.5V11.5C3.5 12.05 3.95 12.5 4.5 12.5H11.5C12.05 12.5 12.5 12.05 12.5 11.5V9M9.5 3.5H12.5V6.5M12.5 3.5L7.5 8.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A pencil: change what something says.
pub static EDIT: Icon = Icon {
    name: "ore-edit",
    view: 16.0,
    body: r#"<path d="M10.25 3.25L12.75 5.75M3 13L3.5 10.25L10.75 3C11.16 2.59 11.84 2.59 12.25 3L13 3.75C13.41 4.16 13.41 4.84 13 5.25L5.75 12.5L3 13Z" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Two sheets, one over the other: a copy.
pub static DUPLICATE: Icon = Icon {
    name: "ore-duplicate",
    view: 16.0,
    body: r#"<rect x="5.5" y="5.5" width="8" height="8" rx="1.25" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M10.5 3.75V3.25C10.5 2.84 10.16 2.5 9.75 2.5H3.25C2.84 2.5 2.5 2.84 2.5 3.25V9.75C2.5 10.16 2.84 10.5 3.25 10.5H3.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// Two four-pointed stars, a large and a small: what the assistant writes or sums up.
pub static SPARKLES: Icon = Icon {
    name: "ore-sparkles",
    view: 16.0,
    body: r#"<path d="M6.5 3.5C6.9 6.6 8.4 8.1 11.5 8.5C8.4 8.9 6.9 10.4 6.5 13.5C6.1 10.4 4.6 8.9 1.5 8.5C4.6 8.1 6.1 6.6 6.5 3.5Z M12 1.75C12.17 2.9 12.6 3.33 13.75 3.5C12.6 3.67 12.17 4.1 12 5.25C11.83 4.1 11.4 3.67 10.25 3.5C11.4 3.33 11.83 2.9 12 1.75Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// An arrow rising in a circle: a newer Ore, ready to go in or to be downloaded.
pub static UPDATE: Icon = Icon {
    name: "ore-update",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M8 10.75V5.25M5.75 7.5L8 5.25L10.25 7.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A capital and a small letter: the formatting a message's text can take.
pub static FORMATTING: Icon = Icon {
    name: "ore-formatting",
    view: 16.0,
    body: r#"<path d="M2 12.5L5.5 3.5L9 12.5M3.2 9.5H7.8M14 8V12.5M14 10.25C14 9.01 13.22 8 12.1 8C10.98 8 10.2 9.01 10.2 10.25C10.2 11.49 10.98 12.5 12.1 12.5C13.22 12.5 14 11.49 14 10.25Z" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A heavy B: bold text.
pub static BOLD: Icon = Icon {
    name: "ore-bold",
    view: 16.0,
    body: r#"<path d="M4.75 3H8.6C10 3 11 3.95 11 5.25C11 6.55 10 7.5 8.6 7.5H4.75V3ZM4.75 7.5H9.25C10.7 7.5 11.75 8.5 11.75 9.75C11.75 11 10.7 12 9.25 12H4.75V7.5Z" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" fill="none"/>"#,
};

/// A slanted I: italic text.
pub static ITALIC: Icon = Icon {
    name: "ore-italic",
    view: 16.0,
    body: r#"<path d="M7 3H12M4 13H9M9.5 3L6.5 13" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// A U over a line: underlined text.
pub static UNDERLINE: Icon = Icon {
    name: "ore-underline",
    view: 16.0,
    body: r#"<path d="M4.75 2.75V7.25C4.75 9.04 6.2 10.5 8 10.5C9.8 10.5 11.25 9.04 11.25 7.25V2.75M3.5 13.25H12.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// An S struck through: struck-through text.
pub static STRIKETHROUGH: Icon = Icon {
    name: "ore-strikethrough",
    view: 16.0,
    body: r#"<path d="M11 4.5C10.55 3.5 9.45 2.75 8 2.75C6.3 2.75 5.1 3.7 5.1 5C5.1 6 5.75 6.65 6.9 7.1M2.75 8.5H13.25M10.6 10.25C10.8 10.55 10.9 10.9 10.9 11.25C10.9 12.45 9.65 13.25 8 13.25C6.55 13.25 5.4 12.6 4.9 11.5" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// An A over a bar: the colour of text.
pub static TEXT_COLOR: Icon = Icon {
    name: "ore-text-color",
    view: 16.0,
    body: r#"<path d="M4.75 10L8 2.75L11.25 10M6 7.5H10" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/><rect x="3" y="12" width="10" height="2" rx="0.5" fill="currentColor"/>"#,
};

/// Lines behind bullets: a bulleted list.
pub static BULLETED_LIST: Icon = Icon {
    name: "ore-bulleted-list",
    view: 16.0,
    body: r#"<circle cx="3.5" cy="4.5" r="1" fill="currentColor"/><circle cx="3.5" cy="8" r="1" fill="currentColor"/><circle cx="3.5" cy="11.5" r="1" fill="currentColor"/><path d="M6.5 4.5H13M6.5 8H13M6.5 11.5H13" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// Lines behind numbers: a numbered list.
pub static NUMBERED_LIST: Icon = Icon {
    name: "ore-numbered-list",
    view: 16.0,
    body: r#"<path d="M2.75 3.25L3.75 2.75V6M2.75 9.25C2.95 8.9 3.3 8.7 3.7 8.7C4.2 8.7 4.6 9.05 4.6 9.5C4.6 10.25 2.75 11 2.75 11.75V12.25H4.75M7 4.5H13M7 8H13M7 11.5H13" stroke="currentColor" stroke-width="1.1" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Lines with an arrow pointing in: a list item nested one level less.
pub static INDENT_LESS: Icon = Icon {
    name: "ore-indent-less",
    view: 16.0,
    body: r#"<path d="M7.5 6H13M7.5 9.5H13M3 3H13M3 13H13M5 5.75L3 7.75L5 9.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Lines with an arrow pointing out: a list item nested one level more.
pub static INDENT_MORE: Icon = Icon {
    name: "ore-indent-more",
    view: 16.0,
    body: r#"<path d="M7.5 6H13M7.5 9.5H13M3 3H13M3 13H13M3 5.75L5 7.75L3 9.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Insert Photo: a picture set among a message's words.
pub static INSERT_PHOTO: Icon = Icon {
    name: "ore-insert-photo",
    view: 16.0,
    body: r#"<rect x="2.5" y="3" width="11" height="10" rx="1.5" stroke="currentColor" stroke-width="1.2" fill="none"/><circle cx="6" cy="6.5" r="1.1" stroke="currentColor" stroke-width="1.1" fill="none"/><path d="M3 11.5L6.25 8.75L8.25 10.5L10.5 8.25L13 10.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Two quotation marks: words quoted.
pub static QUOTE: Icon = Icon {
    name: "ore-quote",
    view: 16.0,
    body: r#"<path d="M3 8.5C3 6.1 4 4.6 6.25 4M3 8.5H6V11.75H3V8.5ZM9 8.5C9 6.1 10 4.6 12.25 4M9 8.5H12V11.75H9V8.5Z" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A T struck through: formatting taken off text.
pub static REMOVE_FORMATTING: Icon = Icon {
    name: "ore-remove-formatting",
    view: 16.0,
    body: r#"<path d="M3.5 3H11.5M7.5 3L5.75 11M2.75 2.75L13.25 13.25M8.75 12.75H12.25" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// A printer, a sheet coming out of it: the conversation on paper.
pub static PRINT: Icon = Icon {
    name: "ore-print",
    view: 16.0,
    body: r#"<path d="M4.5 6V2.5H11.5V6M4.5 11H3.25C2.84 11 2.5 10.66 2.5 10.25V6.75C2.5 6.34 2.84 6 3.25 6H12.75C13.16 6 13.5 6.34 13.5 6.75V10.25C13.5 10.66 13.16 11 12.75 11H11.5M4.5 9H11.5V13.5H4.5V9Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// A funnel: mail sorted by a filter as it comes.
pub static FILTER: Icon = Icon {
    name: "ore-filter",
    view: 16.0,
    body: r#"<path d="M2.5 3H13.5L9.25 8.25V12.5L6.75 13.5V8.25L2.5 3Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

/// A circle struck through: a sender blocked.
pub static BLOCK: Icon = Icon {
    name: "ore-block",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M4.1 11.9L11.9 4.1" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// A price tag on its side: the Inbox's Promotions, deals and offers.
pub static PROMOTIONS: Icon = Icon {
    name: "ore-promotions",
    view: 16.0,
    body: r#"<path d="M13.5 4.5V11.5C13.5 12.05 13.05 12.5 12.5 12.5H6.25L2.5 8L6.25 3.5H12.5C13.05 3.5 13.5 3.95 13.5 4.5Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><circle cx="6.75" cy="8" r="1" fill="currentColor"/>"#,
};

/// Two people side by side: the Inbox's Social, what social networks send.
pub static SOCIAL: Icon = Icon { name: "ore-social", view: 16.0, body: PEOPLE };

/// An i in a circle: the Inbox's Updates, receipts, bills and notices.
pub static UPDATES: Icon = Icon {
    name: "ore-updates",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.5" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M8 7.25V11" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/><circle cx="8" cy="5.1" r="0.8" fill="currentColor"/>"#,
};

/// Two speech bubbles, one behind the other: the Inbox's Forums, groups and mailing lists.
pub static FORUMS: Icon = Icon {
    name: "ore-forums",
    view: 16.0,
    body: r#"<path d="M3.5 3H9.5C10.05 3 10.5 3.45 10.5 4V7.75C10.5 8.3 10.05 8.75 9.5 8.75H5.75L3.5 10.75V8.75C2.95 8.75 2.5 8.3 2.5 7.75V4C2.5 3.45 2.95 3 3.5 3Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/><path d="M10.5 5.75H12.5C13.05 5.75 13.5 6.2 13.5 6.75V10.5C13.5 11.05 13.05 11.5 12.5 11.5V13.25L10.5 11.5H7.5C6.95 11.5 6.5 11.05 6.5 10.5V8.75" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// A dash, low in the space: a pane put away.
pub static MINIMIZE: Icon = Icon {
    name: "ore-minimize",
    view: 16.0,
    body: r#"<path d="M4 8H12" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// A window in two, a plus in the second half: another pane beside what shows.
pub static ADD_PANE: Icon = Icon {
    name: "ore-add-pane",
    view: 16.0,
    body: r#"<path d="M4 3H12C12.83 3 13.5 3.67 13.5 4.5V11.5C13.5 12.33 12.83 13 12 13H4C3.17 13 2.5 12.33 2.5 11.5V4.5C2.5 3.67 3.17 3 4 3Z M6.75 3V13 M10.1 6.4V9.6 M8.5 8H11.7" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

/// Lines of a list: the messages in a mailbox.
pub static MESSAGE_LIST: Icon = Icon {
    name: "ore-message-list",
    view: 16.0,
    body: r#"<path d="M2.75 4H3.25 M5.75 4H13.25 M2.75 8H3.25 M5.75 8H13.25 M2.75 12H3.25 M5.75 12H13.25" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" fill="none"/>"#,
};

/// Two messages stacked, one under the other: a conversation read as a thread.
pub static THREAD: Icon = Icon {
    name: "ore-thread",
    view: 16.0,
    body: r#"<rect x="2.5" y="2.5" width="11" height="4.5" rx="1.25" stroke="currentColor" stroke-width="1.2" fill="none"/><rect x="2.5" y="9" width="11" height="4.5" rx="1.25" stroke="currentColor" stroke-width="1.2" fill="none"/>"#,
};

/// Two speech bubbles, one answering the other: a conversation read as a chat.
pub static CHAT: Icon = Icon {
    name: "ore-chat",
    view: 16.0,
    body: r#"<path d="M3.75 2.5H9.25C9.94 2.5 10.5 3.06 10.5 3.75V7C10.5 7.69 9.94 8.25 9.25 8.25H5.5L3.5 10V8.25C2.95 8.25 2.5 7.8 2.5 7.25V3.75C2.5 3.06 3.06 2.5 3.75 2.5Z M10.5 5.75H12.25C12.94 5.75 13.5 6.31 13.5 7V10.5C13.5 11.05 13.05 11.5 12.5 11.5V13.25L10.5 11.5H7.75C7.06 11.5 6.5 10.94 6.5 10.25V8.25" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round" fill="none"/>"#,
};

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

pub static FOLDER: Icon = Icon {
    name: "ore-folder",
    view: 16.0,
    body: r#"<path d="M2.5 4.5V12.5H13.5V6H8L6.5 4.5H2.5Z" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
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

/// A closed envelope: "mark as unread".
pub static UNREAD: Icon = Icon {
    name: "ore-unread",
    view: 16.0,
    body: r#"<rect x="2.5" y="3.5" width="11" height="9" rx="1.25" stroke="currentColor" stroke-width="1.2" fill="none"/><path d="M3 4.5L8 8.5L13 4.5" stroke="currentColor" stroke-width="1.2" stroke-linejoin="round" fill="none"/>"#,
};

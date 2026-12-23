//! Opening the mail file: the mail, the calendars and the chats it holds, worked out for the window.
//! Mail that can't be read leaves the file unopened and as it was; what can't be read of the calendars
//! and the chats is let go, and the mail opens as ever.

use std::path::Path;

use ore_ai::KeptChat;
use ore_calendar::store::CalendarStore;
use ore_core::MailStore;
use ore_store::{Database, Unreadable};

/// What the file holds, worked out.
pub(crate) struct Loaded {
    /// The mail, its conversations and lists.
    pub(crate) mail: MailStore,
    /// The calendars, their events and the changes on their way to their services.
    pub(crate) calendars: CalendarStore,
    /// What couldn't be read of the calendars kept, when something couldn't, in a sentence or two:
    /// it was let go, and `calendars` is without it until it is read again from its service.
    pub(crate) calendars_unread: Option<String>,
    /// The person's chats with the assistant, in no order of their own.
    pub(crate) chats: Vec<KeptChat>,
    /// Why the chats kept couldn't be read, when they couldn't, as a sentence: they were let go,
    /// and `chats` is empty.
    pub(crate) chats_unread: Option<String>,
}

/// Why the file wasn't opened. It is as it was.
pub(super) enum Unloaded {
    /// Another Ore has it open.
    InUse,
    /// It can't be read: why, in a sentence or two.
    Unreadable(String),
}

/// Opens the file at `path` and restores the stores it holds.
pub(super) fn load(path: &Path) -> Result<(Database, Loaded), Unloaded> {
    // Opening changes nothing that isn't Ore's own (a newer Ore's file, another program's), and
    // saying so spares the person a worry.
    let couldnt = |why: &dyn std::fmt::Display| {
        Unloaded::Unreadable(format!("Ore couldn’t open {}: {why}. Ore left the file as it was.", path.display()))
    };
    let mut database = Database::open(path).map_err(|err| match err {
        ore_store::Error::InUse => Unloaded::InUse,
        err => couldnt(&err),
    })?;
    let saved = database.load().map_err(|err| couldnt(&err))?;
    let mail = MailStore::restore(saved).map_err(|err| couldnt(&format!("it holds mail that can’t be: {err}")))?;
    let (calendars, calendars_unread) = match database.load_calendars() {
        Ok((saved, unreadable)) => (CalendarStore::load(saved), unreadable.as_ref().map(calendars_let_go)),
        Err(err) => (CalendarStore::new(), Some(let_calendars_go(&mut database, &err))),
    };
    let (chats, chats_unread) = match database.chats() {
        Ok(chats) => (chats, None),
        Err(err) => (Vec::new(), Some(let_chats_go(&mut database, &err))),
    };
    Ok((database, Loaded { mail, calendars, calendars_unread, chats, chats_unread }))
}

/// Lets go of the chats with the assistant `database` keeps, which can't be read, `err` saying
/// why. What to tell the person of it.
fn let_chats_go(database: &mut Database, err: &ore_store::Error) -> String {
    // Should they stay, the next run finds them as unreadable and lets them go then.
    database.clear_chats().ok();
    format!(
        "Ore couldn’t read the chats with the assistant it kept ({err}), so it let them go. Your mail is as it was."
    )
}

/// What to tell the person of what couldn't be read of the calendars, let go of. Their services have
/// all of it but the changes they were yet to be sent.
fn calendars_let_go(unreadable: &Unreadable) -> String {
    let why = &unreadable.why;
    let read_again = format!(
        "Ore couldn’t read some of what it kept of your calendars ({why}), so it reads that again from their services."
    );
    match unreadable.changes {
        0 => read_again,
        1 => format!("{read_again} A change to an event not yet sent to them is lost."),
        changes => format!("{read_again} {changes} changes to events not yet sent to them are lost."),
    }
}

/// Lets go of the calendars `database` keeps, which can't be read, `err` saying why, for each to
/// be read again from its service. What to tell the person of it.
fn let_calendars_go(database: &mut Database, err: &ore_store::Error) -> String {
    // Should they stay, the next run finds them as unreadable and tries again; until then, what
    // is read again stands over them.
    database.clear_calendars().ok();
    format!(
        "Ore couldn’t read the calendars it kept ({err}), so it reads them again from their services. \
         Any change to an event not yet sent to them is lost."
    )
}

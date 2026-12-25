//! What a message goes without that it was to have ([`LeftOut`]): what of the message it forwards couldn't
//! be read, here or from its server, the quote of a reply closed before the message it answers was here, and
//! files that weren't there yet as it was closed. It says so as it starts, and asks again before it goes, as
//! whoever gets it can't tell that anything is missing.

use ore_core::{Draft, Enclosed, LeftOut, Missing};
use ore_ui::format;

use crate::asking::Alert;

const PREVIEW: &str = "The original message couldn’t be read in full, so only its preview is included";
const UNQUOTED: &str = "You closed this reply before the message it answers was here, so it doesn’t quote it";

/// What a forward that starts without `left_out` says; `None` when that is nothing.
pub(crate) fn forward_alert(left_out: &LeftOut) -> Option<Alert> {
    let said = match (left_out.text, &left_out.files) {
        (false, Missing::Nothing) => return None,
        (true, Missing::Nothing) => format!("{PREVIEW}."),
        (true, files) => format!("{PREVIEW}, and {} couldn’t be attached.", named(files)),
        (false, Missing::Unnamed) => "Couldn’t attach the original message’s files.".to_owned(),
        (false, files) => format!("Couldn’t attach {} from the original message.", named(files)),
    };
    Some(Alert::new("Forward Incomplete", format!("{said} Check your connection, then forward it again.")))
}

/// What a copy of a draft that opened without the files `missing` says; `None` for one that has them all.
pub(crate) fn draft_alert(missing: &Missing) -> Option<Alert> {
    if *missing == Missing::Nothing {
        return None;
    }
    let (files, them) = (named(missing), if is_one(missing) { "it" } else { "them" });
    let said = format!(
        "Couldn’t open {files}, so this is a copy of the draft without {them}. The draft itself stays in Drafts as it \
         was."
    );
    Some(Alert::new("Draft Incomplete", said))
}

/// The question whether to send `draft` all the same without `left_out`: its title, and what it lacks.
pub(crate) fn question(draft: &Draft, left_out: &LeftOut) -> (&'static str, String) {
    let forwards = draft.enclosure.as_ref().is_some_and(|enclosure| enclosure.kind == Enclosed::Forward);
    let (title, text) = match (forwards, left_out.text) {
        (true, _) => ("Send an incomplete forward?", PREVIEW),
        (false, true) => ("Send without the original message?", UNQUOTED),
        (false, false) => ("Send without all its files?", ""),
    };
    let arent = if is_one(&left_out.files) { "isn’t" } else { "aren’t" };
    let said = match (left_out.text, &left_out.files) {
        (_, Missing::Nothing) => format!("{text}."),
        (true, files) => format!("{text}, and {} {arent} attached.", named(files)),
        (false, Missing::Unnamed) if forwards => "The original message’s files aren’t attached.".to_owned(),
        (false, Missing::Unnamed) => "Its files aren’t attached.".to_owned(),
        (false, files) => format!("{} {arent} attached.", named(files)),
    };
    (title, said)
}

/// The files `missing`, within a sentence that speaks of their message.
fn named(missing: &Missing) -> String {
    match missing {
        Missing::Nothing => String::new(),
        Missing::Named(names) => format::quoted(names),
        Missing::Unnamed => "its files".to_owned(),
    }
}

fn is_one(missing: &Missing) -> bool {
    matches!(missing, Missing::Named(names) if names.len() == 1)
}

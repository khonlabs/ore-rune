//! What a forward goes without of the message it carries: what of that couldn't be read, here or from
//! its server. It says so as it starts, and asks again before it goes, as whoever gets it can't tell
//! that anything is missing.

use ore_ui::format;

use crate::asking::{Alert, Confirm};
use crate::leaving::Going;

/// Which of a message's files couldn't be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Missing {
    /// None: all that were asked for were.
    #[default]
    Nothing,
    /// These, by name.
    Named(Vec<String>),
    /// All of them, by no name: its server lists them only with the message whole.
    Unnamed,
}

impl Missing {
    /// They, within a sentence that speaks of their message; `None` for none.
    fn said(&self) -> Option<String> {
        match self {
            Self::Nothing => None,
            Self::Named(names) => Some(format::quoted(names)),
            Self::Unnamed => Some("its files".to_owned()),
        }
    }

    /// What a draft that opened without them says; `None` for one that has them all.
    pub(crate) fn draft_alert(&self) -> Option<Alert> {
        let files = self.said()?;
        let them = if matches!(self, Self::Named(names) if names.len() == 1) { "it" } else { "them" };
        let said = format!(
            "Couldn’t open {files}, so this is a copy of the draft without {them}. The draft itself stays in Drafts \
             as it was."
        );
        Some(Alert::new("Draft Incomplete", said))
    }
}

/// What a forward goes without.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LeftOut {
    /// What the message says, but for its preview.
    pub(crate) text: bool,
    pub(crate) files: Missing,
}

impl LeftOut {
    pub(crate) fn is_nothing(&self) -> bool {
        *self == Self::default()
    }

    /// It, in a sentence; `None` for a forward that carries all of its message.
    fn said(&self) -> Option<String> {
        const PREVIEW: &str = "The original message couldn’t be read in full, so only its preview is included";
        match (self.text, self.files.said()) {
            (false, None) => None,
            (true, None) => Some(format!("{PREVIEW}.")),
            (true, Some(files)) => Some(format!("{PREVIEW}, and {files} couldn’t be attached.")),
            (false, Some(_)) if self.files == Missing::Unnamed => {
                Some("Couldn’t attach the original message’s files.".to_owned())
            }
            (false, Some(files)) => Some(format!("Couldn’t attach {files} from the original message.")),
        }
    }

    /// What the forward says as it starts; `None` when there is nothing to say.
    pub(crate) fn alert(&self) -> Option<Alert> {
        let said = self.said()?;
        Some(Alert::new("Forward Incomplete", format!("{said} Check your connection, then forward it again.")))
    }

    /// Whether to have it go as `going` says all the same; `None` when it goes without nothing.
    pub(crate) fn question(&self, going: Going) -> Option<Confirm> {
        Some(Confirm {
            key: "incomplete",
            title: "Send an incomplete forward?",
            said: self.said()?.into(),
            act: going.anyway(),
            keep: "Cancel",
        })
    }
}

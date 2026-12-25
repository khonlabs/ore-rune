//! Whether a message is ready to go, and why where it isn't: the one answer its Send button, the keys and
//! the menu bar go by. What only the person can see to they are told as they send it; files still on their
//! way are waited for, and the message goes once they have come
//! ([`Asking::OnceAttached`](crate::asking::Asking::OnceAttached)).

use crate::asking::Alert;
use crate::dock::Composer;
use crate::writing::{Field, Writing};

/// Why a message can't go yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NotYet {
    /// It waits for what it starts from: the message it answers, or a draft written elsewhere.
    Opening,
    /// It goes to no one.
    NoRecipients,
    /// The assistant is writing it.
    AssistantWriting,
    /// Another version of the draft it took up is being read ([`elsewhere`](crate::elsewhere)).
    VersionComing,
    /// Files are on their way into it.
    FilesComing,
}

impl NotYet {
    /// Whether Send waits for that to pass, and the message then goes by itself: the person has seen all it
    /// says, and nothing is left for them to do. What the assistant writes, and what was written elsewhere,
    /// they are yet to read.
    pub(crate) fn is_waited_for(self) -> bool {
        self == Self::FilesComing
    }

    /// It, beside a Send button.
    pub(crate) fn help(self) -> &'static str {
        match self {
            Self::Opening => "Still opening this message",
            Self::NoRecipients => "Add a recipient to send it",
            Self::AssistantWriting => "The assistant is still writing",
            Self::VersionComing => "Still reading what changed in this draft",
            Self::FilesComing => "Goes as soon as its files are attached",
        }
    }

    /// What the person is told as they send it all the same; `None` where that is waited for.
    pub(crate) fn alert(self) -> Option<Alert> {
        let message = match self {
            Self::Opening => "This message is still being opened. Send it once it’s here.",
            Self::NoRecipients => "Add at least one recipient.",
            Self::AssistantWriting => {
                "The assistant is still writing. Send the message once you’ve read what it wrote, or stop the \
                 assistant first."
            }
            Self::VersionComing => {
                "This draft was changed somewhere else, such as on your phone, and Ore is still reading what \
                 changed. Send it once you’ve seen that."
            }
            Self::FilesComing => return None,
        };
        let then = (self == Self::NoRecipients).then_some(Field::To);
        Some(Alert { then, ..Alert::new("Couldn’t Send", message) })
    }
}

impl Composer {
    /// Whether its message can go, as far as it has come. What is wrong with who is typed, or with the
    /// address it goes from, sending it says.
    pub(crate) fn ready(&self) -> Result<(), NotYet> {
        let Some(writing) = self.writing() else { return Err(NotYet::Opening) };
        if !writing.names_anyone() {
            Err(NotYet::NoRecipients)
        } else if writing.assist.is_working() {
            Err(NotYet::AssistantWriting)
        } else if writing.awaits_version() {
            Err(NotYet::VersionComing)
        } else if self.awaits_files() {
            // Last, as it is waited for: nothing the person has to see to comes after the wait.
            Err(NotYet::FilesComing)
        } else {
            Ok(())
        }
    }
}

impl Writing {
    /// Whether anything is typed in To, Cc or Bcc, or is being by an input method.
    fn names_anyone(&self) -> bool {
        let people = Field::ALL.into_iter().filter(|field| field.takes_people()).map(|field| self.edit(field));
        people.into_iter().any(|edit| edit.is_composing() || !edit.text.trim().is_empty())
    }
}

#[cfg(test)]
mod tests;

//! What a body trims, as Gmail trims it: the history a reply quotes and the signature its sender
//! closes with ([`ore_core::document::fresh`]). Three dots on a quiet pill stand where they were,
//! keyed `reader-trimmed-<message>`; pressed, they show them under the pill, keyed
//! `reader-trimmed-<message>-content`, and hide them again. A sign-off under the history stays
//! under it, where its sender wrote it, so nothing above the pill moves.

use ore_core::document::Fresh;
use ore_ui::{space, widgets};
use rune::{El, col};

use super::Page;
use crate::ReaderHost;

impl<H: ReaderHost> Page<'_, H> {
    /// `said`, what the page says itself, with the pill where it trims what it leaves out, and
    /// that under the pill while the person shows it.
    pub(super) fn fresh(&self, said: &Fresh<'_>) -> El {
        if !said.is_trimmed() {
            return self.part(said.blocks()).unwrap_or_else(col);
        }
        let message = self.message;
        let shown = self.host.reader().shows_trimmed(message);
        let pill = widgets::ellipsis_toggle(
            self.k,
            format!("reader-trimmed-{}", message.0),
            "Trimmed Content",
            shown,
            move |host: &mut H| host.reader_mut().turn_trimmed(message),
        );
        let mut parts = col().w_full().gap(space::SM).children(self.part(said.before()));
        parts = parts.child(pill.self_start());
        if shown {
            parts = parts.children(
                self.part(said.left_out())
                    .map(|left_out| left_out.key(format!("reader-trimmed-{}-content", message.0))),
            );
        }
        parts.children(self.part(said.after()))
    }
}

#[cfg(test)]
mod tests;

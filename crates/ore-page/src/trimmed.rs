//! What a body trims, as Gmail trims it: the history a reply quotes and the signature its sender
//! closes with ([`ore_core::document::fresh`]). Three dots on a quiet pill stand where they were,
//! keyed by the source's `trimmed` key; pressed, they show them under the pill, keyed
//! `<that>-content`, and hide them again. A sign-off under the history stays
//! under it, where its sender wrote it, so nothing above the pill moves.

use ore_core::document::Fresh;
use ore_ui::{space, widgets};
use rune::{El, col};

use super::Page;
use crate::Source;

impl<H: 'static, S: Source<H>> Page<'_, H, S> {
    /// `said`, what the page says itself, with the pill where it trims what it leaves out, and
    /// that under the pill while the person shows it.
    pub(super) fn fresh(&self, said: &Fresh<'_>) -> El {
        if !said.is_trimmed() {
            return self.part(said.blocks()).unwrap_or_else(col);
        }
        let source = self.source;
        let shown = source.shows_trimmed(self.host);
        let key = source.key("trimmed");
        let pill = widgets::ellipsis_toggle(self.k, key.clone(), "Trimmed Content", shown, move |host: &mut H| {
            source.turn_trimmed(host)
        });
        let mut parts = col().w_full().gap(space::SM).children(self.part(said.before()));
        parts = parts.child(pill.self_start());
        if shown {
            parts = parts.children(self.part(said.left_out()).map(|left_out| left_out.key(format!("{key}-content"))));
        }
        parts.children(self.part(said.after()))
    }
}

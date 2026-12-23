//! What a body trims, as Gmail trims it: the history a reply quotes and the signature its sender
//! closes with ([`ore_core::document::fresh`]). Three dots on a quiet pill stand where they were,
//! keyed by the source's `trimmed` key; pressed, they show them under the pill, keyed
//! `<that>-content`, and hide them again. A sign-off under the history stays under it, where its
//! sender wrote it, so nothing above the pill moves.

use ore_core::document::Fresh;
use ore_ui::widgets;
use rune::El;

use crate::Source;
use crate::page::{Page, Part};

/// `said`, what a page says itself, in parts: with the pill where it trims what it leaves out, and
/// that under it where it `shows`.
pub(crate) fn parts<'b>(said: &'b Fresh<'_>, shows: bool) -> Vec<Part<'b>> {
    if !said.is_trimmed() {
        return vec![Part::Says(said.blocks().collect())];
    }
    let mut parts = vec![Part::Says(said.before().collect()), Part::Toggle { shows }];
    if shows {
        parts.push(Part::Trimmed(said.left_out().collect()));
    }
    parts.push(Part::Says(said.after().collect()));
    parts
}

impl<H: 'static, S: Source<H>> Page<'_, H, S> {
    /// The pill that shows what the page trims, or hides it again.
    pub(crate) fn toggle(&self, shows: bool) -> El {
        let source = self.source;
        widgets::ellipsis_toggle(self.k, source.key("trimmed"), "Trimmed Content", shows, move |host: &mut H| {
            source.turn_trimmed(host)
        })
    }
}

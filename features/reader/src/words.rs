//! What a model wrote, block by block, for the person to read and select: a summary above the
//! conversation, a message in their language in place of its own words.

use ore_ai::{Block, Text};
use ore_ui::{space, widgets};
use rune::{El, TextStyle, row, text};
use rune_kit::Kit;

/// The blocks of `written`, running text set in `body` and headings in `heading`.
pub(crate) fn blocks<'a>(
    written: &'a Text,
    body: TextStyle,
    heading: TextStyle,
    k: &'a Kit,
) -> impl Iterator<Item = El> + 'a {
    let line = move |words: &str| widgets::selectable(k, text(words.to_owned()).font(body).color(k.c.text_base).wrap());
    written.blocks().iter().map(move |block| match block {
        Block::Paragraph(words) => line(words),
        // Set apart from what comes before it.
        Block::Heading(words) => widgets::selectable(k, text(words.clone()).font(heading).color(k.c.text_base).wrap())
            .role("heading")
            .pt(space::XS),
        Block::Item { number, text: words } => {
            let mark = number.map_or_else(|| "•".to_owned(), |number| format!("{number}."));
            row()
                .w_full()
                .gap(space::SM)
                .child(text(mark).font(body).color(k.c.text_muted))
                .child(line(words).grow(1.0).min_w(0.0))
        }
    })
}

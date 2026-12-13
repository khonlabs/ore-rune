//! Lists and quotes, which Ore sets in its own way: items beside their markers, and what someone
//! else wrote muted beside a line.

use ore_core::document::{Block, List, ListKind};
use ore_ui::prose;
use ore_ui::space;
use rune::{Align, El, col, el, row, text};

use super::{Page, Setting};
use crate::Source;

impl<H: 'static, S: Source<H>> Page<'_, H, S> {
    /// What someone else wrote, muted, beside a line.
    pub(super) fn quote(&self, inner: &[Block], setting: Setting) -> El {
        let c = &self.k.c;
        row()
            .w_full()
            .gap(space::MD - prose::QUOTE_LINE)
            .child(el().w(prose::QUOTE_LINE).radius(prose::QUOTE_LINE / 2.0).fill(c.border_base))
            .child(self.blocks(inner, Setting { ink: c.text_muted, ..setting.indented(space::MD) }).grow(1.0).shrink())
    }

    /// Items beside their bullets or numbers, which line up on their right edge. A marker isn't
    /// part of the selection, but an item copies with its own in front.
    pub(super) fn list(&self, list: &List, setting: Setting) -> El {
        let (k, scale) = (self.k, self.scale);
        let markers: Vec<String> = match list.kind {
            ListKind::Bullets => vec!["•".to_owned(); list.items.len()],
            ListKind::Numbers { start } => {
                (0..list.items.len()).map(|n| format!("{}.", u64::from(start) + n as u64)).collect()
            }
        };
        let widest = markers.iter().map(|marker| marker.chars().count()).max().unwrap_or(1);
        let marker_width = scale.length(space::MD.max(widest as f32 * space::SM));
        let setting = setting.indented(marker_width + space::SM);
        let items = list.items.iter().zip(markers).map(|(item, marker)| {
            let blocks = col().children(item.iter().enumerate().filter_map(|(n, block)| match block {
                Block::Paragraph(text) if n == 0 => {
                    Some(self.text(text, prose::body(k, scale), setting).copy_prefix(format!("{marker} ")))
                }
                _ => self.block(block, setting),
            }));
            row()
                .w_full()
                .items_start()
                .gap(space::SM)
                .child(text(marker).font(prose::body(k, scale)).color(k.c.text_muted).w(marker_width).align(Align::End))
                .child(blocks.grow(1.0).shrink())
        });
        col().gap(prose::ITEM_GAP).children(items)
    }
}

//! The pictures the person set among the words of what the composers write: decoded on Rune's
//! image workers as the reader's pictures are, once each, and let go once no composer holds them.

use ore_core::InlineImage;
use ore_feature_composer::ComposerId;
use ore_feature_reader::Picture;

use super::{Bodies, Slot};

impl Bodies {
    /// How far picture `content_id` of composer `composer`'s message has come.
    pub(crate) fn drafted_picture(&self, composer: ComposerId, content_id: &str) -> Picture<'_> {
        let slot = self.drafted.iter().find(|((of, id), _)| *of == composer && id == content_id);
        Slot::shown(slot.map(|(_, slot)| slot))
    }

    /// Brings the composers' pictures up to date with `set`, those the person set in each
    /// message: decodes each new one, notes those done, and lets go of the rest. True when one
    /// changed how it is drawn.
    pub(crate) fn refresh_drafted<'p>(&mut self, set: impl Iterator<Item = (ComposerId, &'p InlineImage)>) -> bool {
        let mut changed = false;
        let mut wanted = Vec::new();
        for (composer, picture) in set {
            let key = (composer, picture.content_id.clone());
            let at = match self.drafted.iter().position(|(held, _)| *held == key) {
                Some(at) => at,
                None => {
                    self.drafted.push((key.clone(), self.loader.decode(picture.data.clone())));
                    self.drafted.len() - 1
                }
            };
            let slot = &mut self.drafted[at].1;
            changed |= slot.settle();
            wanted.push(key);
        }
        let before = self.drafted.len();
        self.drafted.retain(|(key, _)| wanted.contains(key));
        changed | (self.drafted.len() != before)
    }
}

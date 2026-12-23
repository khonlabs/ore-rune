//! How far what a page shows reaches, past the boxes it is in too.

use ore_core::document::Overflow;

use crate::{Fragment, Shown};

/// How far right and down `fragments` reach, from the left and top of what they are in.
pub(crate) fn reach(fragments: &[Fragment<'_>]) -> [f32; 2] {
    let mut far = [0.0_f32; 2];
    for fragment in fragments {
        let [right, bottom] = match &fragment.shown {
            Shown::Box(boxed) if boxed.look.overflow == Overflow::Shows => over(fragment.size, reach(&boxed.inside)),
            Shown::Text(lines) => {
                let ends = lines.lines.iter().map(|line| [line.left + line.width, line.top + line.height]);
                ends.fold([0.0; 2], over)
            }
            _ => fragment.size,
        };
        far = over(far, [fragment.at[0] + right, fragment.at[1] + bottom]);
    }
    far
}

fn over(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0].max(b[0]), a[1].max(b[1])]
}

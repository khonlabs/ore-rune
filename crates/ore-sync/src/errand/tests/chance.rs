//! Mail sent as things happen by chance: requests fail, Ore closes, is restored from an older disk, and syncs,
//! and the person has messages go again. Whatever the order, a message goes, no more often than the person was
//! told that it might, and is never said not to have gone when it has.

use jiff::SignedDuration;

use super::{DAY, End, LATER, Ore, World, at};
use ore_core::{MailboxRole, Phase};

/// Numbers by chance, the same each time from the same seed.
#[derive(Debug)]
pub(super) struct Dice(u64);

impl Dice {
    fn new(seed: u64) -> Self {
        let mut dice = Self((seed + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        (0..4).for_each(|_| _ = dice.below(1));
        dice
    }

    /// Others, of their own.
    pub(super) fn another(&mut self) -> Self {
        Self(self.0.rotate_left(17) | 1)
    }

    pub(super) fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % limit
    }

    /// Whether what happens `percent` times of a hundred does.
    pub(super) fn falls(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    pub(super) fn one_of<T: Copy, const N: usize>(&mut self, of: [T; N]) -> T {
        of[self.below(N)]
    }
}

/// A server that things happen to.
pub(super) trait Chancy: World {
    /// From now on, what is asked of it fails as `dice` fall.
    fn leave_to_chance(&mut self, dice: Dice);

    /// Something happens to it.
    fn mishap(&mut self, dice: &mut Dice);

    /// Nothing does any more, and all that is asked of it gets there.
    fn calm(&mut self);

    /// Whether its Sent shows a message as soon as it went, by the Message-ID it was handed over with: one put
    /// back in the outbox from an older disk is found there.
    fn tells(&self) -> bool;

    /// How many times it sent the message on.
    fn times_sent(&self) -> usize;
}

/// What happens to a message until it has gone, or is left to the person for good.
struct Play<W> {
    ore: Ore<W>,
    dice: Dice,
    /// How often the person had it go again, told that it may have gone.
    risked: usize,
    /// What happened, for a play that comes out wrong.
    log: Vec<String>,
}

impl<W: Chancy> Play<W> {
    /// Plays until nothing moves any more, things happening for a while.
    fn play(mut self, how: &str) {
        self.ore.world.leave_to_chance(self.dice.another());
        self.ore.send(Vec::new());
        for step in 0..400 {
            if step == 120 {
                self.ore.world.calm();
            }
            let Some(phase) = self.ore.phase() else { break };
            self.log.push(format!("{} {phase:?}, sent {}", self.ore.now, self.ore.world.times_sent()));
            self.is_said_so(&phase, how);
            if !self.goes_on(&phase, step < 120) {
                break;
            }
            self.ore.work();
        }
        self.ore.world.calm();
        self.ore.ends = None;
        self.comes_out(how);
    }

    /// Something happens, or time passes: whether it does, `phase` being where the message stands.
    fn goes_on(&mut self, phase: &Phase, by_chance: bool) -> bool {
        let id = self.ore.store.outbox().next().expect("the message").id;
        if by_chance && self.dice.falls(30) {
            self.ore.world.mishap(&mut self.dice);
        }
        match (phase, self.dice.below(100)) {
            (_, 0..20) if by_chance => self.ore.sync(),
            (_, 20..25) if by_chance && self.ore.world.tells() => {
                let kept = 2 + self.dice.below(self.ore.saved.len() - 1);
                let later = self.dice.one_of([5, 600, 7_000, DAY]);
                self.log.push(format!("restored as of {kept} of {}, {later} s on", self.ore.saved.len()));
                self.ore.reopen_as_of(kept, self.ore.now + SignedDuration::from_secs(later));
            }
            (Phase::Unsent { maybe_sent, .. }, _) if by_chance => {
                self.risked += usize::from(*maybe_sent);
                self.has_it_go(id);
            }
            (Phase::Unsent { .. }, _) => return false,
            (Phase::Retrying { .. }, 25..35) => {
                self.risked += usize::from(phase.is_unsettled());
                self.has_it_go(id);
            }
            (_, 35..45) if by_chance => {
                self.ore.ends = Some((self.ore.errands + 1, self.dice.one_of([End::Before, End::After])));
                self.log.push(format!("to end at {:?}", self.ore.ends));
            }
            _ => return self.ore.wait(),
        }
        true
    }

    fn has_it_go(&mut self, id: ore_core::OutboxId) {
        self.log.push("has it go".to_owned());
        self.ore.store.send_now(id, self.ore.now);
        self.ore.save();
    }

    /// What the person reads of the message by `phase` is so.
    fn is_said_so(&self, phase: &Phase, how: &str) {
        let is_told_unsent = matches!(phase, Phase::Unsent { maybe_sent: false, .. });
        let went = self.ore.world.times_sent() > 0 && self.risked == 0;
        assert!(!(is_told_unsent && went), "said not to have gone: {how}:\n{}", self.log.join("\n"));
    }

    fn comes_out(mut self, how: &str) {
        let phase = self.ore.phase();
        self.ore.now = self.ore.now.max(LATER);
        self.ore.world.pass(self.ore.now);
        let (sent, risked) = (self.ore.world.times_sent(), self.risked);
        let log = self.log.join("\n");
        assert!(sent <= 1 + risked, "sent {sent} times, {risked} risked: {how}:\n{log}");
        match phase {
            Some(phase) => assert!(matches!(phase, Phase::Unsent { .. }), "waits for ever: {how}:\n{log}"),
            None => {
                assert!(sent > 0, "lost: {how}:\n{log}");
                // What it left is taken away.
                for _ in 0..3 {
                    self.ore.work();
                    self.ore.now += SignedDuration::from_hours(2);
                }
                self.ore.sync();
                self.ore.sync();
                assert_eq!(self.ore.store.leftovers().count(), 0, "{how}:\n{log}");
                assert_eq!(self.ore.shown_in(MailboxRole::Drafts), 0, "{how}:\n{log}");
                // Where Ore is to file the copies, it doesn't of a try no one answered.
                let shown = self.ore.shown_in(MailboxRole::Sent);
                assert!((1..=sent).contains(&shown), "Sent shows {shown} of {sent}: {how}:\n{log}");
            }
        }
    }
}

/// How many plays of a server are enough to find what goes wrong of a change, and no wait to speak of.
pub(super) const PLAYS: u64 = 32;

/// Plays a message sent through what `opens`, by a number of its own, `times` times.
pub(super) fn by_chance<W: Chancy>(times: u64, opens: impl Fn(&mut Dice) -> Ore<W>) {
    for seed in 0..times {
        let mut dice = Dice::new(seed);
        let ore = opens(&mut dice);
        assert_eq!(ore.now, at(0));
        Play { ore, dice, risked: 0, log: Vec::new() }.play(&format!("seed {seed}"));
    }
}

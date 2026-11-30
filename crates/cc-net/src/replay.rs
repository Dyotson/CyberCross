//! Sliding window over received packet counters.

use crate::REPLAY_WINDOW;

const WORDS: usize = REPLAY_WINDOW / 64;

/// Remembers which of the last `REPLAY_WINDOW` counters were received. Bit `d` of the
/// bitmap stands for counter `highest - d`.
pub(crate) struct ReplayWindow {
    highest: u64,
    words: [u64; WORDS],
    seen_any: bool,
}

impl ReplayWindow {
    pub(crate) fn new() -> Self {
        ReplayWindow {
            highest: 0,
            words: [0; WORDS],
            seen_any: false,
        }
    }

    fn bit(&self, d: u64) -> bool {
        let word = usize::try_from(d / 64).unwrap_or(usize::MAX);
        self.words
            .get(word)
            .is_some_and(|w| (w >> (d % 64)) & 1 == 1)
    }

    fn set(&mut self, d: u64) {
        let word = usize::try_from(d / 64).unwrap_or(usize::MAX);
        if let Some(w) = self.words.get_mut(word) {
            *w |= 1 << (d % 64);
        }
    }

    /// Whether a packet with this counter may still be accepted. This does not record
    /// anything: call [`insert`](Self::insert) only after the packet authenticated.
    pub(crate) fn check(&self, counter: u64) -> bool {
        if !self.seen_any || counter > self.highest {
            return true;
        }
        let d = self.highest - counter;
        d < REPLAY_WINDOW as u64 && !self.bit(d)
    }

    /// Records an authenticated counter.
    pub(crate) fn insert(&mut self, counter: u64) {
        if !self.seen_any {
            self.seen_any = true;
            self.highest = counter;
            self.words = [0; WORDS];
            self.set(0);
        } else if counter > self.highest {
            self.shift(counter - self.highest);
            self.highest = counter;
            self.set(0);
        } else {
            self.set(self.highest - counter);
        }
    }

    fn shift(&mut self, by: u64) {
        if by >= REPLAY_WINDOW as u64 {
            self.words = [0; WORDS];
            return;
        }
        let word_shift = (by / 64) as usize;
        let bit_shift = (by % 64) as u32;
        let old = self.words;
        for (i, slot) in self.words.iter_mut().enumerate() {
            let hi = i
                .checked_sub(word_shift)
                .and_then(|j| old.get(j))
                .copied()
                .unwrap_or(0);
            let lo = i
                .checked_sub(word_shift + 1)
                .and_then(|j| old.get(j))
                .copied()
                .unwrap_or(0);
            *slot = if bit_shift == 0 {
                hi
            } else {
                (hi << bit_shift) | (lo >> (64 - bit_shift))
            };
        }
    }

    /// The `ack_base` and `ack_bits` fields describing what has been received, or `None`
    /// before the first packet.
    pub(crate) fn ack_fields(&self) -> Option<(u32, u32)> {
        if !self.seen_any {
            return None;
        }
        let mut bits = 0u32;
        for i in 0..32u64 {
            if self.bit(i + 1) {
                bits |= 1 << i;
            }
        }
        Some((self.highest as u32, bits))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn xorshift(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    #[test]
    fn accepts_once_and_rejects_replays() {
        let mut w = ReplayWindow::new();
        assert!(w.check(0));
        w.insert(0);
        assert!(!w.check(0));
        assert!(w.check(1));
        w.insert(5);
        assert!(w.check(3));
        assert!(!w.check(5));
        w.insert(3);
        assert!(!w.check(3));
    }

    #[test]
    fn too_old_is_rejected() {
        let mut w = ReplayWindow::new();
        w.insert(5000);
        assert!(!w.check(5000 - REPLAY_WINDOW as u64));
        assert!(w.check(5000 - REPLAY_WINDOW as u64 + 1));
        assert!(!w.check(0));
    }

    #[test]
    fn matches_a_naive_model() {
        let mut rng = 0x1234_5678_9abc_def1u64;
        for round in 0..20 {
            let mut w = ReplayWindow::new();
            let mut seen = BTreeSet::new();
            let mut highest: Option<u64> = None;
            let spread = if round % 2 == 0 { 40 } else { 3000 };
            let mut base = 0u64;
            for _ in 0..4000 {
                base += xorshift(&mut rng) % 3;
                let c = base.saturating_sub(xorshift(&mut rng) % spread);
                let model = match highest {
                    None => true,
                    Some(h) => c > h || (h - c < REPLAY_WINDOW as u64 && !seen.contains(&c)),
                };
                assert_eq!(w.check(c), model, "counter {c}");
                if model {
                    w.insert(c);
                    seen.insert(c);
                    highest = Some(highest.map_or(c, |h| h.max(c)));
                }
            }
        }
    }

    #[test]
    fn ack_fields_reflect_history() {
        let mut w = ReplayWindow::new();
        assert!(w.ack_fields().is_none());
        for c in [10u64, 11, 13, 14] {
            w.insert(c);
        }
        let (base, bits) = w.ack_fields().unwrap();
        assert_eq!(base, 14);
        // 13 -> bit 0, 12 missing -> bit 1, 11 -> bit 2, 10 -> bit 3
        assert_eq!(bits, 0b1101);
    }
}

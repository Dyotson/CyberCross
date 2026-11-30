//! Per-guest rate limits of section 7.6.

use cc_net::Time;

/// Messages per second a guest may send, by kind.
pub(crate) const PLAYER_STATE_PER_S: u32 = 30;
pub(crate) const VEHICLE_STATE_PER_S: u32 = 30;
pub(crate) const FIRE_PER_S: u32 = 30;
pub(crate) const RELIABLE_PER_S: u32 = 60;
pub(crate) const CHAT_PER_S: u32 = 4;

const MILLI: u64 = 1000;

/// A token bucket that holds one second's worth of messages and refills continuously.
/// Tokens are counted in thousandths so a refill per millisecond is exact.
#[derive(Debug, Clone)]
pub(crate) struct Bucket {
    rate: u32,
    tokens: u64,
    last: Option<Time>,
}

impl Bucket {
    pub(crate) fn new(per_second: u32) -> Self {
        Self {
            rate: per_second,
            tokens: u64::from(per_second) * MILLI,
            last: None,
        }
    }

    /// Takes one token if there is one.
    pub(crate) fn allow(&mut self, now: Time) -> bool {
        let cap = u64::from(self.rate) * MILLI;
        if let Some(last) = self.last {
            let elapsed = now
                .saturating_sub(last)
                .as_millis()
                .min(u128::from(u64::MAX)) as u64;
            self.tokens = self
                .tokens
                .saturating_add(elapsed.saturating_mul(u64::from(self.rate)))
                .min(cap);
        }
        self.last = Some(self.last.map_or(now, |l| l.max(now)));
        if self.tokens >= MILLI {
            self.tokens -= MILLI;
            true
        } else {
            false
        }
    }
}

/// The buckets of one guest.
#[derive(Debug, Clone)]
pub(crate) struct Limits {
    player_state: Bucket,
    vehicle_state: Bucket,
    fire: Bucket,
    reliable: Bucket,
    chat: Bucket,
}

impl Limits {
    pub(crate) fn new() -> Self {
        Self {
            player_state: Bucket::new(PLAYER_STATE_PER_S),
            vehicle_state: Bucket::new(VEHICLE_STATE_PER_S),
            fire: Bucket::new(FIRE_PER_S),
            reliable: Bucket::new(RELIABLE_PER_S),
            chat: Bucket::new(CHAT_PER_S),
        }
    }

    /// Whether a message of this type byte may pass. Types the host does not meter pass.
    pub(crate) fn allow(&mut self, msg_type: u8, reliable: bool, now: Time) -> bool {
        let mut ok = true;
        if reliable {
            ok = self.reliable.allow(now);
        }
        let kind = match msg_type {
            0x20 => Some(&mut self.player_state),
            0x21 => Some(&mut self.vehicle_state),
            0x23 => Some(&mut self.fire),
            0x03 if reliable => Some(&mut self.chat),
            _ => None,
        };
        if let Some(b) = kind {
            ok = b.allow(now) && ok;
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn bucket_allows_a_burst_then_the_rate() {
        let mut b = Bucket::new(30);
        let mut allowed = 0;
        for _ in 0..100 {
            if b.allow(Duration::ZERO) {
                allowed += 1;
            }
        }
        assert_eq!(allowed, 30);
        let mut allowed = 0;
        for i in 1..=1000u64 {
            if b.allow(Duration::from_millis(i)) {
                allowed += 1;
            }
        }
        assert_eq!(allowed, 30);
    }

    #[test]
    fn time_going_backwards_does_not_refill() {
        let mut b = Bucket::new(4);
        for _ in 0..4 {
            assert!(b.allow(Duration::from_secs(10)));
        }
        assert!(!b.allow(Duration::from_secs(5)));
        assert!(!b.allow(Duration::from_secs(10)));
    }
}

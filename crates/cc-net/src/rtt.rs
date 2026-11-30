//! Round-trip time estimation after RFC 6298.

use std::time::Duration;

use crate::Config;

/// Samples above this are clipped so a stalled caller clock cannot poison the estimate.
const MAX_SAMPLE: Duration = Duration::from_secs(60);

/// Smoothed RTT, variance and the exponential backoff applied after timeouts.
pub(crate) struct Rtt {
    srtt: Option<Duration>,
    rttvar: Duration,
    backoff: u32,
}

impl Rtt {
    pub(crate) fn new() -> Self {
        Rtt {
            srtt: None,
            rttvar: Duration::ZERO,
            backoff: 0,
        }
    }

    /// Smoothed round-trip time, if any sample was taken.
    pub(crate) fn smoothed(&self) -> Option<Duration> {
        self.srtt
    }

    /// Folds in one measurement and clears the backoff.
    pub(crate) fn sample(&mut self, r: Duration) {
        let r = r.min(MAX_SAMPLE);
        match self.srtt {
            None => {
                self.srtt = Some(r);
                self.rttvar = r / 2;
            }
            Some(srtt) => {
                let err = srtt.abs_diff(r);
                self.rttvar = self.rttvar.saturating_mul(3).saturating_add(err) / 4;
                self.srtt = Some(srtt.saturating_mul(7).saturating_add(r) / 8);
            }
        }
        self.backoff = 0;
    }

    /// Doubles the timeout after a retransmission timeout fired.
    pub(crate) fn back_off(&mut self) {
        self.backoff = (self.backoff + 1).min(8);
    }

    /// The current retransmission timeout.
    pub(crate) fn rto(&self, cfg: &Config) -> Duration {
        let base = match self.srtt {
            Some(srtt) => srtt.saturating_add(self.rttvar.saturating_mul(4)),
            None => cfg.rto_initial,
        };
        let clamped = base.clamp(cfg.rto_min, cfg.rto_max);
        clamped
            .saturating_mul(1u32 << self.backoff)
            .min(cfg.rto_max)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> Config {
        Config::new([0; 32], 0, 1)
    }

    #[test]
    fn first_sample_sets_srtt_and_var() {
        let mut r = Rtt::new();
        assert_eq!(r.rto(&cfg()), Duration::from_secs(1));
        r.sample(Duration::from_millis(80));
        assert_eq!(r.smoothed(), Some(Duration::from_millis(80)));
        // 80 + 4 * 40 = 240 ms
        assert_eq!(r.rto(&cfg()), Duration::from_millis(240));
    }

    #[test]
    fn rto_is_clamped_and_backs_off() {
        let mut r = Rtt::new();
        r.sample(Duration::from_millis(1));
        assert_eq!(r.rto(&cfg()), Duration::from_millis(100));
        r.back_off();
        assert_eq!(r.rto(&cfg()), Duration::from_millis(200));
        for _ in 0..20 {
            r.back_off();
        }
        assert_eq!(r.rto(&cfg()), Duration::from_secs(2));
        r.sample(Duration::from_millis(1));
        assert!(r.rto(&cfg()) <= Duration::from_millis(150));
    }
}

//! The set of paths a connection knows, which one carries traffic and when to probe.

use std::time::Duration;

use crate::{Config, Path, Time};

/// Candidate paths kept per connection.
pub(crate) const MAX_PATHS: usize = 8;

pub(crate) struct PathInfo {
    pub(crate) path: Path,
    /// Start of the window in which a direct path is probed.
    probe_since: Time,
    /// Last authenticated packet received on this path.
    last_rx: Option<Time>,
    last_probe: Option<Time>,
    /// Round-trip time proven by an answered probe, cleared when the path goes quiet.
    rtt: Option<Duration>,
}

/// All paths of one connection and the choice among them.
pub(crate) struct PathSet {
    infos: Vec<PathInfo>,
    active: Option<Path>,
}

impl PathSet {
    pub(crate) fn new() -> Self {
        PathSet {
            infos: Vec::new(),
            active: None,
        }
    }

    /// Whether no path is known at all (a host connection before the guest's first
    /// authenticated packet).
    pub(crate) fn is_empty(&self) -> bool {
        self.infos.is_empty()
    }

    /// The path used for sending, if one is currently trusted.
    pub(crate) fn active(&self) -> Option<Path> {
        self.active
    }

    fn find(&self, path: Path) -> Option<&PathInfo> {
        self.infos.iter().find(|i| i.path == path)
    }

    fn find_mut(&mut self, path: Path) -> Option<&mut PathInfo> {
        self.infos.iter_mut().find(|i| i.path == path)
    }

    /// Makes room for one more path by dropping the stalest one that is neither active
    /// nor has ever been heard from. Returns false when nothing may be dropped.
    fn make_room(&mut self) -> bool {
        if self.infos.len() < MAX_PATHS {
            return true;
        }
        let victim = self
            .infos
            .iter()
            .enumerate()
            .filter(|(_, i)| Some(i.path) != self.active)
            .min_by_key(|(_, i)| (i.last_rx.is_some(), i.last_rx.unwrap_or(i.probe_since)))
            .map(|(idx, _)| idx);
        match victim {
            Some(idx) => {
                self.infos.swap_remove(idx);
                true
            }
            None => false,
        }
    }

    /// Adds a candidate learned from outside (an address list, a hub notice). Adding a
    /// known path restarts its probing window. Returns whether it is known afterwards.
    pub(crate) fn add(&mut self, path: Path, now: Time) -> bool {
        if let Some(info) = self.find_mut(path) {
            info.probe_since = now;
            return true;
        }
        if !self.make_room() {
            return false;
        }
        self.infos.push(PathInfo {
            path,
            probe_since: now,
            last_rx: None,
            last_probe: None,
            rtt: None,
        });
        true
    }

    /// Records an authenticated packet received on `path`, learning the path if it is new.
    pub(crate) fn received(&mut self, path: Path, now: Time) {
        if self.find(path).is_none() && !self.add(path, now) {
            return;
        }
        if let Some(info) = self.find_mut(path) {
            info.last_rx = Some(now);
        }
    }

    /// Records the round trip of an answered probe on `path`.
    pub(crate) fn rtt_sample(&mut self, path: Path, sample: Duration) {
        if let Some(info) = self.find_mut(path) {
            info.rtt = Some(match info.rtt {
                Some(old) => old.saturating_mul(7).saturating_add(sample) / 8,
                None => sample,
            });
        }
    }

    fn valid(info: &PathInfo, now: Time, cfg: &Config) -> bool {
        info.last_rx
            .is_some_and(|t| now.saturating_sub(t) < cfg.path_valid_for)
    }

    fn quiet(info: &PathInfo, now: Time, cfg: &Config) -> bool {
        info.last_rx
            .is_none_or(|t| now.saturating_sub(t) >= cfg.path_quiet_after)
    }

    /// Re-evaluates which path to send on. Returns `Some(new_active)` when it changed.
    ///
    /// Direct beats relay and a lower round trip beats a higher one, but a path only
    /// displaces a working one after an answered probe has proven it carries traffic in
    /// both directions, and a clearly better direct path (a quarter faster) is needed to
    /// move between direct paths, so the choice does not flap.
    pub(crate) fn reselect(&mut self, now: Time, cfg: &Config) -> Option<Option<Path>> {
        let current = self.active;
        for info in &mut self.infos {
            let lapsed = !Self::valid(info, now, cfg)
                || (Some(info.path) == current && Self::quiet(info, now, cfg));
            // A path that stopped answering is probed again for a while.
            if lapsed && (info.rtt.take().is_some() || Some(info.path) == current) {
                info.probe_since = now;
            }
        }
        let eligible = |i: &&PathInfo| {
            Self::valid(i, now, cfg) && !(Some(i.path) == current && Self::quiet(i, now, cfg))
        };
        let cur = current.and_then(|p| self.find(p)).filter(eligible);
        let best = |direct: bool| {
            self.infos
                .iter()
                .filter(|i| i.path.is_direct() == direct)
                .filter(eligible)
                .min_by_key(|i| i.rtt.unwrap_or(Duration::MAX))
        };
        let best_direct = best(true);
        let best_relay = best(false);
        let next = match cur {
            Some(c) if c.path.is_direct() => match best_direct {
                Some(b)
                    if b.path != c.path
                        && b.rtt.is_some_and(|br| {
                            c.rtt
                                .is_none_or(|cr| br.saturating_mul(4) < cr.saturating_mul(3))
                        }) =>
                {
                    Some(b.path)
                }
                _ => Some(c.path),
            },
            Some(c) => match best_direct {
                Some(b) if b.rtt.is_some() => Some(b.path),
                _ => Some(c.path),
            },
            None => best_direct.or(best_relay).map(|i| i.path),
        };
        if next != current {
            self.active = next;
            Some(next)
        } else {
            None
        }
    }

    /// Paths to put a data packet on: the active one, or every known path while none is
    /// trusted.
    pub(crate) fn send_targets(&self) -> Vec<Path> {
        match self.active {
            Some(p) => vec![p],
            None => self.infos.iter().map(|i| i.path).collect(),
        }
    }

    /// Paths a final `CLOSE` should try: all that are valid, or all known if none is.
    pub(crate) fn close_targets(&self, now: Time, cfg: &Config) -> Vec<Path> {
        let valid: Vec<Path> = self
            .infos
            .iter()
            .filter(|i| Self::valid(i, now, cfg))
            .map(|i| i.path)
            .collect();
        if valid.is_empty() {
            self.infos.iter().map(|i| i.path).take(4).collect()
        } else {
            valid.into_iter().take(4).collect()
        }
    }

    fn probe_deadline(&self, info: &PathInfo, cfg: &Config) -> Option<Time> {
        let interval = if info.path.is_direct() {
            cfg.probe_interval
        } else {
            cfg.relay_probe_interval
        };
        if self.active == Some(info.path) {
            return None;
        }
        let interval = if self.active.is_none() {
            cfg.probe_interval
        } else {
            interval
        };
        Some(match info.last_probe {
            Some(t) => t.saturating_add(interval),
            None => info.probe_since,
        })
    }

    fn probing(&self, info: &PathInfo, now: Time, cfg: &Config) -> bool {
        // With no trusted path every known path is tried; otherwise a direct path is
        // only worth probing for a while after it was learned.
        self.active.is_none()
            || !info.path.is_direct()
            || now.saturating_sub(info.probe_since) < cfg.direct_probe_window
    }

    /// The next path that is due for a probe `PING`.
    pub(crate) fn probe_due(&self, now: Time, cfg: &Config) -> Option<Path> {
        self.infos
            .iter()
            .filter(|i| self.probing(i, now, cfg))
            .filter(|i| self.probe_deadline(i, cfg).is_some_and(|d| d <= now))
            .map(|i| i.path)
            .next()
    }

    /// Notes that a probe was sent on `path`.
    pub(crate) fn probed(&mut self, path: Path, now: Time) {
        if let Some(info) = self.find_mut(path) {
            info.last_probe = Some(now);
        }
    }

    /// The earliest time at which path state needs attention.
    pub(crate) fn next_timeout(&self, now: Time, cfg: &Config) -> Option<Time> {
        let mut best: Option<Time> = None;
        let mut take = |t: Time| best = Some(best.map_or(t, |b| b.min(t)));
        for info in &self.infos {
            if let Some(rx) = info.last_rx {
                let expiry = rx.saturating_add(cfg.path_valid_for);
                if expiry > now {
                    take(expiry);
                }
                if self.active == Some(info.path) {
                    let quiet = rx.saturating_add(cfg.path_quiet_after);
                    if quiet > now {
                        take(quiet);
                    }
                }
            }
            if self.probing(info, now, cfg) {
                if let Some(d) = self.probe_deadline(info, cfg) {
                    take(d);
                }
            }
        }
        best
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.infos.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, SocketAddr};

    fn direct(n: u8) -> Path {
        Path::Direct(SocketAddr::from((Ipv4Addr::new(10, 0, 0, n), 1000)))
    }

    fn ms(n: u64) -> Time {
        Duration::from_millis(n)
    }

    fn cfg() -> Config {
        Config::new([0; 32], 0, 1)
    }

    #[test]
    fn first_heard_path_becomes_active() {
        let c = cfg();
        let mut s = PathSet::new();
        s.add(Path::Relay(1), ms(0));
        s.add(direct(1), ms(0));
        assert_eq!(s.reselect(ms(0), &c), None, "nothing heard yet");
        s.received(Path::Relay(1), ms(10));
        assert_eq!(s.reselect(ms(10), &c), Some(Some(Path::Relay(1))));
    }

    #[test]
    fn direct_needs_proof_before_displacing_relay() {
        let c = cfg();
        let mut s = PathSet::new();
        s.received(Path::Relay(1), ms(0));
        s.reselect(ms(0), &c);
        s.received(direct(1), ms(100));
        assert_eq!(s.reselect(ms(100), &c), None);
        s.rtt_sample(direct(1), ms(20));
        assert_eq!(s.reselect(ms(120), &c), Some(Some(direct(1))));
    }

    #[test]
    fn quiet_active_falls_back_and_recovers_only_with_proof() {
        let c = cfg();
        let mut s = PathSet::new();
        s.received(Path::Relay(1), ms(0));
        s.received(direct(1), ms(0));
        s.rtt_sample(direct(1), ms(20));
        assert_eq!(s.reselect(ms(0), &c), Some(Some(direct(1))));
        // relay keeps being heard, direct goes silent
        for t in [1000u64, 2000, 3000] {
            s.received(Path::Relay(1), ms(t));
        }
        assert_eq!(s.reselect(ms(3000), &c), Some(Some(Path::Relay(1))));
        // direct is heard again but has not answered a probe yet
        s.received(direct(1), ms(3500));
        assert_eq!(s.reselect(ms(3500), &c), None);
        s.rtt_sample(direct(1), ms(25));
        assert_eq!(s.reselect(ms(3600), &c), Some(Some(direct(1))));
    }

    #[test]
    fn nothing_valid_means_no_active_path() {
        let c = cfg();
        let mut s = PathSet::new();
        s.received(direct(1), ms(0));
        s.reselect(ms(0), &c);
        assert_eq!(s.reselect(ms(5000), &c), Some(None));
        assert_eq!(s.send_targets(), vec![direct(1)]);
        s.add(Path::Relay(2), ms(5000));
        assert_eq!(s.send_targets().len(), 2);
    }

    #[test]
    fn probing_schedule() {
        let c = cfg();
        let mut s = PathSet::new();
        s.received(direct(1), ms(0));
        s.reselect(ms(0), &c);
        s.add(direct(2), ms(0));
        s.add(Path::Relay(3), ms(0));
        // the active path is never probed; new paths are probed at once
        assert_eq!(s.probe_due(ms(0), &c), Some(direct(2)));
        s.probed(direct(2), ms(0));
        assert_eq!(s.probe_due(ms(0), &c), Some(Path::Relay(3)));
        s.probed(Path::Relay(3), ms(0));
        assert_eq!(s.probe_due(ms(999), &c), None);
        assert_eq!(s.probe_due(ms(1000), &c), Some(direct(2)));
        for t in [1000u64, 2000, 3000, 4000] {
            s.probed(direct(2), ms(t));
        }
        assert_eq!(s.probe_due(ms(4999), &c), None);
        s.probed(direct(2), ms(5000));
        assert_eq!(s.probe_due(ms(5000), &c), Some(Path::Relay(3)));
        // a direct path stops being probed 30 s after it was learned, the relay never does
        s.probed(Path::Relay(3), ms(29_000));
        s.probed(direct(2), ms(29_000));
        assert_eq!(s.probe_due(ms(31_000), &c), None);
        assert_eq!(s.probe_due(ms(34_000), &c), Some(Path::Relay(3)));
    }

    #[test]
    fn path_table_is_bounded() {
        let c = cfg();
        let mut s = PathSet::new();
        for n in 0..50u8 {
            s.received(direct(n), ms(u64::from(n)));
            s.reselect(ms(u64::from(n)), &c);
        }
        assert!(s.len() <= MAX_PATHS);
    }
}

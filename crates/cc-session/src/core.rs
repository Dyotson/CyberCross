use std::collections::VecDeque;
use std::sync::{MutexGuard, PoisonError};
use std::time::Duration;

use cc_net::{Endpoint, Time};

use crate::event::Event;
use crate::playback::{Playback, SharedPlayback};
use crate::sender::LocalSender;

/// Events waiting for the game layer. The oldest is dropped beyond this.
pub(crate) const MAX_QUEUED_EVENTS: usize = 4096;
const STATS_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
pub(crate) struct EventQueue {
    queue: VecDeque<Event>,
    pub(crate) dropped: u64,
}

impl EventQueue {
    pub(crate) fn push(&mut self, e: Event) {
        if self.queue.len() >= MAX_QUEUED_EVENTS {
            self.queue.pop_front();
            self.dropped += 1;
        }
        self.queue.push_back(e);
    }

    pub(crate) fn pop(&mut self) -> Option<Event> {
        self.queue.pop_front()
    }

    pub(crate) fn len(&self) -> usize {
        self.queue.len()
    }
}

/// Bytes per second, averaged over the last few statistics intervals.
#[derive(Debug, Default)]
pub(crate) struct Traffic {
    last_at: Option<Time>,
    last_in: u64,
    last_out: u64,
    pub(crate) rate_in: u32,
    pub(crate) rate_out: u32,
}

impl Traffic {
    pub(crate) fn update(&mut self, now: Time, total_in: u64, total_out: u64) {
        if let Some(at) = self.last_at {
            let dt = now.saturating_sub(at).as_secs_f64();
            if dt > 0.0 {
                let r_in = total_in.saturating_sub(self.last_in) as f64 / dt;
                let r_out = total_out.saturating_sub(self.last_out) as f64 / dt;
                self.rate_in = ((f64::from(self.rate_in) + r_in) / 2.0) as u32;
                self.rate_out = ((f64::from(self.rate_out) + r_out) / 2.0) as u32;
            }
        }
        self.last_at = Some(now);
        self.last_in = total_in;
        self.last_out = total_out;
    }
}

/// State both roles share.
#[derive(Debug)]
pub(crate) struct Core {
    pub(crate) ep: Endpoint,
    pub(crate) now: Time,
    pub(crate) events: EventQueue,
    pub(crate) playback: SharedPlayback,
    pub(crate) sender: LocalSender,
    pub(crate) traffic: Traffic,
    pub(crate) next_stats: Time,
    /// Bytes of connections that have ended, so the totals do not go backwards.
    pub(crate) closed_in: u64,
    pub(crate) closed_out: u64,
}

impl Core {
    pub(crate) fn new(ep: Endpoint, playback: SharedPlayback, clock_origin: u32) -> Self {
        Self {
            ep,
            now: Time::ZERO,
            events: EventQueue::default(),
            playback,
            sender: LocalSender::new(clock_origin),
            traffic: Traffic::default(),
            next_stats: Time::ZERO,
            closed_in: 0,
            closed_out: 0,
        }
    }

    pub(crate) fn advance(&mut self, now: Time) {
        self.now = self.now.max(now);
    }

    pub(crate) fn pb(&self) -> MutexGuard<'_, Playback> {
        self.playback.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn stats_due(&mut self) -> bool {
        if self.now >= self.next_stats {
            self.next_stats = self.now.saturating_add(STATS_INTERVAL);
            true
        } else {
            false
        }
    }
}

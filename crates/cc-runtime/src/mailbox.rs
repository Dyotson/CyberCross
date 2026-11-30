//! What the game thread and the network thread share.
//!
//! One small mutex-protected record: the newest local state and the outgoing messages go
//! in, events, statistics and the playback handle come out. Everything in it is bounded, so
//! a game thread that stops calling `frame` (a paused game) cannot make it grow, and the
//! network thread never waits on the game thread for anything but the lock itself.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::SyncSender;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use cc_session::{
    EventSlots, Footprint, LocalState, Outgoing, SessionState, SessionStats, SharedPlayback,
};
use cc_wire::PlayerFlags;

use crate::net::Input;

/// Events held for the game thread. The oldest is dropped beyond this.
pub const MAX_EVENTS: usize = 4096;
/// Outgoing messages held for the network thread.
pub const MAX_OUTGOING: usize = 512;

/// The shared record. See the module docs.
pub struct Mailbox {
    /// Lifecycle state as the game sees it.
    pub state: SessionState,
    /// `CC_ERR_*` of the failure that ended the session, 0 for none.
    pub error: i32,
    /// The local player's id, 0 until joined.
    pub local_id: u8,
    /// Counters from the session.
    pub stats: SessionStats,
    /// Whether the hub registration is alive (host).
    pub hub_ok: bool,
    /// Table sizes from the session, for diagnosis.
    pub footprint: Footprint,
    /// The session's playback, once a session exists.
    pub playback: Option<SharedPlayback>,
    /// Events dropped here because the game thread did not take them.
    pub events_dropped: u64,
    /// True once the network thread has ended.
    pub finished: bool,
    local: Option<LocalState>,
    outgoing: VecDeque<Outgoing>,
    events: VecDeque<EventSlots>,
    leave: bool,
}

/// The shared record plus the way to wake the network thread.
pub struct Shared {
    /// The session clock: every `Time` the session sees is the time since this instant.
    pub origin: Instant,
    inner: Mutex<Mailbox>,
    kicked: AtomicBool,
    wake: SyncSender<Input>,
}

impl Shared {
    pub(crate) fn new(origin: Instant, wake: SyncSender<Input>) -> Shared {
        Shared {
            origin,
            inner: Mutex::new(Mailbox {
                state: SessionState::Connecting,
                error: 0,
                local_id: 0,
                stats: SessionStats::default(),
                hub_ok: false,
                footprint: Footprint::default(),
                playback: None,
                events_dropped: 0,
                finished: false,
                local: None,
                outgoing: VecDeque::new(),
                events: VecDeque::new(),
                leave: false,
            }),
            kicked: AtomicBool::new(false),
            wake,
        }
    }

    /// Locks the record. A panic on the other thread does not poison it for good.
    pub fn lock(&self) -> MutexGuard<'_, Mailbox> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Time since the session clock started.
    pub fn now(&self) -> Duration {
        self.origin.elapsed()
    }

    /// Wakes the network thread unless a wake-up is already on its way.
    pub fn kick(&self) {
        if !self.kicked.swap(true, Ordering::AcqRel) {
            let _ = self.wake.try_send(Input::Kick);
        }
    }

    /// Called by the network thread before it reads the record, so a change made after
    /// that read wakes it again.
    pub(crate) fn clear_kick(&self) {
        self.kicked.store(false, Ordering::Release);
    }

    /// Game side: stores the newest local state. A teleport flag that the network thread
    /// has not collected yet is kept, so two quick commits cannot lose it.
    pub fn put_local(&self, mut state: LocalState) {
        {
            let mut m = self.lock();
            if let Some(old) = m.local {
                let tp = u32::from(PlayerFlags::TELEPORTED.bits());
                state.flags |= old.flags & tp;
            }
            m.local = Some(state);
        }
        self.kick();
    }

    /// Game side: queues an outgoing message. Returns false when the queue is full.
    pub fn put_outgoing(&self, msg: Outgoing) -> bool {
        {
            let mut m = self.lock();
            if m.outgoing.len() >= MAX_OUTGOING {
                return false;
            }
            m.outgoing.push_back(msg);
        }
        self.kick();
        true
    }

    /// Game side: asks the network thread to leave the session and end.
    pub fn request_leave(&self) {
        self.lock().leave = true;
        self.kick();
    }

    /// Game side: moves the queued events into `out`, which keeps at most `MAX_EVENTS`.
    pub fn take_events(&self, out: &mut VecDeque<EventSlots>) {
        let mut m = self.lock();
        out.extend(m.events.drain(..));
        while out.len() > MAX_EVENTS {
            out.pop_front();
            m.events_dropped += 1;
        }
    }
}

impl Mailbox {
    /// Network side: queues an event, dropping the oldest when the game is not taking them.
    pub fn push_event(&mut self, e: EventSlots) {
        if self.events.len() >= MAX_EVENTS {
            self.events.pop_front();
            self.events_dropped += 1;
        }
        self.events.push_back(e);
    }

    /// Network side: the local state, if it changed since the last call.
    pub fn take_local(&mut self) -> Option<LocalState> {
        self.local.take()
    }

    /// Network side: every queued outgoing message.
    pub fn take_outgoing(&mut self) -> Vec<Outgoing> {
        self.outgoing.drain(..).collect()
    }

    /// Network side: whether the game asked to leave.
    pub fn leave_requested(&self) -> bool {
        self.leave
    }

    /// Events waiting to be taken.
    pub fn queued_events(&self) -> usize {
        self.events.len()
    }

    /// Outgoing messages waiting to be taken.
    pub fn queued_outgoing(&self) -> usize {
        self.outgoing.len()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::sync_channel;

    use super::*;

    fn shared() -> (Shared, std::sync::mpsc::Receiver<Input>) {
        let (tx, rx) = sync_channel(8);
        (Shared::new(Instant::now(), tx), rx)
    }

    fn event(n: u32) -> EventSlots {
        EventSlots {
            code: 4,
            u32s: [n, 0, 0, 0],
            ..EventSlots::default()
        }
    }

    #[test]
    fn events_are_bounded_and_the_oldest_go_first() {
        let (s, _rx) = shared();
        for n in 0..(MAX_EVENTS as u32 * 3) {
            s.lock().push_event(event(n));
        }
        assert_eq!(s.lock().queued_events(), MAX_EVENTS);
        assert_eq!(s.lock().events_dropped, 2 * MAX_EVENTS as u64);
        let mut out = VecDeque::new();
        s.take_events(&mut out);
        assert_eq!(out.len(), MAX_EVENTS);
        assert_eq!(out.front().map(|e| e.u32s[0]), Some(2 * MAX_EVENTS as u32));
        // The caller's own queue is bounded too when it keeps not draining.
        for n in 0..MAX_EVENTS as u32 {
            s.lock().push_event(event(n));
        }
        s.take_events(&mut out);
        assert_eq!(out.len(), MAX_EVENTS);
        assert_eq!(s.lock().queued_events(), 0);
    }

    #[test]
    fn outgoing_messages_are_bounded() {
        let (s, _rx) = shared();
        let msg = Outgoing::Chat {
            text: "x".to_owned(),
        };
        for _ in 0..MAX_OUTGOING {
            assert!(s.put_outgoing(msg.clone()));
        }
        assert!(!s.put_outgoing(msg));
        assert_eq!(s.lock().take_outgoing().len(), MAX_OUTGOING);
    }

    #[test]
    fn a_teleport_flag_survives_a_second_commit_and_wake_ups_are_deduplicated() {
        let (s, rx) = shared();
        let tp = u32::from(PlayerFlags::TELEPORTED.bits());
        let mut first = LocalState::default();
        first.flags |= tp;
        s.put_local(first);
        s.put_local(LocalState::default());
        s.put_local(LocalState::default());
        let got = s.lock().take_local().unwrap();
        assert_eq!(got.flags & tp, tp);
        assert!(s.lock().take_local().is_none());
        // Three commits made one wake-up.
        assert!(matches!(rx.try_recv(), Ok(Input::Kick)));
        assert!(rx.try_recv().is_err());
        // Once the thread has looked, the next change wakes it again.
        s.clear_kick();
        s.put_local(LocalState::default());
        assert!(matches!(rx.try_recv(), Ok(Input::Kick)));
    }
}

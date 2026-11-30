//! Per-channel reliable ordered delivery: the sending queue and the reordering buffer.

use std::collections::VecDeque;

use crate::RELIABLE_WINDOW;

struct OutMsg {
    data: Vec<u8>,
    acked: bool,
    /// Unacknowledged packets that carry this message.
    inflight: u16,
    /// Whether the message is waiting in the `ready` queue.
    queued: bool,
}

/// Messages of one channel from the oldest unacknowledged one onward.
pub(crate) struct SendChannel {
    /// Sequence number of `msgs[0]`.
    base: u16,
    msgs: VecDeque<OutMsg>,
    /// Sequence numbers that should go into the next packet, oldest first.
    ready: VecDeque<u16>,
    /// Messages at the front that were already offered to `ready` once.
    scheduled: usize,
    bytes: usize,
}

impl SendChannel {
    pub(crate) fn new() -> Self {
        SendChannel {
            base: 0,
            msgs: VecDeque::new(),
            ready: VecDeque::new(),
            scheduled: 0,
            bytes: 0,
        }
    }

    /// Messages held, acknowledged or not, until the oldest ones are acknowledged.
    pub(crate) fn len(&self) -> usize {
        self.msgs.len()
    }

    /// Payload bytes of those messages.
    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }

    fn index(&self, seq: u16) -> Option<usize> {
        let d = usize::from(seq.wrapping_sub(self.base));
        (d < self.msgs.len()).then_some(d)
    }

    /// Offers every message inside the in-flight window that was not offered yet.
    fn refill(&mut self) {
        let limit = self.msgs.len().min(RELIABLE_WINDOW);
        while self.scheduled < limit {
            let seq = self.base.wrapping_add(self.scheduled as u16);
            if let Some(m) = self.msgs.get_mut(self.scheduled) {
                if !m.acked && m.inflight == 0 && !m.queued {
                    m.queued = true;
                    self.ready.push_back(seq);
                }
            }
            self.scheduled += 1;
        }
    }

    /// Queues a message; it gets the next sequence number.
    pub(crate) fn push(&mut self, data: Vec<u8>) {
        self.bytes += data.len();
        self.msgs.push_back(OutMsg {
            data,
            acked: false,
            inflight: 0,
            queued: false,
        });
        self.refill();
    }

    /// The next message that needs to go out, with its payload length, dropping queue
    /// entries that were acknowledged in the meantime.
    pub(crate) fn peek_ready(&mut self) -> Option<(u16, usize)> {
        loop {
            let seq = *self.ready.front()?;
            let idx = self.index(seq);
            let msg = idx.and_then(|i| self.msgs.get_mut(i));
            match msg {
                Some(m) if !m.acked && m.inflight == 0 => return Some((seq, m.data.len())),
                Some(m) => {
                    m.queued = false;
                    self.ready.pop_front();
                }
                None => {
                    self.ready.pop_front();
                }
            }
        }
    }

    /// Takes the message `peek_ready` returned and counts it as in flight once.
    pub(crate) fn take_ready(&mut self) -> Option<(u16, &[u8])> {
        let (seq, _) = self.peek_ready()?;
        self.ready.pop_front();
        let idx = self.index(seq)?;
        let m = self.msgs.get_mut(idx)?;
        m.queued = false;
        m.inflight = m.inflight.saturating_add(1);
        Some((seq, &m.data))
    }

    /// Counts one more packet that carries `seq` (the same frame sent on another path).
    pub(crate) fn add_copy(&mut self, seq: u16) {
        if let Some(m) = self.index(seq).and_then(|i| self.msgs.get_mut(i)) {
            m.inflight = m.inflight.saturating_add(1);
        }
    }

    /// A packet carrying `seq` was acknowledged.
    pub(crate) fn acked(&mut self, seq: u16) {
        if let Some(m) = self.index(seq).and_then(|i| self.msgs.get_mut(i)) {
            m.acked = true;
            m.inflight = m.inflight.saturating_sub(1);
        }
        while self.msgs.front().is_some_and(|m| m.acked) {
            if let Some(m) = self.msgs.pop_front() {
                self.bytes = self.bytes.saturating_sub(m.data.len());
            }
            self.base = self.base.wrapping_add(1);
            self.scheduled = self.scheduled.saturating_sub(1);
        }
        self.refill();
    }

    /// A packet carrying `seq` was declared lost; the message is queued again unless
    /// another copy of it is still in flight.
    pub(crate) fn lost(&mut self, seq: u16) {
        let Some(idx) = self.index(seq) else { return };
        let Some(m) = self.msgs.get_mut(idx) else {
            return;
        };
        m.inflight = m.inflight.saturating_sub(1);
        if m.inflight == 0 && !m.acked && !m.queued && idx < self.scheduled {
            m.queued = true;
            self.ready.push_back(seq);
        }
    }

    /// Whether anything is waiting to be sent.
    pub(crate) fn has_ready(&mut self) -> bool {
        self.peek_ready().is_some()
    }

    /// Cheap check that may report stale entries; for timer calculations.
    pub(crate) fn has_ready_hint(&self) -> bool {
        !self.ready.is_empty()
    }
}

/// What became of a received reliable message.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Received {
    /// It was next in order and was delivered, together with any messages it unblocked.
    Delivered,
    /// It is ahead of the next expected one and is held back.
    Buffered,
    /// Already delivered or already held.
    Duplicate,
    /// Further ahead than any correct sender goes.
    OutOfWindow,
}

/// Reordering buffer of one channel.
pub(crate) struct RecvChannel {
    next: u16,
    slots: Vec<Option<Vec<u8>>>,
}

impl RecvChannel {
    pub(crate) fn new() -> Self {
        RecvChannel {
            next: 0,
            slots: Vec::new(),
        }
    }

    /// Accepts message `seq`, calling `deliver` for each message that can now be handed
    /// to the application, in order.
    pub(crate) fn receive(
        &mut self,
        seq: u16,
        data: &[u8],
        deliver: &mut dyn FnMut(Vec<u8>),
    ) -> Received {
        let d = seq.wrapping_sub(self.next);
        if d >= 0x8000 {
            return Received::Duplicate;
        }
        if usize::from(d) >= RELIABLE_WINDOW {
            return Received::OutOfWindow;
        }
        if self.slots.is_empty() {
            self.slots.resize_with(RELIABLE_WINDOW, || None);
        }
        let idx = usize::from(seq) % RELIABLE_WINDOW;
        let Some(slot) = self.slots.get_mut(idx) else {
            return Received::OutOfWindow;
        };
        if slot.is_some() {
            return Received::Duplicate;
        }
        if d != 0 {
            *slot = Some(data.to_vec());
            return Received::Buffered;
        }
        deliver(data.to_vec());
        self.next = self.next.wrapping_add(1);
        loop {
            let idx = usize::from(self.next) % RELIABLE_WINDOW;
            match self.slots.get_mut(idx).and_then(Option::take) {
                Some(m) => {
                    deliver(m);
                    self.next = self.next.wrapping_add(1);
                }
                None => break,
            }
        }
        Received::Delivered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recv(ch: &mut RecvChannel, seq: u16) -> (Received, Vec<Vec<u8>>) {
        let mut got = Vec::new();
        let r = ch.receive(seq, &seq.to_le_bytes(), &mut |m| got.push(m));
        (r, got)
    }

    #[test]
    fn in_order_and_reordered_delivery() {
        let mut ch = RecvChannel::new();
        assert_eq!(recv(&mut ch, 1), (Received::Buffered, vec![]));
        assert_eq!(recv(&mut ch, 2), (Received::Buffered, vec![]));
        assert_eq!(recv(&mut ch, 1).0, Received::Duplicate);
        let (r, got) = recv(&mut ch, 0);
        assert_eq!(r, Received::Delivered);
        assert_eq!(
            got,
            vec![
                0u16.to_le_bytes().to_vec(),
                1u16.to_le_bytes().to_vec(),
                2u16.to_le_bytes().to_vec()
            ]
        );
        assert_eq!(recv(&mut ch, 1).0, Received::Duplicate);
        assert_eq!(recv(&mut ch, 3).0, Received::Delivered);
    }

    #[test]
    fn window_limits() {
        let mut ch = RecvChannel::new();
        assert_eq!(recv(&mut ch, 511).0, Received::Buffered);
        assert_eq!(recv(&mut ch, 512).0, Received::OutOfWindow);
        assert_eq!(recv(&mut ch, 20_000).0, Received::OutOfWindow);
        assert_eq!(recv(&mut ch, 40_000).0, Received::Duplicate);
        assert_eq!(recv(&mut ch, 65_535).0, Received::Duplicate);
    }

    #[test]
    fn sequence_numbers_wrap() {
        let mut tx = SendChannel::new();
        let mut rx = RecvChannel::new();
        let mut delivered = 0usize;
        for round in 0..70_000usize {
            tx.push(vec![round as u8]);
            let (seq, _) = tx.take_ready().map(|(s, d)| (s, d.len())).unwrap();
            assert_eq!(usize::from(seq), round % 65_536);
            rx.receive(seq, &[0], &mut |_| delivered += 1);
            tx.acked(seq);
        }
        assert_eq!(delivered, 70_000);
        assert_eq!(tx.len(), 0);
        assert_eq!(tx.bytes(), 0);
    }

    #[test]
    fn window_gates_sending_and_acks_open_it() {
        let mut tx = SendChannel::new();
        for i in 0..600u32 {
            tx.push(i.to_le_bytes().to_vec());
        }
        let mut sent = Vec::new();
        while let Some((seq, _)) = tx.take_ready() {
            sent.push(seq);
        }
        assert_eq!(sent.len(), RELIABLE_WINDOW);
        // acknowledging a message that is not the oldest does not move the window
        tx.acked(5);
        assert!(!tx.has_ready());
        for seq in 0..5u16 {
            tx.acked(seq);
        }
        // oldest six are gone, so six more may go out
        let mut more = 0;
        while tx.take_ready().is_some() {
            more += 1;
        }
        assert_eq!(more, 6);
    }

    #[test]
    fn loss_requeues_once_and_copies_are_counted() {
        let mut tx = SendChannel::new();
        tx.push(b"a".to_vec());
        let (seq, _) = tx.take_ready().unwrap();
        tx.add_copy(seq);
        tx.lost(seq);
        assert!(!tx.has_ready(), "a copy is still in flight");
        tx.lost(seq);
        assert!(tx.has_ready());
        tx.lost(seq);
        let (s, _) = tx.take_ready().unwrap();
        assert_eq!(s, seq);
        assert!(tx.take_ready().is_none());
        tx.acked(seq);
        assert_eq!(tx.len(), 0);
    }

    #[test]
    fn ack_after_requeue_skips_stale_entry() {
        let mut tx = SendChannel::new();
        tx.push(b"a".to_vec());
        let (seq, _) = tx.take_ready().unwrap();
        tx.lost(seq);
        tx.acked(seq);
        assert!(tx.take_ready().is_none());
    }
}

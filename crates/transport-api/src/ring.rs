use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

/// Read result from a ring buffer consumer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadResult<T> {
    /// Read next available item in FIFO order.
    Ok(Arc<T>),
    /// Consumer lagged behind producer capacity. Some frames were dropped,
    /// and consumer cursor was resynchronized to the oldest retained item.
    Lagged { dropped: u64, item: Arc<T> },
    /// No new items available since last read.
    Empty,
}

/// An item with its sequence number: a slot whose number is not the one wanted holds another event.
type Slot<T> = RwLock<Option<(u64, Arc<T>)>>;

/// Thread-safe, bounded, zero-copy event ring buffer.
///
/// Designed for low-latency simulation telemetry egress:
/// - Producer writes items monotonically without blocking or stalling the simulation tick.
/// - Multiple independent consumers track their own read cursors.
/// - Overrun detection: If a consumer falls behind buffer capacity, it detects
///   the exact dropped sequence gap and resynchronizes cleanly.
pub struct EventRingBuffer<T> {
    capacity: usize,
    head: AtomicU64,
    slots: Vec<Slot<T>>,
}

impl<T> EventRingBuffer<T> {
    /// Create a new ring buffer with the specified fixed capacity.
    pub fn new(capacity: usize) -> Self {
        assert!(capacity > 0, "Capacity must be greater than zero");
        let mut slots = Vec::with_capacity(capacity);
        for _ in 0..capacity {
            slots.push(RwLock::new(None));
        }
        Self {
            capacity,
            head: AtomicU64::new(0),
            slots,
        }
    }

    /// Get the capacity of the ring buffer.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Monotonic sequence number of the next item to be published.
    pub fn head(&self) -> u64 {
        self.head.load(Ordering::Acquire)
    }

    /// Publish an item into the ring buffer.
    ///
    /// Stores the item as an `Arc<T>` in the current head slot and increments
    /// the monotonic sequence counter. Overwrites oldest slot when capacity is exceeded.
    pub fn push(&self, item: T) -> u64 {
        self.push_arc(Arc::new(item))
    }

    /// Publish an already wrapped `Arc<T>` directly to avoid re-allocations.
    pub fn push_arc(&self, item: Arc<T>) -> u64 {
        let seq = self.head.fetch_add(1, Ordering::SeqCst);
        let slot_idx = (seq as usize) % self.capacity;

        let mut slot = self.slots[slot_idx]
            .write()
            .unwrap_or_else(|e| e.into_inner());
        // A producer that was overtaken by a whole lap must not hide the newer event.
        if slot.as_ref().is_none_or(|(held, _)| *held < seq) {
            *slot = Some((seq, item));
        }

        seq
    }

    /// Create an independent consumer starting from sequence 0.
    pub fn consumer(self: &Arc<Self>) -> RingConsumer<T> {
        RingConsumer {
            buffer: Arc::clone(self),
            tail: 0,
        }
    }

    /// Create a consumer starting at the current head (only reads future items).
    pub fn consumer_from_now(self: &Arc<Self>) -> RingConsumer<T> {
        let head = self.head();
        RingConsumer {
            buffer: Arc::clone(self),
            tail: head,
        }
    }
}

/// An independent consumer cursor tracking reads against an `EventRingBuffer`.
pub struct RingConsumer<T> {
    buffer: Arc<EventRingBuffer<T>>,
    tail: u64,
}

impl<T> RingConsumer<T> {
    /// Current read cursor (sequence number).
    pub fn tail(&self) -> u64 {
        self.tail
    }

    /// Attempt to read the next item from the ring buffer.
    ///
    /// A producer takes its number before it writes the slot. Until it has written, the
    /// answer is `Empty` and the cursor stays, so the event is read by a later call.
    pub fn pop(&mut self) -> ReadResult<T> {
        loop {
            let head = self.buffer.head();
            if self.tail >= head {
                return ReadResult::Empty;
            }

            // The oldest event still retained, if the consumer fell behind the window
            let wanted = self.tail.max(head.saturating_sub(self.buffer.capacity as u64));
            let held = self.buffer.slots[(wanted as usize) % self.buffer.capacity]
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .clone();

            match held {
                Some((seq, item)) if seq == wanted => {
                    let dropped = wanted - self.tail;
                    self.tail = wanted + 1;
                    return if dropped > 0 {
                        ReadResult::Lagged { dropped, item }
                    } else {
                        ReadResult::Ok(item)
                    };
                }
                // Overwritten since `head` was read: look again from the new head
                Some((seq, _)) if seq > wanted => continue,
                _ => return ReadResult::Empty,
            }
        }
    }

    /// Drain all currently available items into a vector.
    pub fn drain_available(&mut self) -> (Vec<Arc<T>>, u64) {
        let mut items = Vec::new();
        let mut total_dropped = 0;

        loop {
            match self.pop() {
                ReadResult::Ok(item) => items.push(item),
                ReadResult::Lagged { dropped, item } => {
                    total_dropped += dropped;
                    items.push(item);
                }
                ReadResult::Empty => break,
            }
        }

        (items, total_dropped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A producer takes its number first and writes the slot after that.
    #[test]
    fn an_event_that_is_still_being_written_is_neither_skipped_nor_read_as_the_old_one() {
        let ring = Arc::new(EventRingBuffer::<u32>::new(1));
        let mut consumer = ring.consumer();

        ring.head.fetch_add(1, Ordering::SeqCst);
        assert!(matches!(consumer.pop(), ReadResult::Empty));
        assert_eq!(consumer.tail(), 0, "the event must stay readable");

        let ring = Arc::new(EventRingBuffer::<u32>::new(1));
        let mut consumer = ring.consumer();
        ring.push(7);
        assert!(matches!(consumer.pop(), ReadResult::Ok(item) if *item == 7));
        ring.head.fetch_add(1, Ordering::SeqCst);
        assert!(matches!(consumer.pop(), ReadResult::Empty), "the slot still holds the event before");
        assert_eq!(consumer.tail(), 1);
    }
}

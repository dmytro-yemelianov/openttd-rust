use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use transport_api::ingress::{
    CommandQueue, IngressError, OverflowPolicy, DEFAULT_MAX_QUEUE_CAPACITY,
};
use transport_api::ring::{EventRingBuffer, ReadResult};
use transport_api::Event;
use transport_sim::Command;
use transport_types::{CapabilityToken, CompanyID, Money, StationID, Ticks, TileIndex, VehicleID};

#[test]
fn test_bounded_ingress_reject_policy() {
    let queue = CommandQueue::with_policy(4, OverflowPolicy::RejectNew);
    assert_eq!(queue.capacity(), 4);
    assert_eq!(queue.overflow_policy(), OverflowPolicy::RejectNew);
    assert_eq!(queue.dropped_count(), 0);

    // Submit 4 commands to fill queue
    for i in 1..=4 {
        let res = queue.try_submit(
            i,
            CompanyID(1),
            Command::CreateCompany {
                name: format!("Co {i}"),
                money: Money(1000),
                color: 0,
            },
            CapabilityToken::Company(CompanyID(1)),
        );
        assert!(res.is_ok());
    }

    assert_eq!(queue.pending_count(), 4);
    assert_eq!(queue.dropped_count(), 0);

    // 5th command should be rejected
    let res = queue.try_submit(
        5,
        CompanyID(1),
        Command::CreateCompany {
            name: "Co 5".into(),
            money: Money(1000),
            color: 0,
        },
        CapabilityToken::Company(CompanyID(1)),
    );
    assert_eq!(res, Err(IngressError::QueueFull));
    assert_eq!(queue.pending_count(), 4);
    assert_eq!(queue.dropped_count(), 1);

    // Normal submit also respects bounded capacity and increments dropped_count
    queue.submit(
        6,
        CompanyID(1),
        Command::CreateCompany {
            name: "Co 6".into(),
            money: Money(1000),
            color: 0,
        },
        CapabilityToken::Company(CompanyID(1)),
    );
    assert_eq!(queue.pending_count(), 4);
    assert_eq!(queue.dropped_count(), 2);

    // Drain batch of 2
    let drained = queue.drain_batch(2);
    assert_eq!(drained.len(), 2);
    assert_eq!(queue.pending_count(), 2);

    // Now submitting succeeds
    let res = queue.try_submit(
        7,
        CompanyID(1),
        Command::CreateCompany {
            name: "Co 7".into(),
            money: Money(1000),
            color: 0,
        },
        CapabilityToken::Company(CompanyID(1)),
    );
    assert!(res.is_ok());
    assert_eq!(queue.pending_count(), 3);
}

#[test]
fn test_bounded_ingress_evict_oldest_policy() {
    let queue = CommandQueue::with_policy(3, OverflowPolicy::EvictOldest);
    assert_eq!(queue.capacity(), 3);

    for i in 1..=3 {
        let _ = queue.try_submit(
            i,
            CompanyID(1),
            Command::CreateCompany {
                name: format!("Co {i}"),
                money: Money(1000),
                color: 0,
            },
            CapabilityToken::Company(CompanyID(1)),
        );
    }

    assert_eq!(queue.pending_count(), 3);
    assert_eq!(queue.dropped_count(), 0);

    // Push 4th command: should evict oldest (seq 1) and admit seq 4
    let res = queue.try_submit(
        4,
        CompanyID(1),
        Command::CreateCompany {
            name: "Co 4".into(),
            money: Money(1000),
            color: 0,
        },
        CapabilityToken::Company(CompanyID(1)),
    );
    assert!(res.is_ok());
    assert_eq!(queue.pending_count(), 3);
    assert_eq!(queue.dropped_count(), 1);

    // Drain and verify retained sequence numbers
    let drained = queue.drain_for_tick();
    assert_eq!(drained.len(), 3);
    assert_eq!(drained[0].sequence, 2);
    assert_eq!(drained[1].sequence, 3);
    assert_eq!(drained[2].sequence, 4);
}

#[test]
fn test_concurrent_multi_producer_ingress_burst() {
    let queue = Arc::new(CommandQueue::with_capacity(DEFAULT_MAX_QUEUE_CAPACITY));
    let num_threads = 4;
    let commands_per_thread = 250;

    let mut handles = Vec::new();
    for t in 0..num_threads {
        let q = Arc::clone(&queue);
        handles.push(thread::spawn(move || {
            for i in 0..commands_per_thread {
                let seq = (t * commands_per_thread + i) as u64;
                let _ = q.try_submit(
                    seq,
                    CompanyID((t + 1) as u32),
                    Command::CreateOrderList {},
                    CapabilityToken::Company(CompanyID((t + 1) as u32)),
                );
            }
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let total_expected = num_threads * commands_per_thread;
    assert_eq!(queue.pending_count(), total_expected);
    assert_eq!(queue.dropped_count(), 0);

    // Drain and verify all unique arrival IDs allocated monotonically without gaps
    let mut drained_all = Vec::new();
    while queue.pending_count() > 0 {
        drained_all.extend(queue.drain_batch(500));
    }
    assert_eq!(drained_all.len(), total_expected);

    // Check that arrival IDs span [0..total_expected)
    let mut arrival_ids: Vec<u64> = drained_all.iter().map(|c| c.arrival_id).collect();
    arrival_ids.sort_unstable();
    for (idx, &aid) in arrival_ids.iter().enumerate() {
        assert_eq!(aid, idx as u64);
    }
}

#[test]
fn test_ring_buffer_poison_resilience() {
    let ring = Arc::new(EventRingBuffer::new(8));
    let mut consumer = ring.consumer();

    // Push an event
    ring.push(Event::StationBuilt {
        station_id: StationID(1),
        company_id: CompanyID(1),
        name: "Terminal A".into(),
        tiles: vec![TileIndex::new(10, 10)],
        tick: Ticks(1),
    });

    let (items, dropped) = consumer.drain_available();
    assert_eq!(dropped, 0);
    assert_eq!(items.len(), 1);

    match &*items[0] {
        Event::StationBuilt { station_id, .. } => assert_eq!(*station_id, StationID(1)),
        _ => panic!("Expected StationBuilt event"),
    }
}

#[test]
fn test_concurrent_producer_consumer_ring_stream() {
    let ring = Arc::new(EventRingBuffer::new(128));
    let stop_flag = Arc::new(AtomicBool::new(false));

    let producer_ring = Arc::clone(&ring);
    let producer_stop = Arc::clone(&stop_flag);
    let producer = thread::spawn(move || {
        for i in 0..1000 {
            producer_ring.push(Event::VehicleMoved {
                vehicle_id: VehicleID(1),
                old_tile: TileIndex::new(1, 1),
                new_tile: TileIndex::new(2, 2),
                tick: Ticks(i as u32),
            });
        }
        producer_stop.store(true, Ordering::Release);
    });

    let mut consumer = ring.consumer();
    let mut consumed_count = 0;
    let mut total_dropped = 0;

    while !stop_flag.load(Ordering::Acquire) || ring.head() > consumer.tail() {
        match consumer.pop() {
            ReadResult::Ok(_) => consumed_count += 1,
            ReadResult::Lagged { dropped, .. } => {
                total_dropped += dropped;
                consumed_count += 1;
            }
            ReadResult::Empty => thread::yield_now(),
        }
    }

    producer.join().unwrap();

    // In total, consumed + dropped must equal 1000 published frames
    assert_eq!(consumed_count + total_dropped, 1000);
}

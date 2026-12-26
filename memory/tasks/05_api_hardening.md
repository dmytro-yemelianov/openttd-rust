# Task 5: API Hardening & Wait-Free Ingress (`memory/tasks/05_api_hardening.md`)

## Status: COMPLETED

## Problem Description
- `transport-api` command ingress lacked bounded backpressure limits and configurable overflow drop policies.
- Queue arrival counter used `Mutex<u64>` contention rather than lock-free atomic sequencing.
- Mutex/RwLock poisoning resulted in unwrap/expect panics in the tick loop on client failures.
- Projection event stream omitted foundational lifecycle mutations (`CompanyCreated`, `StationBuilt`, `VehiclePurchased`).

## Objective & Scope
1. **Bounded Ingress & Backpressure**: Implement `DEFAULT_MAX_QUEUE_CAPACITY`, configurable `OverflowPolicy` (`RejectNew`, `EvictOldest`), and non-blocking `try_submit`.
2. **Wait-Free Arrival Counter**: Replace Mutex counter with `AtomicU64` lock-free sequencing.
3. **Resilient Error Handling**: Replace `expect` calls with graceful poison recovery (`unwrap_or_else`).
4. **Projection Event Stream**: Extend `Event` enum with world lifecycle variants and emit on command execution.
5. **Multi-Threaded Burst & Backpressure Verification**: Add tests for buffer overflow, eviction, and concurrent multi-producer ingress.

## Target Files
- [`crates/transport-api/src/ingress.rs`](crates/transport-api/src/ingress.rs)
- [`crates/transport-api/src/ring.rs`](crates/transport-api/src/ring.rs)
- [`crates/transport-api/src/driver.rs`](crates/transport-api/src/driver.rs)
- [`crates/transport-api/src/lib.rs`](crates/transport-api/src/lib.rs)
- [`crates/transport-api/tests/test_ingress_hardening.rs`](crates/transport-api/tests/test_ingress_hardening.rs)

## Acceptance Criteria & Tests
- Zero panics or expects in production ring buffer and ingress paths.
- Queue bounds enforce capacity limit and track dropped commands accurately.
- Multi-threaded ingress test passes cleanly under high concurrent load.
- Projection event stream faithfully emits all world lifecycle and egress events.

# Task 02_station_goods: Station GoodsEntry & Acceptance (`memory/tasks/02_station_goods.md`)

## Status: COMPLETED (Phase 2 - Step 1)

## Problem Description
- `Station` currently maintains an ad-hoc cargo list without per-cargo type `GoodsEntry`.
- Acceptance ratings and waiting cargo queues are not partitioned per cargo type.
- Stations accept arbitrary cargo without validation against industry/town catchment demands.

## Objective & Scope
1. **GoodsEntry Model**: Introduce `GoodsEntry` struct per cargo type containing:
   - `waiting_cargo`: `u32` (or list of discrete cargo packets)
   - `rating`: `u8` (0..=255 matching OpenTTD station rating)
   - `time_since_pickup`: `u16` ticks
   - `status`: bitflags for acceptance and service
2. **Deterministic Waiting Queues**: Maintain deterministic FIFO or priority queuing for waiting cargo packets.
3. **Acceptance Evaluation**: Implement catchment-aware acceptance checks for passenger, mail, and freight cargo.
4. **Decoupled Architecture**: Zero presentation/rendering imports in `transport-world` and `transport-sim`.

## Target Files
- [`crates/transport-world/src/station.rs`](crates/transport-world/src/station.rs)
- [`crates/transport-sim/src/economy.rs`](crates/transport-sim/src/economy.rs)

## Acceptance Criteria & Tests
- Regression test: Storing multiple cargo types at a single station maintains independent GoodsEntry counts.
- Regression test: Station rating decay over ticks without service adheres to OpenTTD rating formulas.
- Run: `python3 tools/ctx.py test --crate transport-world`

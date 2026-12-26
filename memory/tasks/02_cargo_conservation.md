# Task 02_cargo_conservation: CargoPacket Conservation & Split/Merge ([memory/tasks/02_cargo_conservation.md](memory/tasks/02_cargo_conservation.md))

## Status: COMPLETED (Phase 2 - Step 3)

## Problem Description
- Cargo loading and transfer between vehicles and stations lacked discrete `CargoPacket` tracking.
- Partial loading or unloading did not mathematically conserve origin distance, age, and payment value.
- Lacked zero-leakage invariant guarantees on partial transfers.

## Objective & Scope
1. **CargoPacket Model**:
   - `CargoPacket` with `count: u32`, `source_station: StationID`, `loaded_at_tick: Ticks`, `feeder_share: Money`.
2. **Strict Conservation Operations**:
   - `split(n: u32) -> Result<(CargoPacket, CargoPacket), CargoPacketError>` with exact integer feeder conservation ($F_1 + F_2 = F$).
   - `merge(other: CargoPacket)` combining packets with weighted average age and additive feeder values.
   - `CargoPacketQueue` FIFO queue with remainder preservation upon partial drains.
3. **Capacity Invariant Enforcement**:
   - Vehicle loading never exceeds vehicle capacity.
   - Station transfer strictly conserves `station_waiting_before + vehicle_cargo_before == station_waiting_after + vehicle_cargo_after`.

## Target Files
- [crates/transport-sim/src/cargo.rs](crates/transport-sim/src/cargo.rs)
- [crates/transport-sim/src/lib.rs](crates/transport-sim/src/lib.rs)
- [crates/transport-world/src/definitions.rs](crates/transport-world/src/definitions.rs)
- [crates/transport-sim/tests/test_cargo_conservation.rs](crates/transport-sim/tests/test_cargo_conservation.rs)

## Acceptance Criteria & Tests
- Unit and regression tests added and passing:
  - `test_cargo_packet_split_conservation`
  - `test_cargo_packet_merge_conservation`
  - `test_cargo_packet_queue_take_conservation`
  - `test_cargo_packet_exact_split_and_merge_invariants`
  - `test_cargo_packet_queue_partial_split_conservation`
  - `test_station_vehicle_transfer_cargo_conservation_and_capacity`
- All verification gates passed cleanly (109/109 tests, zero clippy warnings, 16/16 Lean proofs).

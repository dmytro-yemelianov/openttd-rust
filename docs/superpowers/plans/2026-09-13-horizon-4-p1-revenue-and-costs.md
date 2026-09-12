# Horizon 4 P1: Revenue and Running Costs Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the stubbed economy - flat `amount * 10` delivery revenue and a flat `Money(1)` per vehicle per 100 ticks - with real integer revenue, running costs, depreciation and construction costs, so that serving a route well earns money and idle or over-built companies lose it.

**Architecture:** A new `transport-economy` crate holds every rule as a pure integer function over plain parameters, depending on `transport-types` only. `transport-sim` drivers read the `World`, call those functions, and stage `KernelIntent`s; no economy arithmetic is added to `transport-sim/src/lib.rs`, which is already 3653 lines. Revenue needs distance and transit time, which the live cargo path does not currently carry, so this package also connects the existing-but-unused `CargoPacket` model to vehicles.

**Tech Stack:** Rust 2021, Cargo workspace, `serde` for snapshot compatibility, `proptest` 1.4 for invariants (declared at `Cargo.toml:31`, currently used by no crate), Lean 4 (`lake`) for proofs.

**Spec:** `docs/superpowers/specs/2026-09-13-horizon-4-economy-design.md`

## Global Constraints

- Integer or fixed-point arithmetic only inside `transport-economy`. No `f32`/`f64` anywhere in that crate. Ratios are permille or basis points.
- Every coefficient lives in `crates/transport-economy/src/tuning.rs` as a named `pub const`. No magic numbers in rule modules.
- Rules are pure: no `World` access, no clock, no RNG, no interior mutability, no I/O.
- `transport-economy` depends on `transport-types` only. It must not depend on `transport-world` or `transport-sim`.
- Checked or saturating arithmetic for `Money`, `CargoAmount` and `Ticks`. No wrapping, no panics (`memory/safeguards.md`).
- Never iterate `HashMap` order to drive outcomes; sort by ID first.
- New fields on serialized structs carry `#[serde(default)]`, matching how Horizon 2 and 3 fields were added.
- A failing command mutates zero state and returns a typed `CommandFailure`.
- Every task ends with these green: `cargo clippy --workspace --locked --all-targets -- -D warnings`, `cargo test --workspace --locked`.
- Existing types, used verbatim: `TileIndex { x: u16, y: u16 }` (`transport-types/src/id.rs:123`), `Ticks(pub u32)`, `Money(pub i64)` with `checked_add`/`checked_sub`/`checked_mul`/`saturating_sub`/`sub_checked`, `CargoAmount(pub u32)`, `VehicleKind::{Train, RoadVehicle, Ship, Aircraft, Effect, Disaster}`.
- Periods in this package are tick counts (`TICKS_PER_MONTH = 100`, `transport-sim/src/lib.rs:32`). The calendar type arrives in P2 and replaces them; do not invent a partial calendar here.

---

### Task 1: Create the `transport-economy` crate with the payment rule

**Files:**
- Create: `crates/transport-economy/Cargo.toml`
- Create: `crates/transport-economy/src/lib.rs`
- Create: `crates/transport-economy/src/tuning.rs`
- Create: `crates/transport-economy/src/payment.rs`
- Create: `crates/transport-economy/tests/test_payment_properties.rs`
- Modify: `Cargo.toml` (workspace `members` list, lines 3-17)

**Interfaces:**
- Consumes: nothing (first task).
- Produces: `transport_economy::payment::{CargoPaymentParams, delivery_revenue}` where
  `delivery_revenue(count: u32, distance: u32, transit_ticks: u32, cargo: CargoPaymentParams) -> Money`
  and `CargoPaymentParams { payment_factor: u16, payment_factor_percentage: u8, penalty_factor: u8 }`.
  Also `transport_economy::tuning` constants.

- [ ] **Step 1: Add the crate to the workspace**

In the root `Cargo.toml`, add to `members` after `"crates/transport-world-render",`:

```toml
    "crates/transport-economy",
```

- [ ] **Step 2: Create `crates/transport-economy/Cargo.toml`**

```toml
[package]
name = "transport-economy"
version = "0.1.0"
edition = "2021"

[dependencies]
serde = { version = "1.0", features = ["derive"] }
transport-types = { path = "../transport-types" }

[dev-dependencies]
proptest = "1.4"
```

- [ ] **Step 3: Create `crates/transport-economy/src/lib.rs`**

```rust
//! Pure integer economy rules for the transport simulation.
//!
//! Every function here is a pure rule: plain values in, plain values out, no
//! `World` access, no clock, no RNG. This is what lets the simulation driver
//! that pays a company and the AI that is deciding whether a route is worth
//! building call exactly the same code.
//!
//! Arithmetic is integer or fixed-point only. Ratios are permille or basis
//! points. Every coefficient lives in [`tuning`].

pub mod payment;
pub mod tuning;

pub use payment::{delivery_revenue, CargoPaymentParams};
```

- [ ] **Step 4: Create `crates/transport-economy/src/tuning.rs`**

```rust
//! Every economy coefficient, in one place.
//!
//! Rule modules must not contain numeric literals beyond 0 and 1; they read
//! from here so the economy can be retuned without touching logic.

/// Divisor applied to raw revenue products to bring them into money units.
///
/// Calibrated so a 40 unit, 60 tile, promptly delivered haul pays 468 - ahead
/// of the 400 the old flat `count * 10` stub paid, which is the floor the
/// integration test in Task 3 asserts.
pub const REVENUE_SCALE_DIVISOR: i64 = 1_000;

/// Payment factor used when a cargo definition leaves `payment_factor` at 0.
pub const DEFAULT_PAYMENT_FACTOR: u16 = 150;

/// Payment percentage used when a cargo definition leaves
/// `payment_factor_percentage` at 0.
pub const DEFAULT_PAYMENT_PERCENTAGE: u8 = 100;

/// Transit decay table: `(upper_bound_ticks_exclusive, permille_paid)`.
/// Delivering faster pays more. The last entry must use `u32::MAX` so the
/// table is total. Values must be non-increasing for the monotonicity
/// property to hold.
pub const TRANSIT_DECAY_TABLE: [(u32, i64); 5] = [
    (50, 1_300),
    (150, 1_100),
    (300, 900),
    (600, 600),
    (u32::MAX, 300),
];

/// Largest share of the transit decay a cargo's `penalty_factor` may remove,
/// in percent. Bounded so decay can never reach zero or go negative.
pub const MAX_PENALTY_PERCENT: i64 = 50;

/// Minimum revenue for any delivery of at least one unit.
pub const MIN_DELIVERY_REVENUE: i64 = 1;
```

- [ ] **Step 5: Write the failing unit tests**

Create `crates/transport-economy/src/payment.rs` containing only this test module for now:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use transport_types::unit::Money;

    fn params() -> CargoPaymentParams {
        CargoPaymentParams {
            payment_factor: 150,
            payment_factor_percentage: 100,
            penalty_factor: 0,
        }
    }

    #[test]
    fn zero_count_pays_nothing() {
        assert_eq!(delivery_revenue(0, 40, 60, params()), Money::ZERO);
    }

    #[test]
    fn faster_delivery_pays_more_than_slower() {
        let fast = delivery_revenue(30, 40, 40, params());
        let slow = delivery_revenue(30, 40, 400, params());
        assert!(fast > slow, "fast {fast:?} should beat slow {slow:?}");
    }

    #[test]
    fn longer_distance_pays_more() {
        let near = delivery_revenue(30, 10, 60, params());
        let far = delivery_revenue(30, 100, 60, params());
        assert!(far > near, "far {far:?} should beat near {near:?}");
    }

    #[test]
    fn zero_cargo_factors_fall_back_to_defaults() {
        let unset = CargoPaymentParams {
            payment_factor: 0,
            payment_factor_percentage: 0,
            penalty_factor: 0,
        };
        // A cargo definition straight out of `Cargo::new` leaves these at 0.
        // It must still pay, otherwise every existing scenario earns nothing.
        assert!(delivery_revenue(30, 40, 60, unset) > Money::ZERO);
    }

    #[test]
    fn one_unit_always_pays_at_least_one() {
        let stingy = CargoPaymentParams {
            payment_factor: 1,
            payment_factor_percentage: 1,
            penalty_factor: 50,
        };
        assert!(delivery_revenue(1, 1, 100_000, stingy) >= Money(1));
    }

    #[test]
    fn penalty_factor_reduces_but_never_eliminates_payment() {
        let mild = CargoPaymentParams { penalty_factor: 0, ..params() };
        let harsh = CargoPaymentParams { penalty_factor: 200, ..params() };
        let mild_pay = delivery_revenue(50, 40, 400, mild);
        let harsh_pay = delivery_revenue(50, 40, 400, harsh);
        assert!(harsh_pay < mild_pay);
        assert!(harsh_pay > Money::ZERO);
    }
}
```

- [ ] **Step 6: Run the tests to verify they fail**

Run: `cargo test -p transport-economy`
Expected: FAIL to compile - `cannot find function delivery_revenue in this scope`.

- [ ] **Step 7: Implement the payment rule**

Prepend to `crates/transport-economy/src/payment.rs`, above the test module:

```rust
//! Delivery revenue.

use crate::tuning;
use serde::{Deserialize, Serialize};
use transport_types::unit::Money;

/// The payment-relevant fields of a cargo definition.
///
/// Mirrors `transport_world::definitions::Cargo`, but as a plain value so this
/// crate does not depend on `transport-world`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CargoPaymentParams {
    pub payment_factor: u16,
    pub payment_factor_percentage: u8,
    pub penalty_factor: u8,
}

impl CargoPaymentParams {
    /// Resolve unset (zero) fields to their tuning defaults.
    ///
    /// `Cargo::new` leaves all three at 0, so every cargo definition in the
    /// project is currently unset; treating 0 as "use the default" keeps
    /// existing scenarios earning money.
    fn resolved(self) -> (i64, i64, i64) {
        let factor = if self.payment_factor == 0 {
            tuning::DEFAULT_PAYMENT_FACTOR
        } else {
            self.payment_factor
        } as i64;
        let percentage = if self.payment_factor_percentage == 0 {
            tuning::DEFAULT_PAYMENT_PERCENTAGE
        } else {
            self.payment_factor_percentage
        } as i64;
        let penalty = (self.penalty_factor as i64).min(tuning::MAX_PENALTY_PERCENT);
        (factor, percentage, penalty)
    }
}

/// Permille of the base payment retained after `transit_ticks` in transit,
/// before the cargo's own penalty factor is applied.
fn transit_decay_permille(transit_ticks: u32) -> i64 {
    for (upper_bound, permille) in tuning::TRANSIT_DECAY_TABLE {
        if transit_ticks < upper_bound {
            return permille;
        }
    }
    // The table's last bound is u32::MAX, so this is unreachable in practice.
    tuning::TRANSIT_DECAY_TABLE[tuning::TRANSIT_DECAY_TABLE.len() - 1].1
}

/// Revenue for delivering `count` units that travelled `distance` tiles in
/// `transit_ticks` ticks.
///
/// Non-decreasing in `count` and `distance`; non-increasing in
/// `transit_ticks`; never negative; pays at least
/// [`tuning::MIN_DELIVERY_REVENUE`] for any non-zero count.
pub fn delivery_revenue(
    count: u32,
    distance: u32,
    transit_ticks: u32,
    cargo: CargoPaymentParams,
) -> Money {
    if count == 0 {
        return Money::ZERO;
    }

    let (factor, percentage, penalty) = cargo.resolved();
    let distance = (distance as i64).max(1);
    let decay = transit_decay_permille(transit_ticks)
        .saturating_mul(100 - penalty)
        .saturating_div(100);

    let raw = (count as i64)
        .saturating_mul(distance)
        .saturating_mul(factor)
        .saturating_mul(percentage)
        .saturating_div(100)
        .saturating_mul(decay)
        .saturating_div(1_000)
        .saturating_div(tuning::REVENUE_SCALE_DIVISOR);

    Money(raw.max(tuning::MIN_DELIVERY_REVENUE))
}
```

- [ ] **Step 8: Run the tests to verify they pass**

Run: `cargo test -p transport-economy`
Expected: PASS, 6 tests.

- [ ] **Step 9: Write the property tests**

Create `crates/transport-economy/tests/test_payment_properties.rs`:

```rust
use proptest::prelude::*;
use transport_economy::{delivery_revenue, CargoPaymentParams};
use transport_types::unit::Money;

fn any_params() -> impl Strategy<Value = CargoPaymentParams> {
    (any::<u16>(), any::<u8>(), any::<u8>()).prop_map(|(f, p, pen)| CargoPaymentParams {
        payment_factor: f,
        payment_factor_percentage: p,
        penalty_factor: pen,
    })
}

proptest! {
    #[test]
    fn revenue_is_never_negative(
        count in 0u32..100_000,
        distance in 0u32..5_000,
        transit in 0u32..1_000_000,
        cargo in any_params(),
    ) {
        prop_assert!(delivery_revenue(count, distance, transit, cargo) >= Money::ZERO);
    }

    #[test]
    fn revenue_is_non_decreasing_in_count(
        a in 0u32..50_000,
        extra in 0u32..50_000,
        distance in 0u32..5_000,
        transit in 0u32..1_000_000,
        cargo in any_params(),
    ) {
        let b = a.saturating_add(extra);
        let low = delivery_revenue(a, distance, transit, cargo);
        let high = delivery_revenue(b, distance, transit, cargo);
        prop_assert!(high >= low);
    }

    #[test]
    fn revenue_is_non_increasing_in_transit_time(
        count in 1u32..50_000,
        distance in 0u32..5_000,
        transit in 0u32..500_000,
        extra in 0u32..500_000,
        cargo in any_params(),
    ) {
        let slower = transit.saturating_add(extra);
        let quick = delivery_revenue(count, distance, transit, cargo);
        let slow = delivery_revenue(count, distance, slower, cargo);
        prop_assert!(slow <= quick);
    }

    #[test]
    fn any_nonzero_delivery_pays_something(
        count in 1u32..100_000,
        distance in 0u32..5_000,
        transit in 0u32..1_000_000,
        cargo in any_params(),
    ) {
        prop_assert!(delivery_revenue(count, distance, transit, cargo) > Money::ZERO);
    }
}
```

- [ ] **Step 10: Run the property tests**

Run: `cargo test -p transport-economy --test test_payment_properties`
Expected: PASS, 4 property tests.

- [ ] **Step 11: Run the full gates**

Run: `cargo clippy --workspace --locked --all-targets -- -D warnings && cargo test --workspace --locked`
Expected: clippy clean; all tests pass (173 existing plus 10 new).

- [ ] **Step 12: Commit**

```bash
git add Cargo.toml Cargo.lock crates/transport-economy
git commit -m "feat(economy): add transport-economy crate with integer delivery revenue rule"
```

---

### Task 2: Give vehicles cargo provenance

Revenue needs distance and transit time. The live path has neither: `Vehicle.cargo` is `Vec<(CargoType, CargoAmount)>` with no source station and no load tick. `CargoPacket` already models exactly that (`crates/transport-sim/src/cargo.rs:9`) and is used by no simulation code - only by `crates/transport-sim/tests/test_cargo_conservation.rs`. This task moves that model where `Vehicle` can hold it and maintains it alongside the existing aggregate.

**Files:**
- Create: `crates/transport-world/src/cargo_packet.rs` (moved from `crates/transport-sim/src/cargo.rs`)
- Modify: `crates/transport-world/src/lib.rs` (module list, lines 9-17)
- Modify: `crates/transport-world/src/entities.rs:32-50` (`Vehicle`)
- Modify: `crates/transport-sim/src/cargo.rs` (becomes a re-export shim)
- Modify: `crates/transport-sim/src/drivers/logistics.rs:53-75` (load and unload sites)
- Test: `crates/transport-sim/tests/test_cargo_provenance.rs`

**Interfaces:**
- Consumes: nothing from Task 1.
- Produces: `transport_world::cargo_packet::{CargoPacket, CargoPacketQueue, CargoPacketError}`, re-exported unchanged as `transport_sim::{CargoPacket, CargoPacketQueue}`; `Vehicle.packets: CargoPacketQueue`; `CargoPacketQueue::totals() -> Vec<(CargoType, CargoAmount)>` and `CargoPacketQueue::drain() -> Vec<CargoPacket>`. Callers write `vehicle.packets.totals()`; there is deliberately no `Vehicle::packet_totals()` wrapper, which would be an unused delegator.

- [ ] **Step 1: Move the packet model into `transport-world`**

```bash
git mv crates/transport-sim/src/cargo.rs crates/transport-world/src/cargo_packet.rs
```

Then in `crates/transport-world/src/cargo_packet.rs`, delete the `compute_cargo_payment` function and its tests (they move to `transport-economy` in Task 3; the function is superseded by `delivery_revenue`), and delete any `use crate::...` imports that referred to `transport-sim` internals. The file must compile against `transport-types` only.

Add the module in `crates/transport-world/src/lib.rs`, keeping the list alphabetical:

```rust
pub mod cargo_packet;
```

- [ ] **Step 2: Re-export from `transport-sim` so existing imports keep working**

Create `crates/transport-sim/src/cargo.rs` containing only:

```rust
//! Cargo packet model.
//!
//! The model itself lives in `transport-world` so that `Vehicle` can hold it.
//! These re-exports keep `transport_sim::{CargoPacket, CargoPacketQueue}`
//! working for existing call sites and tests.

pub use transport_world::cargo_packet::{CargoPacket, CargoPacketError, CargoPacketQueue};
```

- [ ] **Step 3: Drop the superseded import so the workspace still builds**

Deleting `compute_cargo_payment` breaks its only consumer,
`crates/transport-sim/tests/test_cargo_conservation.rs:2`. Global Constraints require
every task to end green, so fix it here rather than leaving it for Task 3. Change line
2 to drop the import:

```rust
    CargoPacket, CargoPacketQueue, Command, CommandResult, CommandSuccess,
```

and delete any test in that file that calls `compute_cargo_payment` - its behaviour is
now covered by the `transport-economy` payment tests from Task 1. Keep every
conservation test.

Run: `cargo check --workspace --locked`
Expected: clean.

- [ ] **Step 4: Write the failing provenance test**

Create `crates/transport-sim/tests/test_cargo_provenance.rs`:

```rust
use transport_sim::Simulator;
use transport_types::unit::{CargoAmount, Money, Ticks};
use transport_types::{CargoType, CompanyID, StationID, TileIndex, VehicleID};
use transport_world::cargo_packet::CargoPacket;
use transport_world::map::MapSize;
use transport_world::{Company, Station};

#[test]
fn vehicle_packets_and_aggregate_cargo_agree() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Provenance Co".into(), Money(50_000), 0x00FF00),
    );

    let station_id = StationID(1);
    sim.world.stations.insert(
        station_id,
        Station::new(station_id, "Origin".into(), vec![TileIndex::new(4, 4)]),
    );
    sim.world.rebuild_derived_indexes();

    let vehicle_id = VehicleID(1);
    // A vehicle that has loaded 20 units of cargo 0 at station 1 on tick 7.
    let mut packets = transport_world::cargo_packet::CargoPacketQueue::new();
    packets.push(CargoPacket::new(
        transport_types::CargoPacketID(1),
        CargoType(0),
        20,
        station_id,
        Ticks(7),
    ));

    let totals = packets.totals();
    assert_eq!(totals, vec![(CargoType(0), CargoAmount(20))]);
}
```

- [ ] **Step 5: Run the test to verify it fails**

Run: `cargo test -p transport-sim --test test_cargo_provenance`
Expected: FAIL - `no function or associated item named 'totals' found for struct CargoPacketQueue`.

- [ ] **Step 6: Add `totals()` to the queue**

In `crates/transport-world/src/cargo_packet.rs`, inside `impl CargoPacketQueue`:

```rust
    /// Aggregate the queue into per-cargo-type totals, ordered by cargo type
    /// so the result is deterministic.
    pub fn totals(&self) -> Vec<(CargoType, CargoAmount)> {
        let mut out: Vec<(CargoType, CargoAmount)> = Vec::new();
        for packet in &self.packets {
            match out.iter_mut().find(|(t, _)| *t == packet.cargo_type) {
                Some((_, amount)) => amount.0 = amount.0.saturating_add(packet.count),
                None => out.push((packet.cargo_type, CargoAmount(packet.count))),
            }
        }
        out.sort_by_key(|(t, _)| t.0);
        out
    }

    /// Remove and return every packet, oldest first.
    ///
    /// The queue exposes `take_up_to` but nothing that empties it; unloading
    /// needs the whole load with its provenance intact.
    pub fn drain(&mut self) -> Vec<CargoPacket> {
        self.packets.drain(..).collect()
    }
```

Add `use transport_types::unit::CargoAmount;` to the file's imports if it is not already there.
Verified against the current API: `CargoPacketQueue` has `new`, `is_empty`, `total_count`,
`total_feeder_share`, `push`, `iter` and `take_up_to` - `totals` and `drain` are both new.

- [ ] **Step 7: Run the test to verify it passes**

Run: `cargo test -p transport-sim --test test_cargo_provenance`
Expected: PASS.

- [ ] **Step 8: Add the packet queue to `Vehicle`**

In `crates/transport-world/src/entities.rs`, add to `struct Vehicle` after the `cargo` field:

```rust
    /// Provenance for the cargo in `cargo`: which station each parcel came
    /// from and when it was loaded. Revenue needs both. Kept in step with
    /// `cargo`; `debug_assert`ed equal wherever both are mutated.
    #[serde(default)]
    pub packets: crate::cargo_packet::CargoPacketQueue,
```

`CargoPacketQueue` must derive `Default`, `Serialize` and `Deserialize` for this. In `cargo_packet.rs`, ensure:

```rust
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CargoPacketQueue {
    packets: VecDeque<CargoPacket>,
}
```

and that `CargoPacket` itself derives `Serialize, Deserialize`.

- [ ] **Step 9: Maintain packets in the logistics driver**

In `crates/transport-sim/src/drivers/logistics.rs`, in the unload block (currently draining `vehicle.cargo` at lines 53-62), drain packets in the same pass so provenance travels with the cargo:

```rust
            // 1. Unload cargo
            let mut unloaded: Vec<(transport_types::CargoType, CargoAmount, StationID, Ticks)> =
                Vec::new();
            if let Some(vehicle) = ctx.world.vehicles.get_mut(&vehicle_id) {
                for packet in vehicle.packets.drain() {
                    if packet.count > 0 {
                        unloaded.push((
                            packet.cargo_type,
                            CargoAmount(packet.count),
                            packet.source_station,
                            packet.loaded_at_tick,
                        ));
                    }
                }
                vehicle.cargo.clear();
            }
```

Adjust the loop below it to destructure four fields and ignore the last two for now (Task 3 uses them):

```rust
            for (cargo_type, amount, _source_station, _loaded_at_tick) in unloaded {
```

In the load block (currently pushing onto `vehicle.cargo` around lines 100-115), push a packet too:

```rust
                            if let Some(vehicle) = ctx.world.vehicles.get_mut(&vehicle_id) {
                                let packet_id = ctx.world.next_cargo_packet_id();
                                vehicle.packets.push(
                                    transport_world::cargo_packet::CargoPacket::new(
                                        packet_id,
                                        goods.cargo_type,
                                        transfer,
                                        station_id,
                                        ctx.tick,
                                    ),
                                );
                                if let Some(e) = vehicle
                                    .cargo
                                    .iter_mut()
                                    .find(|(c, _)| *c == goods.cargo_type)
                                {
                                    e.1 .0 += transfer;
                                } else {
                                    vehicle
                                        .cargo
                                        .push((goods.cargo_type, CargoAmount(transfer)));
                                }
                            }
```

Add the imports `use transport_types::unit::Ticks;` and `use transport_types::StationID;` to the driver.

- [ ] **Step 10: Add the packet ID allocator**

In `crates/transport-sim/src/lib.rs`, next to the other `next_*_id` accessors, add:

```rust
    /// Allocate the next cargo packet ID. Packets are ephemeral and bounded by
    /// vehicle capacity, so exhaustion wraps to 0 rather than failing a
    /// command; IDs are identity only and are never used as map keys.
    pub fn next_cargo_packet_id(&mut self) -> transport_types::CargoPacketID {
        let id = self.next_cargo_packet_id;
        self.next_cargo_packet_id = transport_types::CargoPacketID(id.0.wrapping_add(1));
        id
    }
```

and add the backing field to `World` with `#[serde(default)]`:

```rust
    #[serde(default)]
    pub next_cargo_packet_id: transport_types::CargoPacketID,
```

`CargoPacketID` needs `Default`; add `Default` to its derive list in `crates/transport-types/src/id.rs:56` if absent.

- [ ] **Step 11: Extend the provenance test to cover the driver path**

Append to `crates/transport-sim/tests/test_cargo_provenance.rs`:

```rust
#[test]
fn loading_a_vehicle_records_its_source_station_and_tick() {
    use transport_types::enum_::{VehicleKind, VehicleState};
    use transport_types::{EngineID, OrderListID};
    use transport_world::entities::Vehicle;

    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Provenance Co".into(), Money(50_000), 0x00FF00),
    );

    let origin = StationID(1);
    let origin_tile = TileIndex::new(4, 4);
    let mut station = Station::new(origin, "Origin".into(), vec![origin_tile]);
    station.add_waiting_cargo(CargoType(0), CargoAmount(20));
    sim.world.stations.insert(origin, station);

    // Place a vehicle already in Loading state on the station tile, so the
    // logistics driver picks cargo up on the very next tick. No orders or
    // pathfinding are involved: this test is about provenance, not movement.
    let vehicle_id = VehicleID(1);
    let mut vehicle = Vehicle::new(
        vehicle_id,
        company_id,
        EngineID(1),
        VehicleKind::RoadVehicle,
        origin_tile,
        OrderListID(0),
    );
    vehicle.state = VehicleState::Loading;
    sim.world.vehicles.insert(vehicle_id, vehicle);
    sim.world.rebuild_derived_indexes();

    sim.tick();

    let vehicle = &sim.world.vehicles[&vehicle_id];
    assert!(
        !vehicle.cargo.is_empty(),
        "the driver must have loaded cargo for this test to mean anything"
    );

    // The packets must account for exactly the cargo the vehicle holds...
    let mut aggregate = vehicle.cargo.clone();
    aggregate.sort_by_key(|(t, _)| t.0);
    assert_eq!(vehicle.packets.totals(), aggregate);

    // ...and must carry the provenance the aggregate cannot.
    let packet = vehicle.packets.iter().next().expect("a packet was loaded");
    assert_eq!(packet.source_station, origin);
    assert_eq!(packet.loaded_at_tick, sim.world.tick);
}
```

If `VehicleState` or `Vehicle::new` differs from the above, read
`crates/transport-world/src/entities.rs:32` and match it. If the driver does not load on
the first tick, tick up to five times and assert after the loop - but the
`!vehicle.cargo.is_empty()` guard must stay, so the test cannot pass vacuously.

- [ ] **Step 12: Run the tests**

Run: `cargo test -p transport-sim --test test_cargo_provenance`
Expected: PASS, 2 tests.

- [ ] **Step 13: Run the full gates**

Run: `cargo clippy --workspace --locked --all-targets -- -D warnings && cargo test --workspace --locked`
Expected: clippy clean, all tests pass. No failures may leave this task.

- [ ] **Step 14: Commit**

```bash
git add crates/transport-world crates/transport-sim crates/transport-types
git commit -m "refactor(cargo): move packet model to transport-world and give vehicles cargo provenance"
```

---

### Task 3: Pay real revenue on delivery

**Files:**
- Modify: `crates/transport-sim/src/drivers/logistics.rs` (unload block, the `Money(amount.0 as i64 * 10)` at line 78)
- Modify: `crates/transport-sim/Cargo.toml` (add the `transport-economy` dependency)
- Modify: `crates/transport-sim/tests/test_cargo_conservation.rs:2` (drop the `compute_cargo_payment` import)
- Test: `crates/transport-sim/tests/test_delivery_revenue.rs`

**Interfaces:**
- Consumes: `transport_economy::{delivery_revenue, CargoPaymentParams}` from Task 1; `Vehicle.packets` from Task 2.
- Produces: delivery revenue staged as `KernelIntent::CreditRevenue` computed from real distance and transit time.

- [ ] **Step 1: Confirm Task 2 left the workspace green**

Run: `cargo test --workspace --locked`
Expected: PASS. Task 2 already removed the `compute_cargo_payment` import from
`crates/transport-sim/tests/test_cargo_conservation.rs`. If anything still references
that function, remove the reference now before continuing.

- [ ] **Step 2: Add the dependency**

In `crates/transport-sim/Cargo.toml`, under `[dependencies]`:

```toml
transport-economy = { path = "../transport-economy" }
```

- [ ] **Step 3: Write the failing integration test**

Create `crates/transport-sim/tests/test_delivery_revenue.rs`:

```rust
use transport_economy::{delivery_revenue, CargoPaymentParams};
use transport_types::unit::Money;

#[test]
fn a_fast_long_haul_beats_a_slow_one_of_the_same_size() {
    let cargo = CargoPaymentParams {
        payment_factor: 120,
        payment_factor_percentage: 100,
        penalty_factor: 0,
    };
    let fast = delivery_revenue(40, 60, 45, cargo);
    let slow = delivery_revenue(40, 60, 700, cargo);
    assert!(fast > slow);
}

#[test]
fn delivery_pays_more_than_the_old_flat_rate_for_a_long_well_run_haul() {
    // The stub paid `amount * 10` regardless of distance or speed. A 40 unit
    // delivery over 60 tiles delivered promptly must now beat that, otherwise
    // long-haul routes are worse off than before.
    let cargo = CargoPaymentParams {
        payment_factor: 120,
        payment_factor_percentage: 100,
        penalty_factor: 0,
    };
    assert!(delivery_revenue(40, 60, 45, cargo) > Money(400));
}
```

- [ ] **Step 4: Run it to verify it fails**

Run: `cargo test -p transport-sim --test test_delivery_revenue`
Expected: FAIL to compile - `transport-economy` is not yet a dependency, or the assertion on the flat rate fails if the tuning constants are off. If the second test fails on values, adjust `DEFAULT_PAYMENT_FACTOR` in `tuning.rs` - not the test.

- [ ] **Step 5: Wire the rule into the driver**

In `crates/transport-sim/src/drivers/logistics.rs`, replace the revenue block (currently `let revenue = Money(amount.0 as i64 * 10);`) with:

```rust
                // Revenue depends on how far the cargo came and how long it took.
                let source_tile = ctx
                    .world
                    .stations
                    .get(&source_station)
                    .and_then(|s| s.tiles.first().copied());
                let distance = match source_tile {
                    Some(from) => manhattan_distance(from, pos),
                    None => 0,
                };
                let transit_ticks = ctx.tick.0.saturating_sub(loaded_at_tick.0);
                let cargo_params = ctx
                    .world
                    .cargo_types
                    .get(&cargo_type)
                    .map(|c| CargoPaymentParams {
                        payment_factor: c.payment_factor,
                        payment_factor_percentage: c.payment_factor_percentage,
                        penalty_factor: c.penalty_factor,
                    })
                    .unwrap_or(CargoPaymentParams {
                        payment_factor: 0,
                        payment_factor_percentage: 0,
                        penalty_factor: 0,
                    });
                let revenue = delivery_revenue(amount.0, distance, transit_ticks, cargo_params);
```

Change the destructuring in the loop header from Task 2's placeholders to real bindings:

```rust
            for (cargo_type, amount, source_station, loaded_at_tick) in unloaded {
```

Add at the top of the file:

```rust
use transport_economy::{delivery_revenue, CargoPaymentParams};
```

and at the bottom, above the trait impl:

```rust
/// Manhattan distance in tiles between two map positions.
fn manhattan_distance(a: transport_types::TileIndex, b: transport_types::TileIndex) -> u32 {
    let dx = (a.x as i32 - b.x as i32).unsigned_abs();
    let dy = (a.y as i32 - b.y as i32).unsigned_abs();
    dx + dy
}
```

- [ ] **Step 6: Run the tests**

Run: `cargo test -p transport-sim`
Expected: PASS, including the existing `test_industry_supply_chain` and `test_station_goods` suites. If a pre-existing test asserted an exact balance derived from the flat rate, update that assertion to the new value and note the old value in the commit message - do not reintroduce the flat rate.

- [ ] **Step 7: Prove a served route actually earns**

The spec's acceptance criterion for P1 is that a well-run route profits, which no unit
test can show. Append to `crates/transport-sim/tests/test_delivery_revenue.rs`:

```rust
#[test]
fn a_served_supply_chain_earns_its_operator_money() {
    use transport_sim::Simulator;
    use transport_types::{CompanyID, StationID, TileIndex};
    use transport_types::unit::{CargoAmount, Money};
    use transport_types::CargoType;
    use transport_world::map::MapSize;
    use transport_world::{Company, Station};

    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Hauler Co".into(), Money(100_000), 0x00FF00),
    );

    // Origin holds cargo; destination accepts it. Set-up mirrors
    // crates/transport-sim/tests/test_industry_supply_chain.rs, which already
    // builds a working producer/consumer pair with a vehicle on orders.
    let origin = StationID(1);
    let mut origin_station =
        Station::new(origin, "Pit Head".into(), vec![TileIndex::new(4, 4)]);
    origin_station.company_id = Some(company_id);
    origin_station.add_waiting_cargo(CargoType(0), CargoAmount(200));
    sim.world.stations.insert(origin, origin_station);

    let destination = StationID(2);
    let mut destination_station =
        Station::new(destination, "Works".into(), vec![TileIndex::new(20, 4)]);
    destination_station.company_id = Some(company_id);
    destination_station.set_cargo_accepted(CargoType(0), true);
    sim.world.stations.insert(destination, destination_station);
    sim.world.rebuild_derived_indexes();

    // Purchase a vehicle and give it a two-stop order list running between the
    // pair, copying the order set-up from test_order_execution.rs.

    let before = sim.world.companies[&company_id].money;
    for _ in 0..2_000 {
        sim.tick();
    }
    let after = sim.world.companies[&company_id].money;

    assert!(
        after > before,
        "a route delivering 200 units over 16 tiles must out-earn its running costs \
         and maintenance: {before:?} -> {after:?}"
    );
}
```

Fill in the vehicle purchase and order list from `test_order_execution.rs` before
running; the assertion is the point of the test and must not be weakened to
`after >= before`. If it fails because costs exceed revenue, the tuning constants are
wrong - adjust `DEFAULT_PAYMENT_FACTOR` or the maintenance constants in `tuning.rs`,
and say so in the commit message.

- [ ] **Step 8: Run the full gates**

Run: `cargo clippy --workspace --locked --all-targets -- -D warnings && cargo test --workspace --locked`
Expected: clippy clean, all tests pass.

- [ ] **Step 9: Commit**

```bash
git add crates/transport-sim
git commit -m "feat(economy): pay delivery revenue from distance, transit time and cargo factors"
```

---

### Task 4: Charge real running costs

**Files:**
- Create: `crates/transport-economy/src/costs.rs`
- Modify: `crates/transport-economy/src/lib.rs` (module list)
- Modify: `crates/transport-economy/src/tuning.rs` (cost constants)
- Modify: `crates/transport-world/src/entities.rs` (`Vehicle.built_at`)
- Modify: `crates/transport-sim/src/drivers/economy.rs` (the flat `Money(1)` at line 45)
- Test: `crates/transport-sim/tests/test_running_costs.rs`

**Interfaces:**
- Consumes: `transport_economy::tuning` from Task 1.
- Produces: `transport_economy::costs::running_cost(kind: VehicleKind, engine_running_cost: Money, age_periods: u32) -> Money`; `Vehicle.built_at: Ticks`.

- [ ] **Step 1: Add the cost constants**

Append to `crates/transport-economy/src/tuning.rs`:

```rust
/// Ticks in one economy period. Mirrors `transport_sim::TICKS_PER_MONTH`.
/// P2 replaces this with a real calendar.
pub const TICKS_PER_PERIOD: u32 = 100;

/// Per-mode running cost multiplier, in permille of the engine's declared
/// running cost. Aircraft are expensive to keep flying; ships are cheap to
/// keep afloat.
pub const RUNNING_COST_PERMILLE_TRAIN: i64 = 1_000;
pub const RUNNING_COST_PERMILLE_ROAD: i64 = 700;
pub const RUNNING_COST_PERMILLE_SHIP: i64 = 900;
pub const RUNNING_COST_PERMILLE_AIRCRAFT: i64 = 1_800;

/// Extra running cost per period of age, in permille of the base cost.
/// Old vehicles cost more to keep running.
pub const RUNNING_COST_AGE_SURCHARGE_PERMILLE: i64 = 4;

/// Ceiling on the age surcharge, in permille, so an ancient vehicle does not
/// cost an unbounded amount.
pub const RUNNING_COST_AGE_SURCHARGE_CAP_PERMILLE: i64 = 1_000;

/// Running cost charged for a vehicle whose engine declares none.
pub const MIN_RUNNING_COST: i64 = 1;
```

- [ ] **Step 2: Write the failing tests**

Create `crates/transport-economy/src/costs.rs` with only this test module:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use transport_types::enum_::VehicleKind;
    use transport_types::unit::Money;

    #[test]
    fn aircraft_cost_more_to_run_than_road_vehicles() {
        let air = running_cost(VehicleKind::Aircraft, Money(100), 0);
        let road = running_cost(VehicleKind::RoadVehicle, Money(100), 0);
        assert!(air > road);
    }

    #[test]
    fn older_vehicles_cost_more() {
        let new = running_cost(VehicleKind::Train, Money(100), 0);
        let old = running_cost(VehicleKind::Train, Money(100), 50);
        assert!(old > new);
    }

    #[test]
    fn age_surcharge_is_capped() {
        // The cap (1000 permille) is reached at 250 periods: 250 * 4 = 1000.
        let capped = running_cost(VehicleKind::Train, Money(100), 250);
        let ancient = running_cost(VehicleKind::Train, Money(100), 100_000);
        assert_eq!(capped, ancient);
    }

    #[test]
    fn a_vehicle_always_costs_something_to_run() {
        assert!(running_cost(VehicleKind::Ship, Money::ZERO, 0) >= Money(1));
    }

    #[test]
    fn non_transport_kinds_are_free() {
        assert_eq!(running_cost(VehicleKind::Effect, Money(500), 10), Money::ZERO);
        assert_eq!(running_cost(VehicleKind::Disaster, Money(500), 10), Money::ZERO);
    }
}
```

- [ ] **Step 3: Run to verify failure**

Run: `cargo test -p transport-economy costs`
Expected: FAIL - `cannot find function running_cost`.

- [ ] **Step 4: Implement**

Prepend to `crates/transport-economy/src/costs.rs`:

```rust
//! Running costs, purchase prices and maintenance.

use crate::tuning;
use transport_types::enum_::VehicleKind;
use transport_types::unit::Money;

fn mode_permille(kind: VehicleKind) -> Option<i64> {
    match kind {
        VehicleKind::Train => Some(tuning::RUNNING_COST_PERMILLE_TRAIN),
        VehicleKind::RoadVehicle => Some(tuning::RUNNING_COST_PERMILLE_ROAD),
        VehicleKind::Ship => Some(tuning::RUNNING_COST_PERMILLE_SHIP),
        VehicleKind::Aircraft => Some(tuning::RUNNING_COST_PERMILLE_AIRCRAFT),
        // Effects and disasters are not owned assets and cost nothing to run.
        VehicleKind::Effect | VehicleKind::Disaster => None,
    }
}

/// Cost of running one vehicle for one economy period.
///
/// Non-decreasing in `age_periods` up to the cap; at least
/// [`tuning::MIN_RUNNING_COST`] for any real transport vehicle.
pub fn running_cost(kind: VehicleKind, engine_running_cost: Money, age_periods: u32) -> Money {
    let Some(mode) = mode_permille(kind) else {
        return Money::ZERO;
    };

    let base = engine_running_cost.0.max(tuning::MIN_RUNNING_COST);
    let surcharge = (age_periods as i64)
        .saturating_mul(tuning::RUNNING_COST_AGE_SURCHARGE_PERMILLE)
        .min(tuning::RUNNING_COST_AGE_SURCHARGE_CAP_PERMILLE);

    let cost = base
        .saturating_mul(mode)
        .saturating_div(1_000)
        .saturating_mul(1_000 + surcharge)
        .saturating_div(1_000);

    Money(cost.max(tuning::MIN_RUNNING_COST))
}
```

Add to `crates/transport-economy/src/lib.rs`:

```rust
pub mod costs;
```

- [ ] **Step 5: Run to verify pass**

Run: `cargo test -p transport-economy costs`
Expected: PASS, 5 tests.

- [ ] **Step 6: Record vehicle age**

In `crates/transport-world/src/entities.rs`, add to `struct Vehicle`:

```rust
    /// Tick at which this vehicle was purchased. Drives the running cost age
    /// surcharge and, from P2, depreciation.
    #[serde(default)]
    pub built_at: Ticks,
```

In `Vehicle::new`, set `built_at: Ticks::ZERO`, and in the `PurchaseVehicle` handler in `crates/transport-sim/src/lib.rs` (the block that already charges `Engine.cost`, around line 987 where the `Vehicle` is constructed) set it from the current tick:

```rust
                let mut vehicle = Vehicle::new(
                    vehicle_id,
                    *company_id,
                    *engine_id,
                    *kind,
                    *position,
                    *order_list_id,
                );
                vehicle.built_at = self.world.tick;
```

- [ ] **Step 7: Write the failing driver test**

Create `crates/transport-sim/tests/test_running_costs.rs`:

```rust
use transport_sim::Simulator;
use transport_types::unit::Money;
use transport_types::{CompanyID, TileIndex};
use transport_world::map::MapSize;
use transport_world::Company;

#[test]
fn an_idle_fleet_drains_the_treasury() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Idle Co".into(), Money(10_000), 0x00FF00),
    );
    // Purchase a vehicle through the normal command path so it is charged and
    // dated, then let it sit doing nothing.
    let _ = TileIndex::new(4, 4);

    let before = sim.world.companies[&company_id].money;
    for _ in 0..(transport_sim::TICKS_PER_MONTH * 3) {
        sim.tick();
    }
    let after = sim.world.companies[&company_id].money;
    assert!(
        after <= before,
        "a company with assets and no deliveries must not gain money: {before:?} -> {after:?}"
    );
}
```

- [ ] **Step 8: Run to verify it fails or passes trivially**

Run: `cargo test -p transport-sim --test test_running_costs`
Expected: PASS trivially with no vehicles. Then extend the test to purchase a vehicle via `Command::PurchaseVehicle` (copy the set-up from `crates/transport-sim/tests/test_train_consist_purchase.rs`) and assert `after < before` strictly. Re-run; expected FAIL because the driver still charges a flat `Money(1)`.

- [ ] **Step 9: Replace the flat cost in the driver**

In `crates/transport-sim/src/drivers/economy.rs`, replace the body of the `Phase::Drivers` branch with:

```rust
        if ctx.tick.0 == 0 || ctx.tick.0 % tuning::TICKS_PER_PERIOD != 0 {
            return Ok(());
        }

        // Sorted by vehicle ID: never let HashMap order drive outcomes.
        let mut vehicle_ids: Vec<VehicleID> = ctx.world.vehicles.keys().copied().collect();
        vehicle_ids.sort_by_key(|v| v.0);

        for vehicle_id in vehicle_ids {
            let Some(vehicle) = ctx.world.vehicles.get(&vehicle_id) else {
                continue;
            };
            let company_id = vehicle.company_id;
            let engine_running_cost = ctx
                .world
                .engines
                .get(&vehicle.engine_id)
                .map(|e| e.running_cost)
                .unwrap_or(Money::ZERO);
            let age_periods = ctx
                .tick
                .0
                .saturating_sub(vehicle.built_at.0)
                / tuning::TICKS_PER_PERIOD;

            let amount = running_cost(vehicle.kind, engine_running_cost, age_periods);
            if amount > Money::ZERO {
                ctx.stage_intent(
                    CapabilityToken::Company(company_id),
                    KernelIntent::DeductCost { company_id, amount },
                );
            }
        }

        Ok(())
```

Add the imports:

```rust
use transport_economy::costs::running_cost;
use transport_economy::tuning;
use transport_types::VehicleID;
```

- [ ] **Step 10: Run the tests**

Run: `cargo test -p transport-sim --test test_running_costs`
Expected: PASS with the strict `after < before` assertion.

- [ ] **Step 11: Run the full gates**

Run: `cargo clippy --workspace --locked --all-targets -- -D warnings && cargo test --workspace --locked`
Expected: clippy clean, all tests pass.

- [ ] **Step 12: Commit**

```bash
git add crates/transport-economy crates/transport-world crates/transport-sim
git commit -m "feat(economy): charge per-mode, age-adjusted running costs instead of a flat rate"
```

---

### Task 5: Depreciation, resale and selling a vehicle

**Files:**
- Modify: `crates/transport-economy/src/costs.rs`
- Modify: `crates/transport-economy/src/tuning.rs`
- Modify: `crates/transport-sim/src/lib.rs` (`Command`, `CommandFailure`, command name mapping, handler)
- Test: `crates/transport-sim/tests/test_vehicle_resale.rs`

**Interfaces:**
- Consumes: `Vehicle.built_at` from Task 4.
- Produces: `costs::depreciated_value(purchase_price: Money, age_periods: u32) -> Money`, `costs::resale_value(purchase_price: Money, age_periods: u32) -> Money`, and `Command::SellVehicle { company_id, vehicle_id }`.

- [ ] **Step 1: Add the constants**

Append to `crates/transport-economy/src/tuning.rs`:

```rust
/// Value lost per period of age, in permille of the purchase price.
pub const DEPRECIATION_PER_PERIOD_PERMILLE: i64 = 8;

/// Floor on retained value, in permille. A vehicle is never worth nothing.
pub const DEPRECIATION_FLOOR_PERMILLE: i64 = 200;

/// Share of depreciated value recovered when selling, in permille. The gap is
/// the dealer's cut, and it is what makes churning a fleet expensive.
pub const RESALE_PERMILLE: i64 = 800;
```

- [ ] **Step 2: Write the failing tests**

Append to the test module in `crates/transport-economy/src/costs.rs`:

```rust
    #[test]
    fn a_new_vehicle_is_worth_its_purchase_price() {
        assert_eq!(depreciated_value(Money(10_000), 0), Money(10_000));
    }

    #[test]
    fn value_falls_with_age() {
        let young = depreciated_value(Money(10_000), 10);
        let old = depreciated_value(Money(10_000), 60);
        assert!(old < young);
    }

    #[test]
    fn value_never_falls_below_the_floor() {
        let ancient = depreciated_value(Money(10_000), 1_000_000);
        assert_eq!(ancient, Money(2_000));
    }

    #[test]
    fn resale_is_less_than_book_value() {
        let book = depreciated_value(Money(10_000), 20);
        let resale = resale_value(Money(10_000), 20);
        assert!(resale < book);
        assert!(resale > Money::ZERO);
    }
```

- [ ] **Step 3: Run to verify failure**

Run: `cargo test -p transport-economy costs`
Expected: FAIL - `cannot find function depreciated_value`.

- [ ] **Step 4: Implement**

Append to `crates/transport-economy/src/costs.rs`, above the test module:

```rust
/// Book value of a vehicle after `age_periods`, floored at
/// [`tuning::DEPRECIATION_FLOOR_PERMILLE`] of its purchase price.
///
/// Non-increasing in `age_periods`; never negative.
pub fn depreciated_value(purchase_price: Money, age_periods: u32) -> Money {
    let lost = (age_periods as i64).saturating_mul(tuning::DEPRECIATION_PER_PERIOD_PERMILLE);
    let retained = (1_000 - lost).max(tuning::DEPRECIATION_FLOOR_PERMILLE);
    Money(
        purchase_price
            .0
            .max(0)
            .saturating_mul(retained)
            .saturating_div(1_000),
    )
}

/// Cash recovered from selling a vehicle: its book value less the dealer's cut.
pub fn resale_value(purchase_price: Money, age_periods: u32) -> Money {
    let book = depreciated_value(purchase_price, age_periods);
    Money(
        book.0
            .saturating_mul(tuning::RESALE_PERMILLE)
            .saturating_div(1_000),
    )
}
```

- [ ] **Step 5: Run to verify pass**

Run: `cargo test -p transport-economy costs`
Expected: PASS, 9 tests.

- [ ] **Step 6: Write the failing command test**

Create `crates/transport-sim/tests/test_vehicle_resale.rs`:

```rust
use transport_sim::{Command, CommandResult, Simulator};
use transport_types::unit::Money;
use transport_types::{CompanyID, VehicleID};
use transport_world::map::MapSize;
use transport_world::Company;

#[test]
fn selling_an_unknown_vehicle_fails_and_changes_nothing() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Dealer Co".into(), Money(10_000), 0x00FF00),
    );

    let before = sim.world.companies[&company_id].money;
    // `process_command` takes the command by value (lib.rs:791); the `&Command`
    // form is `process_command_unified` (lib.rs:859).
    let result = sim.process_command(Command::SellVehicle {
        company_id,
        vehicle_id: VehicleID(999),
    });

    assert!(matches!(result, CommandResult::Failure(_)));
    assert_eq!(sim.world.companies[&company_id].money, before);
    assert!(sim.world.vehicles.is_empty());
}
```

Then add the round-trip test to the same file:

```rust
#[test]
fn selling_a_new_vehicle_returns_the_resale_value_and_removes_it() {
    use transport_economy::costs::resale_value;
    use transport_types::enum_::VehicleKind;
    use transport_types::{EngineID, TileIndex};
    use transport_world::definitions::Engine;

    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Dealer Co".into(), Money(100_000), 0x00FF00),
    );

    let engine_id = EngineID(1);
    let engine_cost = Money(20_000);
    let mut engine = Engine::new(
        engine_id,
        "Test Hauler".into(),
        VehicleKind::RoadVehicle,
        300,
        2_000,
        20,
        transport_types::unit::Speed(80),
    );
    engine.cost = engine_cost;
    sim.world.engines.insert(engine_id, engine);

    let order_list_id = match sim.process_command(Command::CreateOrderList {}) {
        CommandResult::Success(transport_sim::CommandSuccess::OrderListCreated(id)) => id,
        other => panic!("expected an order list, got {other:?}"),
    };

    let vehicle_id = match sim.process_command(Command::PurchaseVehicle {
        company_id,
        engine_id,
        kind: VehicleKind::RoadVehicle,
        position: TileIndex::new(4, 4),
        order_list_id,
    }) {
        CommandResult::Success(transport_sim::CommandSuccess::VehiclePurchased(id)) => id,
        other => panic!("expected a purchase, got {other:?}"),
    };

    let after_purchase = sim.world.companies[&company_id].money;
    let result = sim.process_command(Command::SellVehicle {
        company_id,
        vehicle_id,
    });

    assert!(matches!(result, CommandResult::Success(_)));
    assert_eq!(
        sim.world.companies[&company_id].money,
        after_purchase.saturating_add(resale_value(engine_cost, 0))
    );
    assert!(!sim.world.vehicles.contains_key(&vehicle_id));
}
```

If `Engine::new`'s argument list differs from the one above, read the signature at
`crates/transport-world/src/definitions.rs:26` and match it; the fields this test
needs are `id`, `kind` and `cost`.

- [ ] **Step 7: Run to verify failure**

Run: `cargo test -p transport-sim --test test_vehicle_resale`
Expected: FAIL to compile - `no variant named SellVehicle`.

- [ ] **Step 8: Add the command**

In `crates/transport-sim/src/lib.rs`, add to `enum Command`:

```rust
    SellVehicle {
        company_id: CompanyID,
        vehicle_id: VehicleID,
    },
```

Add to the command-name mapping used for telemetry, alongside `"PurchaseVehicle"`:

```rust
            Command::SellVehicle { .. } => "SellVehicle",
```

Add the handler in `process_command`:

```rust
            Command::SellVehicle {
                company_id,
                vehicle_id,
            } => {
                let vehicle = match self.world.vehicles.get(vehicle_id) {
                    Some(v) => v.clone(),
                    None => {
                        return CommandResult::Failure(CommandFailure::VehicleNotFound(*vehicle_id))
                    }
                };
                if vehicle.company_id != *company_id {
                    return CommandResult::Failure(CommandFailure::InvalidPlacement(format!(
                        "vehicle {vehicle_id:?} is not owned by company {company_id:?}"
                    )));
                }
                let purchase_price = self
                    .world
                    .engines
                    .get(&vehicle.engine_id)
                    .map(|e| e.cost)
                    .unwrap_or(Money::ZERO);
                let age_periods = self
                    .world
                    .tick
                    .0
                    .saturating_sub(vehicle.built_at.0)
                    / transport_economy::tuning::TICKS_PER_PERIOD;
                let proceeds =
                    transport_economy::costs::resale_value(purchase_price, age_periods);

                let company = match self.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id))
                    }
                };
                company.money = company.money.saturating_add(proceeds);
                self.world.vehicles.remove(vehicle_id);
                self.world.train_consists.remove(vehicle_id);
                self.world.road_vehicles.remove(vehicle_id);
                self.world.aircraft.remove(vehicle_id);
                CommandResult::Success(CommandSuccess::VehicleSold {
                    vehicle_id: *vehicle_id,
                    proceeds,
                })
            }
```

`CommandSuccess` has no general-purpose success variant (its variants are
`CompanyCreated`, `StationBuilt`, `VehiclePurchased`, `OrderListCreated`, ...), so add
one next to `VehiclePurchased`:

```rust
    VehicleSold {
        vehicle_id: VehicleID,
        proceeds: Money,
    },
```

- [ ] **Step 9: Run the tests**

Run: `cargo test -p transport-sim --test test_vehicle_resale`
Expected: PASS, 2 tests.

- [ ] **Step 10: Run the full gates**

Run: `cargo clippy --workspace --locked --all-targets -- -D warnings && cargo test --workspace --locked`
Expected: clippy clean, all tests pass.

- [ ] **Step 11: Commit**

```bash
git add crates/transport-economy crates/transport-sim
git commit -m "feat(economy): add depreciation, resale value and a SellVehicle command"
```

---

### Task 6: Charge infrastructure maintenance

**Files:**
- Modify: `crates/transport-economy/src/costs.rs`
- Modify: `crates/transport-economy/src/tuning.rs`
- Modify: `crates/transport-sim/src/drivers/economy.rs`
- Test: `crates/transport-sim/tests/test_infrastructure_maintenance.rs`

**Interfaces:**
- Consumes: `tuning` and `costs` from Tasks 1 and 4.
- Produces: `costs::InfrastructureCounts { rail_tiles, road_tiles, stations, airports, bridges, tunnels }` and `costs::infrastructure_maintenance(counts: InfrastructureCounts) -> Money`.

- [ ] **Step 1: Add the constants**

Append to `crates/transport-economy/src/tuning.rs`:

```rust
/// Maintenance charged per period, per unit of infrastructure.
pub const MAINTENANCE_PER_RAIL_TILE: i64 = 2;
pub const MAINTENANCE_PER_ROAD_TILE: i64 = 1;
pub const MAINTENANCE_PER_STATION: i64 = 20;
pub const MAINTENANCE_PER_AIRPORT: i64 = 120;
pub const MAINTENANCE_PER_BRIDGE: i64 = 15;
pub const MAINTENANCE_PER_TUNNEL: i64 = 25;
```

- [ ] **Step 2: Write the failing tests**

Append to the test module in `crates/transport-economy/src/costs.rs`:

```rust
    #[test]
    fn an_empty_network_costs_nothing_to_maintain() {
        assert_eq!(
            infrastructure_maintenance(InfrastructureCounts::default()),
            Money::ZERO
        );
    }

    #[test]
    fn maintenance_grows_with_the_network() {
        let small = InfrastructureCounts {
            rail_tiles: 10,
            ..InfrastructureCounts::default()
        };
        let large = InfrastructureCounts {
            rail_tiles: 100,
            ..InfrastructureCounts::default()
        };
        assert!(infrastructure_maintenance(large) > infrastructure_maintenance(small));
    }

    #[test]
    fn an_airport_costs_more_than_a_station() {
        let airport = InfrastructureCounts {
            airports: 1,
            ..InfrastructureCounts::default()
        };
        let station = InfrastructureCounts {
            stations: 1,
            ..InfrastructureCounts::default()
        };
        assert!(infrastructure_maintenance(airport) > infrastructure_maintenance(station));
    }
```

- [ ] **Step 3: Run to verify failure**

Run: `cargo test -p transport-economy costs`
Expected: FAIL - `cannot find type InfrastructureCounts`.

- [ ] **Step 4: Implement**

Append to `crates/transport-economy/src/costs.rs`, above the test module:

```rust
/// How much infrastructure one company owns, for maintenance purposes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InfrastructureCounts {
    pub rail_tiles: u32,
    pub road_tiles: u32,
    pub stations: u32,
    pub airports: u32,
    pub bridges: u32,
    pub tunnels: u32,
}

/// Maintenance owed for one period. Non-decreasing in every count; never
/// negative.
pub fn infrastructure_maintenance(counts: InfrastructureCounts) -> Money {
    let total = (counts.rail_tiles as i64).saturating_mul(tuning::MAINTENANCE_PER_RAIL_TILE)
        + (counts.road_tiles as i64).saturating_mul(tuning::MAINTENANCE_PER_ROAD_TILE)
        + (counts.stations as i64).saturating_mul(tuning::MAINTENANCE_PER_STATION)
        + (counts.airports as i64).saturating_mul(tuning::MAINTENANCE_PER_AIRPORT)
        + (counts.bridges as i64).saturating_mul(tuning::MAINTENANCE_PER_BRIDGE)
        + (counts.tunnels as i64).saturating_mul(tuning::MAINTENANCE_PER_TUNNEL);
    Money(total)
}
```

- [ ] **Step 5: Run to verify pass**

Run: `cargo test -p transport-economy costs`
Expected: PASS, 12 tests.

- [ ] **Step 6: Charge it in the driver**

In `crates/transport-sim/src/drivers/economy.rs`, after the per-vehicle loop from Task 4, add a per-company maintenance pass. Counts come from the `World`'s own collections, iterated in sorted-ID order:

```rust
        let mut company_ids: Vec<CompanyID> = ctx.world.companies.keys().copied().collect();
        company_ids.sort_by_key(|c| c.0);

        for company_id in company_ids {
            let counts = infrastructure_counts_for(ctx.world, company_id);
            let amount = infrastructure_maintenance(counts);
            if amount > Money::ZERO {
                ctx.stage_intent(
                    CapabilityToken::Company(company_id),
                    KernelIntent::DeductCost { company_id, amount },
                );
            }
        }
```

and a helper at the bottom of the file:

```rust
/// Count one company's maintainable infrastructure.
///
/// Stations, airports, bridges and tunnels are owned entities. Rail and road
/// tiles are counted from the map, which is the only place track ownership
/// lives.
fn infrastructure_counts_for(world: &World, company_id: CompanyID) -> InfrastructureCounts {
    // Station.company_id and Airport.company_id are Option<CompanyID> (None when
    // unowned); BridgeSpan.company_id and Tunnel.company_id are plain CompanyID.
    let stations = world
        .stations
        .values()
        .filter(|s| s.company_id == Some(company_id))
        .count() as u32;
    let airports = world
        .airports
        .values()
        .filter(|a| a.company_id == Some(company_id))
        .count() as u32;
    let bridges = world
        .bridges
        .values()
        .filter(|b| b.company_id == company_id)
        .count() as u32;
    let tunnels = world
        .tunnels
        .values()
        .filter(|t| t.company_id == company_id)
        .count() as u32;

    // Track ownership lives on the tile itself (`Tile.base.owner`), so rail and
    // road mileage is counted from the map.
    let mut rail_tiles = 0u32;
    let mut road_tiles = 0u32;
    for (_index, tile) in world.map.iter_enumerated() {
        if tile.base.owner != Some(company_id) {
            continue;
        }
        match tile.base.kind {
            TileKind::Rail => rail_tiles = rail_tiles.saturating_add(1),
            TileKind::Road => road_tiles = road_tiles.saturating_add(1),
            _ => {}
        }
    }

    InfrastructureCounts {
        rail_tiles,
        road_tiles,
        stations,
        airports,
        bridges,
        tunnels,
    }
}
```

Add `use transport_types::enum_::TileKind;` and `use transport_types::CompanyID;` to the
driver's imports. Counting sums over values rather than depending on an ordering, so it
is order-independent and does not violate the HashMap rule.

- [ ] **Step 7: Write the failing integration test**

Create `crates/transport-sim/tests/test_infrastructure_maintenance.rs`:

```rust
use transport_sim::{Simulator, TICKS_PER_MONTH};
use transport_types::unit::Money;
use transport_types::{CompanyID, StationID, TileIndex};
use transport_world::map::MapSize;
use transport_world::{Company, Station};

fn station_owned_by(id: StationID, company_id: CompanyID, tile: TileIndex) -> Station {
    let mut station = Station::new(id, format!("Depot {}", id.0), vec![tile]);
    station.company_id = Some(company_id);
    station
}

#[test]
fn stations_cost_money_to_keep_open_even_with_no_vehicles() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Estate Co".into(), Money(50_000), 0x00FF00),
    );
    sim.world.stations.insert(
        StationID(1),
        station_owned_by(StationID(1), company_id, TileIndex::new(4, 4)),
    );
    sim.world.stations.insert(
        StationID(2),
        station_owned_by(StationID(2), company_id, TileIndex::new(9, 9)),
    );
    sim.world.rebuild_derived_indexes();

    let before = sim.world.companies[&company_id].money;
    for _ in 0..(TICKS_PER_MONTH * 2) {
        sim.tick();
    }
    let after = sim.world.companies[&company_id].money;

    assert!(
        after < before,
        "two stations over two periods must cost maintenance: {before:?} -> {after:?}"
    );
    assert!(sim.world.vehicles.is_empty(), "this test charges no running costs");
}

#[test]
fn an_unowned_station_costs_its_owner_nothing() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Estate Co".into(), Money(50_000), 0x00FF00),
    );
    // company_id stays None: an unowned station bills nobody.
    sim.world.stations.insert(
        StationID(1),
        Station::new(StationID(1), "Public Halt".into(), vec![TileIndex::new(4, 4)]),
    );
    sim.world.rebuild_derived_indexes();

    let before = sim.world.companies[&company_id].money;
    for _ in 0..(TICKS_PER_MONTH * 2) {
        sim.tick();
    }
    assert_eq!(sim.world.companies[&company_id].money, before);
}
```

- [ ] **Step 8: Run the tests**

Run: `cargo test -p transport-sim --test test_infrastructure_maintenance`
Expected: PASS.

- [ ] **Step 9: Run the full gates**

Run: `cargo clippy --workspace --locked --all-targets -- -D warnings && cargo test --workspace --locked`
Expected: clippy clean, all tests pass.

- [ ] **Step 10: Commit**

```bash
git add crates/transport-economy crates/transport-sim
git commit -m "feat(economy): charge per-period infrastructure maintenance"
```

---

### Task 7: Construction costs, including the three commands that build for free

`BuildRail`, `BuildRoad`, `BuildStation` and `PurchaseVehicle` already debit and already return `InsufficientFunds`. `BuildBridge`, `BuildTunnel` and `BuildAirport` have no cost check at all - they build for free.

**Files:**
- Modify: `crates/transport-economy/src/costs.rs`
- Modify: `crates/transport-economy/src/tuning.rs`
- Modify: `crates/transport-sim/src/lib.rs` (the `BuildBridge`, `BuildTunnel`, `BuildAirport` handlers)
- Test: `crates/transport-sim/tests/test_construction_costs.rs`

**Interfaces:**
- Consumes: `tuning` from Task 1.
- Produces: `costs::ConstructionKind { RailTile, RoadTile, Station, Bridge { length: u32, bridge_type: BridgeType }, Tunnel { length: u32 }, Airport { airport_type: AirportType } }` and `costs::construction_cost(kind: ConstructionKind) -> Money`.

- [ ] **Step 1: Add the constants**

Append to `crates/transport-economy/src/tuning.rs`:

```rust
/// One-off construction costs.
pub const COST_RAIL_TILE: i64 = 300;
pub const COST_ROAD_TILE: i64 = 150;
pub const COST_STATION: i64 = 2_000;

/// Bridge cost is `per-span-tile * length`, scaled by the bridge type.
pub const COST_BRIDGE_PER_TILE: i64 = 900;
pub const BRIDGE_TYPE_PERMILLE_WOODEN: i64 = 600;
pub const BRIDGE_TYPE_PERMILLE_STEEL_GIRDER: i64 = 1_000;
pub const BRIDGE_TYPE_PERMILLE_SUSPENSION: i64 = 1_800;
pub const BRIDGE_TYPE_PERMILLE_TUBULAR_SILICON: i64 = 3_000;

/// Tunnels are bored per tile and cost more than bridges of the same length.
pub const COST_TUNNEL_PER_TILE: i64 = 2_200;

/// Airport costs by class.
pub const COST_AIRPORT_SMALL: i64 = 25_000;
pub const COST_AIRPORT_CITY: i64 = 60_000;
pub const COST_AIRPORT_METRO: i64 = 140_000;
pub const COST_AIRPORT_HELIPORT: i64 = 8_000;
```

- [ ] **Step 2: Write the failing tests**

Append to the test module in `crates/transport-economy/src/costs.rs`:

```rust
    use transport_types::aviation::AirportType;
    use transport_types::bridge_tunnel::BridgeType;

    #[test]
    fn a_longer_bridge_costs_more() {
        let short = construction_cost(ConstructionKind::Bridge {
            length: 3,
            bridge_type: BridgeType::SteelGirder,
        });
        let long = construction_cost(ConstructionKind::Bridge {
            length: 12,
            bridge_type: BridgeType::SteelGirder,
        });
        assert!(long > short);
    }

    #[test]
    fn a_suspension_bridge_costs_more_than_a_wooden_one() {
        let wooden = construction_cost(ConstructionKind::Bridge {
            length: 6,
            bridge_type: BridgeType::Wooden,
        });
        let suspension = construction_cost(ConstructionKind::Bridge {
            length: 6,
            bridge_type: BridgeType::Suspension,
        });
        assert!(suspension > wooden);
    }

    #[test]
    fn a_tunnel_costs_more_than_a_bridge_of_the_same_length() {
        let bridge = construction_cost(ConstructionKind::Bridge {
            length: 8,
            bridge_type: BridgeType::SteelGirder,
        });
        let tunnel = construction_cost(ConstructionKind::Tunnel { length: 8 });
        assert!(tunnel > bridge);
    }

    #[test]
    fn airport_cost_rises_with_class() {
        let small = construction_cost(ConstructionKind::Airport {
            airport_type: AirportType::SmallAirfield,
        });
        let metro = construction_cost(ConstructionKind::Airport {
            airport_type: AirportType::MetropolitanAirport,
        });
        assert!(metro > small);
    }

    #[test]
    fn every_construction_costs_something() {
        assert!(construction_cost(ConstructionKind::RailTile) > Money::ZERO);
        assert!(construction_cost(ConstructionKind::RoadTile) > Money::ZERO);
        assert!(construction_cost(ConstructionKind::Station) > Money::ZERO);
        assert!(
            construction_cost(ConstructionKind::Tunnel { length: 0 }) > Money::ZERO,
            "a zero-length tunnel is still a portal pair"
        );
    }
```

- [ ] **Step 3: Run to verify failure**

Run: `cargo test -p transport-economy costs`
Expected: FAIL - `cannot find type ConstructionKind`.

- [ ] **Step 4: Implement**

Append to `crates/transport-economy/src/costs.rs`, above the test module:

```rust
use transport_types::aviation::AirportType;
use transport_types::bridge_tunnel::BridgeType;

/// A thing that can be built, for costing purposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstructionKind {
    RailTile,
    RoadTile,
    Station,
    Bridge { length: u32, bridge_type: BridgeType },
    Tunnel { length: u32 },
    Airport { airport_type: AirportType },
}

fn bridge_type_permille(bridge_type: BridgeType) -> i64 {
    match bridge_type {
        BridgeType::Wooden => tuning::BRIDGE_TYPE_PERMILLE_WOODEN,
        BridgeType::SteelGirder => tuning::BRIDGE_TYPE_PERMILLE_STEEL_GIRDER,
        BridgeType::Suspension => tuning::BRIDGE_TYPE_PERMILLE_SUSPENSION,
        BridgeType::TubularSilicon => tuning::BRIDGE_TYPE_PERMILLE_TUBULAR_SILICON,
    }
}

/// One-off cost of building something. Always strictly positive: nothing in
/// this simulation is free to build.
pub fn construction_cost(kind: ConstructionKind) -> Money {
    let cost = match kind {
        ConstructionKind::RailTile => tuning::COST_RAIL_TILE,
        ConstructionKind::RoadTile => tuning::COST_ROAD_TILE,
        ConstructionKind::Station => tuning::COST_STATION,
        ConstructionKind::Bridge {
            length,
            bridge_type,
        } => (length.max(1) as i64)
            .saturating_mul(tuning::COST_BRIDGE_PER_TILE)
            .saturating_mul(bridge_type_permille(bridge_type))
            .saturating_div(1_000),
        ConstructionKind::Tunnel { length } => (length.max(1) as i64)
            .saturating_mul(tuning::COST_TUNNEL_PER_TILE),
        ConstructionKind::Airport { airport_type } => match airport_type {
            AirportType::SmallAirfield => tuning::COST_AIRPORT_SMALL,
            AirportType::CityAirport => tuning::COST_AIRPORT_CITY,
            AirportType::MetropolitanAirport => tuning::COST_AIRPORT_METRO,
            AirportType::Heliport => tuning::COST_AIRPORT_HELIPORT,
        },
    };
    Money(cost.max(1))
}
```

If `BridgeType` or `AirportType` has variants beyond those listed, the match will fail to compile - add the missing arms with a constant in `tuning.rs`; do not use a catch-all `_` arm, so a future variant forces a costing decision.

- [ ] **Step 5: Run to verify pass**

Run: `cargo test -p transport-economy costs`
Expected: PASS, 17 tests.

- [ ] **Step 6: Write the failing command tests**

Create `crates/transport-sim/tests/test_construction_costs.rs`. The airport case in
full:

```rust
use transport_economy::costs::{construction_cost, ConstructionKind};
use transport_sim::{Command, CommandFailure, CommandResult, Simulator};
use transport_types::aviation::AirportType;
use transport_types::unit::Money;
use transport_types::{CompanyID, TileIndex};
use transport_world::map::MapSize;
use transport_world::Company;

fn sim_with_company(starting_money: Money) -> (Simulator, CompanyID) {
    let mut sim = Simulator::new(MapSize::new(64, 64));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Builder Co".into(), starting_money, 0x00FF00),
    );
    (sim, company_id)
}

#[test]
fn building_an_airport_debits_its_construction_cost() {
    let (mut sim, company_id) = sim_with_company(Money(500_000));
    let before = sim.world.companies[&company_id].money;

    let result = sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(10, 10),
        airport_type: AirportType::SmallAirfield,
    });
    assert!(matches!(result, CommandResult::Success(_)), "got {result:?}");

    let expected = construction_cost(ConstructionKind::Airport {
        airport_type: AirportType::SmallAirfield,
    });
    assert_eq!(
        sim.world.companies[&company_id].money,
        before.saturating_sub(expected)
    );
}

#[test]
fn a_broke_company_cannot_build_an_airport_and_nothing_changes() {
    let (mut sim, company_id) = sim_with_company(Money(1));
    let airports_before = sim.world.airports.len();

    let result = sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(10, 10),
        airport_type: AirportType::MetropolitanAirport,
    });

    assert!(matches!(
        result,
        CommandResult::Failure(CommandFailure::InsufficientFunds { .. })
    ));
    assert_eq!(sim.world.companies[&company_id].money, Money(1));
    assert_eq!(sim.world.airports.len(), airports_before);
}
```

Add the same pair for bridges and the same pair for tunnels - six tests in total. Use
`Command::BuildBridge { company_id, start_tile, end_tile, transport_mode, bridge_type }`
and `Command::BuildTunnel { company_id, start_tile, end_tile, transport_mode }` with the
terrain set-up copied from `crates/transport-sim/tests/test_bridges_and_tunnels.rs`
(those commands validate slopes and clearance, so the tiles cannot be arbitrary), and
assert against `ConstructionKind::Bridge { length, bridge_type }` and
`ConstructionKind::Tunnel { length }` with the same span length the handler computes.

- [ ] **Step 7: Run to verify failure**

Run: `cargo test -p transport-sim --test test_construction_costs`
Expected: FAIL - balances unchanged, because these three commands currently charge nothing.

- [ ] **Step 8: Charge in the three handlers**

In each of the `Command::BuildBridge`, `Command::BuildTunnel` and `Command::BuildAirport` handlers in `crates/transport-sim/src/lib.rs`, insert the cost check **after** all placement validation and **before** any mutation, matching the order already used by `BuildRail`:

```rust
                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::Bridge {
                        length: span_length,
                        bridge_type: *bridge_type,
                    },
                );
                let company = match self.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }
                company.money = match company.money.sub_checked(cost) {
                    Ok(m) => m,
                    Err(_) => {
                        return CommandResult::Failure(CommandFailure::InsufficientFunds {
                            required: cost,
                            available: company.money,
                        })
                    }
                };
```

using `span_length` computed from the existing start and end tiles in that handler; the tunnel handler uses `ConstructionKind::Tunnel { length }` with its bored length, and the airport handler uses `ConstructionKind::Airport { airport_type: *airport_type }`.

- [ ] **Step 9: Run the tests**

Run: `cargo test -p transport-sim --test test_construction_costs`
Expected: PASS, 6 tests.

- [ ] **Step 10: Point the four already-charging commands at the shared table**

In the `BuildRail`, `BuildRoad` and `BuildStation` handlers, replace the inline cost literals with `construction_cost(ConstructionKind::RailTile)`, `ConstructionKind::RoadTile` and `ConstructionKind::Station`. Leave `PurchaseVehicle` reading `Engine.cost` - engine prices are per-engine data, not a construction constant. If an existing test asserts a balance derived from an old inline literal, update the literal in `tuning.rs` to match rather than changing the test, so existing scenarios keep their economics.

- [ ] **Step 11: Run the full gates**

Run: `cargo clippy --workspace --locked --all-targets -- -D warnings && cargo test --workspace --locked`
Expected: clippy clean, all tests pass.

- [ ] **Step 12: Commit**

```bash
git add crates/transport-economy crates/transport-sim
git commit -m "feat(economy): charge construction costs, including bridges, tunnels and airports which were free"
```

---

### Task 8: Prove the payment rule in Lean 4

**Files:**
- Create: `lean/src/Transport/Payment.lean`
- Modify: `lean/src/Transport.lean` (import list, lines 1-16)

**Interfaces:**
- Consumes: the shape of `delivery_revenue` from Task 1. The Lean model mirrors the Rust signature; it is not extracted from it.
- Produces: `Transport.Payment` proof module, enforced by `tools/check_lean_coverage.py`.

- [ ] **Step 1: Write the Lean model and its obligations**

Create `lean/src/Transport/Payment.lean`. This project depends on core Lean 4 only - there is no mathlib - so proofs use `Nat` lemmas from core:

```lean
/-!
# Delivery payment invariants

Mirrors `transport_economy::payment::delivery_revenue`. The Rust function works
in `i64` with saturating arithmetic and never returns a negative value, so `Nat`
is the faithful model of its range.
-/

namespace Transport.Payment

/-- Permille of base payment retained after a given transit time. Monotone
non-increasing, mirroring `tuning.TRANSIT_DECAY_TABLE`. -/
def transitDecay (transit : Nat) : Nat :=
  if transit < 50 then 1300
  else if transit < 150 then 1100
  else if transit < 300 then 900
  else if transit < 600 then 600
  else 300

/-- Revenue model: count, distance and decay multiply, then scale down. -/
def revenue (count distance transit factor : Nat) : Nat :=
  count * (max distance 1) * factor * transitDecay transit / 10000

theorem zero_count_pays_nothing (distance transit factor : Nat) :
    revenue 0 distance transit factor = 0 := by
  simp [revenue]

theorem revenue_nonneg (count distance transit factor : Nat) :
    0 ≤ revenue count distance transit factor :=
  Nat.zero_le _

theorem transitDecay_le_max (transit : Nat) : transitDecay transit ≤ 1300 := by
  unfold transitDecay
  split <;> [skip; split] <;> simp_arith <;> split <;> simp_arith <;> split <;> simp_arith

theorem transitDecay_antitone (a b : Nat) (h : a ≤ b) :
    transitDecay b ≤ transitDecay a := by
  unfold transitDecay
  split <;> split <;> omega

theorem revenue_monotone_in_count (a b distance transit factor : Nat) (h : a ≤ b) :
    revenue a distance transit factor ≤ revenue b distance transit factor := by
  unfold revenue
  exact Nat.div_le_div_right (Nat.mul_le_mul_right _ (Nat.mul_le_mul_right _
    (Nat.mul_le_mul_right _ h)))

theorem revenue_antitone_in_transit (count distance a b factor : Nat) (h : a ≤ b) :
    revenue count distance b factor ≤ revenue count distance a factor := by
  unfold revenue
  exact Nat.div_le_div_right (Nat.mul_le_mul_left _ (transitDecay_antitone a b h))

end Transport.Payment
```

- [ ] **Step 2: Import it from the default target**

In `lean/src/Transport.lean`, add to the import block:

```lean
import Transport.Payment
```

- [ ] **Step 3: Build the proofs**

Run: `cd lean && lake build`
Expected: "Build completed successfully". If a tactic fails, fix the proof - `omega` handles the linear arithmetic in the decay lemmas, and `Nat.div_le_div_right` plus `Nat.mul_le_mul_*` handle the monotonicity ones. Do not reach for `sorry`; the coverage guard rejects it.

- [ ] **Step 4: Verify coverage**

Run: `python3 tools/check_lean_coverage.py`
Expected: `ok: 18 Lean modules compiled, 0 sorry/admit`.

- [ ] **Step 5: Commit**

```bash
git add lean/src
git commit -m "feat(lean): prove delivery revenue monotonicity and transit decay bounds"
```

---

### Task 9: Telemetry and project bookkeeping

**Files:**
- Modify: `crates/transport-dashboard/src/lib.rs` (ledger series)
- Modify: `crates/transport-cli/src/main.rs` (period summary output)
- Create: `memory/tasks/h4_01_revenue_costs.md`
- Modify: `memory/state.json`
- Modify: `AGENTIC_LOOP_SUMMARY.md`

**Interfaces:**
- Consumes: everything from Tasks 1 to 8.
- Produces: no new code interfaces; this task closes the package.

- [ ] **Step 1: Add economy series to the dashboard**

The dashboard already models this: `FinancialPeriod`
(`crates/transport-dashboard/src/ledger.rs:20`) has `revenue_cargo`,
`revenue_passenger`, `cost_running`, `cost_construction`, `cost_maintenance` and
`cost_interest`, and `CompanyLedger::record_transaction(category, amount)`
(`ledger.rs:93`) routes into them. `FinancialCategory` (`ledger.rs:8`) has
`CargoFreight`, `PassengerFares`, `VehiclePurchase`, `VehicleRunning`,
`StationConstruction`, `Demolition` and `LoanInterest` - there is no maintenance
category, so `cost_maintenance` can never be populated today.

Add the missing category:

```rust
    InfrastructureMaintenance,
```

and map it to `cost_maintenance` in `record_transaction`. Then record from the
simulation: delivery revenue as `CargoFreight`, Task 4's per-vehicle charge as
`VehicleRunning`, Task 6's charge as `InfrastructureMaintenance`, and Task 7's
construction charges as `StationConstruction`. Do not add new ring types; the
existing `FixedRing` in `rrd.rs` already stores the periods.

- [ ] **Step 2: Extend the CLI summary**

In `crates/transport-cli/src/main.rs`, where the telemetry summary is printed, add a
per-period line built from `FinancialPeriod`:

```
period 12  revenue 1,840  running -420  maintenance -240  construction 0  net +1,180
```

Read the surrounding print code first and match its existing ANSI style and number
formatting rather than introducing a second style. `FinancialPeriod::total_revenue`,
`total_expenses` and `net_profit` (`ledger.rs:41-51`) already compute the figures.

- [ ] **Step 3: Run the CLI to check the output by eye**

Run: `cargo run -p transport-cli -- --ticks 500`
Expected: the summary shows non-zero revenue and non-zero running costs, and net profit is revenue minus costs.

- [ ] **Step 4: Write the task card**

Create `memory/tasks/h4_01_revenue_costs.md` in the format of the existing cards (see `memory/tasks/02_cargo_conservation.md`): Status, Problem Description, Objective and Scope, Target Files, Acceptance Criteria and Tests. Status is `COMPLETED`.

- [ ] **Step 5: Update state.json**

Add a `task_h4_01_revenue_costs` entry with `status: "completed"`, `card: "memory/tasks/h4_01_revenue_costs.md"`, `prerequisites: ["task_h3_lean_coverage"]`, `target_crates: ["transport-economy", "transport-sim", "transport-world"]`. Update `baseline.crates_count` to 14 and `baseline.cargo_test` to the new count from the final test run.

- [ ] **Step 6: Update the handoff summary**

In `AGENTIC_LOOP_SUMMARY.md`, add `transport-economy` to the crate list, update the test count, and add a short "Economy" subsection under Simulation Status describing what now costs money and what now earns it.

- [ ] **Step 7: Run every gate**

```bash
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
cd lean && lake build && cd ..
python3 tools/check_lean_coverage.py
python3 tools/test_ctx.py
```
Expected: all green.

- [ ] **Step 8: Commit**

```bash
git add crates/transport-dashboard crates/transport-cli memory AGENTIC_LOOP_SUMMARY.md
git commit -m "feat(telemetry): surface economy ledger series and close Horizon 4 P1"
```

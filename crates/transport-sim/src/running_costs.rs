//! Shared periodic running-cost calculation.
//!
//! Two live engines charge vehicles a periodic running cost: `EconomyDriver`
//! (run through `Microkernel`, used by transport-api, transport-orm and the
//! AI driver) and `Simulator::tick()` (used by transport-cli, transport-wasm
//! and most transport-sim tests). Both call [`periodic_running_costs`] so an
//! identical fleet is charged an identical TOTAL over an identical number of
//! ticks -- not merely the same amount on each individual charge, which is
//! not enough if the two paths charge on different schedules (Task 4 fix
//! round 1: they used to).

use crate::World;
use transport_economy::costs::running_cost;
use transport_economy::tuning;
use transport_types::unit::{Money, Ticks};
use transport_types::{CompanyID, VehicleID};

/// Age of a vehicle built at `built_at`, in whole economy periods, as of
/// `tick`.
///
/// The single source of truth for this derivation: both
/// [`periodic_running_costs`] below and `Simulator::process_command_unified`'s
/// `SellVehicle` handler (which needs the same age to price depreciation)
/// call this rather than each computing it separately.
pub fn age_periods(tick: Ticks, built_at: Ticks) -> u32 {
    tick.0.saturating_sub(built_at.0) / tuning::TICKS_PER_PERIOD
}

/// Running costs owed by every vehicle in `world` for the period ending at
/// `tick`.
///
/// `tick` must be the **advanced** tick counter: the value `World::tick`
/// holds immediately after `World::advance_tick()` runs for this cycle.
/// `Simulator::tick()` naturally has this value on hand (it calls
/// `advance_tick()` before charging); `Microkernel` dispatches
/// `Phase::Drivers` -- where `EconomyDriver` runs -- with the tick from
/// *before* its own end-of-cycle `advance_tick()`, so `EconomyDriver` must
/// pass `Ticks(ctx.tick.0 + 1)`. Controller ruling (Task 4 fix round 1):
/// `Simulator::tick()`'s schedule is canonical -- it's the path the CLI and
/// wasm hosts run, the one a player observes -- so `EconomyDriver` matches
/// it by converting to this same "advanced tick" convention, rather than the
/// other way around.
///
/// Returns one `(company_id, amount)` pair per vehicle that owes a non-zero
/// running cost this period, in ascending `VehicleID` order (never
/// `HashMap` order), so callers that apply these in sequence get a
/// deterministic result. Returns nothing outside a period boundary (`tick ==
/// 0`, which cannot actually occur for either caller since both only ever
/// observe the advanced counter at 1 or greater, or `tick % TICKS_PER_PERIOD
/// != 0`).
pub fn periodic_running_costs(world: &World, tick: Ticks) -> Vec<(CompanyID, Money)> {
    if tick.0 == 0 || tick.0 % tuning::TICKS_PER_PERIOD != 0 {
        return Vec::new();
    }

    // Sorted by vehicle ID: never let HashMap order drive outcomes.
    let mut vehicle_ids: Vec<VehicleID> = world.vehicles.keys().copied().collect();
    vehicle_ids.sort_by_key(|v| v.0);

    let mut charges = Vec::with_capacity(vehicle_ids.len());
    for vehicle_id in vehicle_ids {
        let Some(vehicle) = world.vehicles.get(&vehicle_id) else {
            continue;
        };
        let engine_running_cost = world
            .engines
            .get(&vehicle.engine_id)
            .map(|e| e.running_cost)
            .unwrap_or(Money::ZERO);
        let age = age_periods(tick, vehicle.built_at);

        let amount = running_cost(vehicle.kind, engine_running_cost, age);
        if amount > Money::ZERO {
            charges.push((vehicle.company_id, amount));
        }
    }
    charges
}

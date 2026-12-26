//! Shared periodic running-cost and infrastructure-maintenance calculation.
//!
//! Two live engines charge vehicles a periodic running cost and companies a
//! periodic infrastructure maintenance bill: `EconomyDriver` (run through
//! `Microkernel`, used by transport-api, transport-orm and the AI driver) and
//! `Simulator::tick()` (used by transport-cli, transport-wasm and most
//! transport-sim tests). Both call [`periodic_running_costs`] and (Task 6)
//! [`periodic_infrastructure_maintenance`] so an identical fleet-and-network
//! is charged an identical TOTAL over an identical number of ticks -- not
//! merely the same amount on each individual charge, which is not enough if
//! the two paths charge on different schedules (Task 4 fix round 1: they
//! used to). Task 6 controller ruling: maintenance is added HERE, alongside
//! running costs in this one shared module, rather than as a second copy in
//! each driver -- a prior task failed review for exactly that duplication.

use crate::World;
use std::collections::{HashMap, HashSet};
use transport_economy::costs::{infrastructure_maintenance, running_cost, InfrastructureCounts};
use transport_economy::tuning;
use transport_types::enum_::TileKind;
use transport_types::unit::{Money, Ticks};
use transport_types::{CompanyID, RailType, SignalType, StationID, TrackBits, TransportMode, VehicleID};
use transport_world::Vehicle;

/// Age of a vehicle built at `built_at`, in whole economy periods, as of
/// `tick`.
///
/// The single source of truth for this derivation: both
/// [`periodic_running_costs`] below and `Simulator::process_command_unified`'s
/// `SellVehicle` handler (which needs the same age to price depreciation)
/// call this rather than each computing it separately. `ApiSubsystemDriver::
/// execute_command`'s `SellVehicle` arm must pass `Ticks(ctx.tick.0 + 1)`
/// here, for the same reason `EconomyDriver` does below: `Microkernel`
/// dispatches `Phase::Ingress` -- where the API driver's command handling
/// runs -- with the tick from *before* its own end-of-cycle `advance_tick()`,
/// while `Simulator::process_command_unified` (typically invoked directly by
/// callers between `Simulator::tick()` calls, i.e. the same "advanced tick"
/// convention `Simulator::tick()`'s own periodic charges use) sees the tick
/// counter AFTER the equivalent number of ticks have elapsed. Left
/// unconverted, a vehicle sold in the tick that crosses a period boundary
/// prices one fewer depreciation step on the API path than on the Simulator
/// path for the identical wall-clock moment.
pub fn age_periods(tick: Ticks, built_at: Ticks) -> u32 {
    tick.0.saturating_sub(built_at.0) / tuning::TICKS_PER_PERIOD
}

/// Purchase-price basis for `vehicle`, used by `SellVehicle` on BOTH dispatch
/// paths (`Simulator::process_command_unified` and `ApiSubsystemDriver::
/// execute_command`) to price resale. The ONE authoritative source: prefers
/// `Vehicle::purchase_price`, recorded on the vehicle at purchase time from
/// the concrete engine/def actually instantiated for it (see that field's
/// doc comment for why a fresh `world.engines.get(engine_id)` lookup here
/// would be wrong for Train and Aircraft).
///
/// Falls back to the old `world.engines` lookup only when `purchase_price`
/// is `Money::ZERO` -- the `#[serde(default)]` value for a snapshot
/// serialized before this field existed. Nothing purchased through a live
/// command is ever free, so `Money::ZERO` unambiguously flags a
/// pre-migration vehicle; this reproduces the OLD (broken, for Train and
/// Aircraft) resale numbers for exactly those legacy vehicles rather than
/// fabricating a number, a documented, accepted limitation, not a new bug.
pub fn vehicle_purchase_price(world: &World, vehicle: &Vehicle) -> Money {
    if vehicle.purchase_price != Money::ZERO {
        return vehicle.purchase_price;
    }
    world
        .engines
        .get(&vehicle.engine_id)
        .map(|e| e.cost)
        .unwrap_or(Money::ZERO)
}

/// Per-period running-cost basis for `vehicle`, used by
/// [`periodic_running_costs`] below on both live tick paths. Same
/// authoritative-source-with-legacy-fallback rationale as
/// [`vehicle_purchase_price`] above.
pub fn vehicle_running_cost_basis(world: &World, vehicle: &Vehicle) -> Money {
    if vehicle.running_cost_basis != Money::ZERO {
        return vehicle.running_cost_basis;
    }
    world
        .engines
        .get(&vehicle.engine_id)
        .map(|e| e.running_cost)
        .unwrap_or(Money::ZERO)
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
        let engine_running_cost = vehicle_running_cost_basis(world, vehicle);
        let amount = running_cost(vehicle.kind, engine_running_cost);
        if amount > Money::ZERO {
            charges.push((vehicle.company_id, amount));
        }
    }
    charges
}

/// Pieces of the tracks on one tile. Tracks that cross make a junction, which counts as the square.
///
/// C++: rail_cmd.cpp CmdBuildSingleRail
fn rail_pieces(tracks: TrackBits) -> u32 {
    let parallel = [TrackBits::UPPER.union(TrackBits::LOWER), TrackBits::LEFT.union(TrackBits::RIGHT)];
    let pieces = tracks.count();
    if pieces > 1 && !parallel.contains(&tracks) {
        pieces * pieces
    } else {
        pieces
    }
}

/// Infrastructure maintenance owed by every company in `world` for the
/// period ending at `tick`.
///
/// Same "advanced tick" convention and period-boundary guard as
/// [`periodic_running_costs`] above -- see its documentation for why callers
/// must pass the post-`advance_tick` counter, and why both live tick paths
/// call this same function rather than each computing their own schedule.
///
/// Counts what each company owns in the pieces of OpenTTD: track and road
/// pieces, signals, station tiles and airports. A bridge or tunnel counts as
/// four times its track. An unowned thing bills nobody. One pass over each
/// collection, not one per company.
///
/// Bills nobody unless [`World::infrastructure_maintenance`] is on.
///
/// Returns one `(company_id, amount)` pair per company that owes a non-zero
/// maintenance bill this period, in ascending `CompanyID` order (never
/// `HashMap` order), matching the ordering discipline `periodic_running_costs`
/// uses for vehicles.
pub fn periodic_infrastructure_maintenance(world: &World, tick: Ticks) -> Vec<(CompanyID, Money)> {
    if !world.infrastructure_maintenance || tick.0 == 0 || tick.0 % tuning::TICKS_PER_PERIOD != 0 {
        return Vec::new();
    }

    // One pass per collection, tallying counts per owning company -- never
    // one pass per company.
    let mut counts: HashMap<CompanyID, InfrastructureCounts> = HashMap::new();

    // The station of an airport is paid with the airport.
    let airport_stations: HashSet<StationID> = world.airports.values().map(|a| a.station_id).collect();
    for station in world.stations.values().filter(|s| !airport_stations.contains(&s.id)) {
        if let Some(company_id) = station.company_id {
            let entry = counts.entry(company_id).or_default();
            entry.station_tiles = entry.station_tiles.saturating_add(station.tiles.len() as u32);
        }
    }
    for airport in world.airports.values() {
        if let Some(company_id) = airport.company_id {
            counts.entry(company_id).or_default().add_airport(airport.airport_type);
        }
    }
    let spans = world.bridges.values().map(|b| (b.company_id, b.transport_mode, b.length));
    let bores = world.tunnels.values().map(|t| (t.company_id, t.transport_mode, t.length));
    for (company_id, mode, length) in spans.chain(bores) {
        // `length` counts the steps between the ends, so there is one tile more.
        let pieces = (u32::from(length) + 1) * tuning::TUNNEL_BRIDGE_PIECES;
        let entry = counts.entry(company_id).or_default();
        match mode {
            TransportMode::Rail => entry.add_rail(RailType::Normal, pieces),
            TransportMode::Road => entry.road_pieces = entry.road_pieces.saturating_add(2 * pieces),
        }
    }
    for (index, tile) in world.map.iter_enumerated() {
        let Some(company_id) = tile.base.owner else {
            continue;
        };
        match tile.base.kind {
            TileKind::Rail => {
                let Some(info) = world.map.get_rail_info(index) else {
                    continue;
                };
                let entry = counts.entry(company_id).or_default();
                entry.add_rail(info.rail_type, rail_pieces(info.tracks));
                if info.signal != SignalType::None {
                    entry.signals = entry.signals.saturating_add(if info.signal_one_way { 1 } else { 2 });
                }
            }
            TileKind::Road => {
                let pieces = world.map.get_road_bits(index).map_or(0, |bits| bits.count());
                let entry = counts.entry(company_id).or_default();
                entry.road_pieces = entry.road_pieces.saturating_add(pieces);
            }
            _ => {}
        }
    }

    // Sorted by company ID: never let HashMap order drive outcomes.
    let mut company_ids: Vec<CompanyID> = world.companies.keys().copied().collect();
    company_ids.sort_by_key(|c| c.0);

    let mut charges = Vec::with_capacity(company_ids.len());
    for company_id in company_ids {
        let Some(&company_counts) = counts.get(&company_id) else {
            continue;
        };
        let amount = infrastructure_maintenance(company_counts);
        if amount > Money::ZERO {
            charges.push((company_id, amount));
        }
    }
    charges
}

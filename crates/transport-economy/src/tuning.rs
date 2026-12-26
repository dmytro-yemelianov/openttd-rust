//! Every economy coefficient, in one place.
//!
//! Rule modules must not contain numeric literals beyond 0 and 1; they read
//! from here so the economy can be retuned without touching logic.

/// Ticks in one transit period: cargo aboard ages once per period (`CARGO_AGING_TICKS` in OpenTTD).
pub const CARGO_AGING_TICKS: u32 = 185;

/// Ticks in one economy period. Mirrors `transport_sim::TICKS_PER_MONTH`.
/// A month of 30 days of 74 ticks (`Ticks::DAY_TICKS`); P2 replaces this with a real calendar.
pub const TICKS_PER_PERIOD: u32 = 30 * 74;

/// Ticks in a year: 365 days of 74 ticks. Running costs are quoted per year, as in OpenTTD.
pub const TICKS_PER_YEAR: u32 = 365 * 74;

/// Running cost charged for a vehicle whose engine declares none.
pub const MIN_RUNNING_COST: i64 = 1;

/// Value lost per period of age, in permille of the purchase price.
pub const DEPRECIATION_PER_PERIOD_PERMILLE: i64 = 8;

/// Floor on retained value, in permille. A vehicle is never worth nothing.
pub const DEPRECIATION_FLOOR_PERMILLE: i64 = 200;

/// Share of depreciated value recovered when selling, in permille. The gap is
/// the dealer's cut, and it is what makes churning a fleet expensive.
pub const RESALE_PERMILLE: i64 = 800;

/// Maintenance charged per period, per unit of infrastructure a company owns
/// (stations, airports, bridges, tunnels, and rail/road tiles), regardless of
/// whether any vehicle ever visits them.
///
/// Tuned by hand, not ported (docs/findings.md, F10). They were chosen for a
/// period of 100 ticks and the income before the port of OpenTTD's formula;
/// a period is now 22 times longer, so upkeep is 22 times lighter per tick.
/// The order is meant: airport, tunnel, station, bridge, track.
pub const MAINTENANCE_PER_RAIL_TILE: i64 = 2;
pub const MAINTENANCE_PER_ROAD_TILE: i64 = 1;
pub const MAINTENANCE_PER_STATION: i64 = 5;
pub const MAINTENANCE_PER_AIRPORT: i64 = 30;
pub const MAINTENANCE_PER_BRIDGE: i64 = 4;
pub const MAINTENANCE_PER_TUNNEL: i64 = 6;

/// One-off construction costs, charged once when the infrastructure is
/// built (separate from the per-period upkeep above).
///
/// `BuildRail`, `BuildRoad` and `BuildStation` already charged these exact
/// amounts before this table existed (as inline literals in
/// `transport-sim`'s command handlers); they are reproduced here verbatim so
/// centralising them changes nothing about already-shipped economics. A
/// controller-reviewer check of `crates/transport-api/tests/test_rail_commands.rs::test_simulator_unified_rail_command_economics`
/// pins `BuildRail`'s cost to exactly `Money(100)` against a `Money(500)`
/// starting balance -- so `COST_RAIL_TILE` cannot be retuned to the
/// initially-suggested 300 without breaking that regression test.
/// `COST_ROAD_TILE` and `COST_STATION` are likewise the pre-existing 50 and
/// 1_000 (each multiplied by the tile count in the handler, exactly as
/// before), rather than the suggested 150 / 2_000: no test pins those two,
/// but there is no evidence the shipped numbers were wrong, so retuning them
/// without cause would only add risk.
pub const COST_RAIL_TILE: i64 = 100;
pub const COST_ROAD_TILE: i64 = 50;
pub const COST_STATION: i64 = 1_000;

/// `BuildBridge`, `BuildTunnel` and `BuildAirport` were never free -- each
/// already charged a cost computed from ad hoc `const fn`s on
/// `transport_types::BridgeType` / `AirportType` (`cost_per_tile`,
/// `construction_cost`), predating this economy work package (Horizon 3,
/// commit `05b5903`). Those numbers are reproduced here verbatim, both
/// because they are already live in shipped scenarios (so changing them
/// carries the same "retune with evidence" burden as everything else in
/// this file) and because the brief's proposed replacements
/// (900/tile with 600-3000 permille type multipliers, and a flat
/// 2_200/tile tunnel) were invented without checking affordability: a
/// `MetropolitanAirport` at the brief's suggested `140_000` and a `600`
/// permille (`TubularSilicon`, effectively `900 * 3000 / 1000 = 2_700`/tile)
/// bridge are no more affordable against the `100_000`
/// `transport-scenario` default starting capital than the numbers already
/// shipping, so there is no affordability case for inflating them, and the
/// old scenario/regression tests in `test_bridges_and_tunnels.rs` and
/// `test_airports_and_aviation.rs` were written and passed against exactly
/// these figures.
pub const COST_BRIDGE_WOODEN_PER_TILE: i64 = 150;
pub const COST_BRIDGE_STEEL_GIRDER_PER_TILE: i64 = 350;
pub const COST_BRIDGE_SUSPENSION_PER_TILE: i64 = 900;
pub const COST_BRIDGE_TUBULAR_SILICON_PER_TILE: i64 = 2_200;

/// Tunnels are bored per tile. `600` sits above the `SteelGirder` bridge
/// rate (`350`/tile) so a tunnel of the same length still costs more than a
/// mid-tier bridge, but below `Suspension`/`TubularSilicon`, whose far
/// greater spans and speeds justify a premium over boring straight through
/// rock.
pub const COST_TUNNEL_PER_TILE: i64 = 600;

/// Airport costs by class, ordered heliport < small < city < metropolitan.
pub const COST_AIRPORT_SMALL: i64 = 15_000;
pub const COST_AIRPORT_CITY: i64 = 50_000;
pub const COST_AIRPORT_METRO: i64 = 120_000;
pub const COST_AIRPORT_HELIPORT: i64 = 8_000;

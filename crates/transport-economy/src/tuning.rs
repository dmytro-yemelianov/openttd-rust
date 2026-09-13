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

/// Base for percentage conversions. This is a unit base, NOT a tunable: changing
/// it changes what "percent" means rather than retuning the economy.
pub const PERCENT_BASE: i64 = 100;

/// Base for permille conversions. A unit base, NOT a tunable — see PERCENT_BASE.
pub const PERMILLE_BASE: i64 = 1_000;

/// Ticks in one economy period. Mirrors `transport_sim::TICKS_PER_MONTH`.
/// P2 replaces this with a real calendar.
pub const TICKS_PER_PERIOD: u32 = 100;

/// Per-mode running cost multiplier, in permille of the engine's declared
/// running cost per period. Aircraft are expensive to keep flying; ships are
/// cheap to keep afloat.
///
/// Retuned down from the initially-suggested 1_000/700/900/1_800: a Task 3
/// reviewer measured the ship-slice integration route (`EngineID(1)`,
/// declared `running_cost` `Money(20)`, 4-tile hop) earning only `Money(23)`
/// per delivery under the new revenue formula. At the original
/// `RUNNING_COST_PERMILLE_SHIP = 900`, a *new* ship on that route already
/// pays `Money(18)` per period against that `Money(23)` (a 22% margin), and
/// a fully aged one (`RUNNING_COST_AGE_SURCHARGE_CAP_PERMILLE` = 2x) pays
/// `Money(36)` -- which is *more* than the delivery earns whenever a
/// low-throughput route manages only one such delivery per period. At these
/// lower multipliers the same new ship pays `Money(7)` per period (a ~70%
/// margin against `Money(23)`) and a fully aged one pays `Money(14)` (a
/// ~39% margin) -- so an infrequently-served short-haul route stays
/// profitable even late in a vehicle's life, while a busy, well-served route
/// (`a_served_supply_chain_earns_its_operator_money`, ~Money(624) revenue
/// over the same span) still pays its running costs many times over.
pub const RUNNING_COST_PERMILLE_TRAIN: i64 = 400;
pub const RUNNING_COST_PERMILLE_ROAD: i64 = 280;
pub const RUNNING_COST_PERMILLE_SHIP: i64 = 350;
pub const RUNNING_COST_PERMILLE_AIRCRAFT: i64 = 700;

/// Extra running cost per period of age, in permille of the base cost.
/// Old vehicles cost more to keep running.
pub const RUNNING_COST_AGE_SURCHARGE_PERMILLE: i64 = 4;

/// Ceiling on the age surcharge, in permille, so an ancient vehicle does not
/// cost an unbounded amount.
pub const RUNNING_COST_AGE_SURCHARGE_CAP_PERMILLE: i64 = 1_000;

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
/// Retuned down from the initially-suggested 20/120/15/25 for
/// station/airport/bridge/tunnel (rail/road tile costs kept as suggested --
/// 2 and 1 -- since they were already small enough not to swamp a route by
/// themselves): a controller review measured
/// `a_served_supply_chain_earns_its_operator_money`
/// (`crates/transport-sim/tests/test_delivery_revenue.rs`) -- two
/// company-owned stations, one ship, a single 200-unit delivery over 16
/// tiles, ticked for 20 economy periods -- clearing only `Money(484)` net of
/// running costs under the existing calibration. At the suggested
/// `MAINTENANCE_PER_STATION = 20`, two stations over 20 periods alone would
/// cost `2 * 20 * 20 = Money(800)`, more than triple that surplus, bankrupting
/// a perfectly healthy route. Likewise
/// `test_passenger_bus_service_between_towns`
/// (`crates/transport-sim/tests/test_road_vehicles.rs`) -- 2 road stops + 5
/// road tiles, ticked across exactly one period boundary -- clears only
/// `Money(38)` net; at the suggested station cost, `2 * 20 = Money(40)` from
/// stations alone (before even counting the road tiles) would already erase
/// it.
///
/// These values are the suggested station/airport/bridge/tunnel figures
/// divided by 4 (rounded to the nearest whole unit), which preserves their
/// relative order (airport costliest, then tunnel, then station, then
/// bridge, then track) while leaving both routes above comfortably
/// profitable: two stations now cost `2 * 5 * 20 = Money(200)` over the same
/// 20 periods (leaving `Money(284)` of the `Money(484)` surplus), and the bus
/// stop pair plus five road tiles cost `2 * 5 + 5 * 1 = Money(15)` against the
/// `Money(38)` margin (leaving `Money(23)`).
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

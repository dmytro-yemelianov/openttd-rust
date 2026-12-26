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

/// Prices of OpenTTD without inflation, at medium construction and vehicle costs
/// (`table/pricebase.h`, after `RecomputePrices`). `tests/oracle/build_prices.tsv` checks them.
pub const PRICE_RAIL_PIECE: i64 = 100;
pub const PRICE_ROAD_PIECE: i64 = 95;
pub const PRICE_SIGNAL: i64 = 65;
pub const PRICE_ROAD_STOP: i64 = 200;
/// A tile of a rail station: the station and one platform length. The track under it is extra.
pub const PRICE_RAIL_STATION: i64 = 380;
pub const PRICE_DOCK: i64 = 350;
pub const PRICE_AIRPORT_TILE: i64 = 600;
pub const PRICE_BRIDGE: i64 = 275;
pub const PRICE_TUNNEL: i64 = 450;

/// Monthly upkeep prices (`Price::Infrastructure*`), before the scaling in `costs::infrastructure_maintenance`.
pub const UPKEEP_RAIL: i64 = 10;
pub const UPKEEP_ROAD: i64 = 10;
pub const UPKEEP_STATION: i64 = 100;
pub const UPKEEP_AIRPORT: i64 = 5_000;

/// `RoadTypeInfo::maintenance_multiplier` of a plain road.
pub const ROAD_UPKEEP_FACTOR: i64 = 16;

/// Track pieces that count for each tile of a bridge or tunnel (`TUNNELBRIDGE_TRACKBIT_FACTOR`).
pub const TUNNEL_BRIDGE_PIECES: u32 = 4;

/// The middle of a tunnel gets dearer with each tile: by an eighth at first, and by half as much
/// again from this many tiles on, then from twice as many, and so on (`CmdBuildTunnel`).
pub const TUNNEL_FIRST_BUMP: u32 = 25;
pub const TUNNEL_FIRST_SHIFT: u32 = 3;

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

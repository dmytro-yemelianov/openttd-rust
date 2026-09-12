//! Every economy coefficient, in one place.
//!
//! Rule modules must not contain numeric literals beyond 0 and 1; they read
//! from here so the economy can be retuned without touching logic.

/// Divisor applied to raw revenue products to bring them into money units.
///
/// Task 3's integration test drives a 40 unit, 60 tile, promptly (45 tick)
/// delivered haul with an explicit `payment_factor` of 120 (not the Task 1
/// default of 150) and asserts it beats the 400 the old flat `count * 10`
/// stub paid for the same delivery. At 1_000 that haul pays only 374 -
/// below the floor - because 120 is lower than the default this divisor was
/// originally calibrated against. Retuned to 900 so the same haul pays 416.
/// A cargo left at every Task-1 default (payment_factor 150) pays
/// correspondingly more (520 for that same haul) rather than less.
pub const REVENUE_SCALE_DIVISOR: i64 = 900;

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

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
        .saturating_mul(tuning::PERCENT_BASE - penalty)
        .saturating_div(tuning::PERCENT_BASE);

    let raw = (count as i64)
        .saturating_mul(distance)
        .saturating_mul(factor)
        .saturating_mul(percentage)
        .saturating_div(tuning::PERCENT_BASE)
        .saturating_mul(decay)
        .saturating_div(tuning::PERMILLE_BASE)
        .saturating_div(tuning::REVENUE_SCALE_DIVISOR);

    Money(raw.max(tuning::MIN_DELIVERY_REVENUE))
}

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

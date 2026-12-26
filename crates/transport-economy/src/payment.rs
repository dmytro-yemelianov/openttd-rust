//! Delivery revenue, ported from OpenTTD.

use crate::tuning;
use serde::{Deserialize, Serialize};
use transport_types::unit::Money;
use transport_types::CargoType;

/// What a cargo pays, before inflation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CargoPaymentParams {
    /// `CargoSpec::initial_payment`.
    pub initial_payment: u16,
    /// `CargoSpec::transit_periods`: the periods without a loss, then those until the loss doubles.
    pub transit_periods: [u8; 2],
}

impl CargoPaymentParams {
    /// The price of a cargo of the temperate climate (`_default_cargo` in OpenTTD's `table/cargo_const.h`).
    /// `None` for a cargo that does not exist there.
    pub fn of(cargo: CargoType) -> Option<Self> {
        let (initial_payment, transit_periods) = match cargo {
            CargoType::PASSENGERS => (3185, [0, 24]),
            CargoType::COAL => (5916, [7, 255]),
            CargoType::MAIL => (4550, [20, 90]),
            CargoType::OIL => (4437, [25, 255]),
            CargoType::GOODS => (6144, [5, 28]),
            CargoType::GRAIN => (4778, [4, 40]),
            CargoType::WOOD => (5005, [15, 255]),
            CargoType::IRON_ORE => (5120, [9, 255]),
            CargoType::STEEL => (5688, [7, 255]),
            _ => return None,
        };
        Some(Self { initial_payment, transit_periods })
    }
}

/// Share of the payment that is left after `periods` in transit, in 1/16 of OpenTTD's time factor
/// (at most 255 * 16). Constant at first, then falling by 1 and by 2 per period, then as 1/x.
fn time_factor(periods: u32, transit_periods: [u8; 2]) -> i64 {
    const MIN: i64 = 31;
    const MAX: i64 = 255;
    const FRAC: i64 = 16;
    let [first, second] = transit_periods.map(i64::from);
    let over_first = (i64::from(periods) - first).max(0);
    let over_second = (over_first - second).max(0);
    let over_max = if second > MAX - MIN {
        over_first - (MAX - MIN)
    } else {
        2 * over_first - second - (MAX - MIN)
    };
    if over_max > 0 {
        (2 * MIN * FRAC * FRAC / (over_max + 2 * FRAC)).max(1)
    } else {
        (MAX - over_first - over_second).max(MIN) * FRAC
    }
}

/// Income for `pieces` units carried over `distance` tiles in `periods` transit periods.
/// C++: economy.cpp GetTransportedGoodsIncome
///
/// Two deliberate differences: huge products saturate where OpenTTD wraps at 32 bits, and there is no NewGRF callback.
pub fn transported_goods_income(pieces: u32, distance: u32, periods: u32, cargo: CargoPaymentParams) -> Money {
    let product = i64::from(distance)
        .saturating_mul(time_factor(periods, cargo.transit_periods))
        .saturating_mul(i64::from(pieces))
        .saturating_mul(i64::from(cargo.initial_payment));
    Money(product >> 25)
}

/// Revenue for delivering `count` units that travelled `distance` tiles in `transit_ticks` ticks.
///
/// Non-decreasing in `count` and `distance`, non-increasing in `transit_ticks`, never negative. A small delivery
/// over a short distance can pay nothing, as in OpenTTD.
pub fn delivery_revenue(count: u32, distance: u32, transit_ticks: u32, cargo: CargoPaymentParams) -> Money {
    transported_goods_income(count, distance, transit_ticks / tuning::CARGO_AGING_TICKS, cargo)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coal() -> CargoPaymentParams {
        CargoPaymentParams::of(CargoType::COAL).unwrap()
    }

    #[test]
    fn zero_count_pays_nothing() {
        assert_eq!(delivery_revenue(0, 40, 60, coal()), Money::ZERO);
    }

    #[test]
    fn a_transit_period_is_185_ticks() {
        // Coal loses nothing for 7 periods.
        let ticks = 8 * tuning::CARGO_AGING_TICKS;
        let fresh = delivery_revenue(100, 100, 0, coal());
        assert_eq!(delivery_revenue(100, 100, ticks - 1, coal()), fresh);
        assert!(delivery_revenue(100, 100, ticks, coal()) < fresh);
    }

    #[test]
    fn longer_distance_pays_more() {
        assert!(delivery_revenue(30, 100, 60, coal()) > delivery_revenue(30, 10, 60, coal()));
    }

    #[test]
    fn a_cargo_that_does_not_exist_has_no_price() {
        assert_eq!(CargoPaymentParams::of(CargoType(200)), None);
    }
}

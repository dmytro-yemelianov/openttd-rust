use proptest::prelude::*;
use transport_economy::{delivery_revenue, CargoPaymentParams};
use transport_types::unit::Money;

fn any_params() -> impl Strategy<Value = CargoPaymentParams> {
    (any::<u16>(), any::<[u8; 2]>()).prop_map(|(initial_payment, transit_periods)| CargoPaymentParams {
        initial_payment,
        transit_periods,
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
    fn revenue_is_non_decreasing_in_distance(
        count in 0u32..100_000,
        distance in 0u32..5_000,
        extra in 0u32..5_000,
        transit in 0u32..1_000_000,
        cargo in any_params(),
    ) {
        let near = delivery_revenue(count, distance, transit, cargo);
        let far = delivery_revenue(count, distance + extra, transit, cargo);
        prop_assert!(far >= near);
    }
}

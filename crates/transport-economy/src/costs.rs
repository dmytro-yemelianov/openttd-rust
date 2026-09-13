//! Running costs, purchase prices and maintenance.

use crate::tuning;
use transport_types::enum_::VehicleKind;
use transport_types::unit::Money;

fn mode_permille(kind: VehicleKind) -> Option<i64> {
    match kind {
        VehicleKind::Train => Some(tuning::RUNNING_COST_PERMILLE_TRAIN),
        VehicleKind::RoadVehicle => Some(tuning::RUNNING_COST_PERMILLE_ROAD),
        VehicleKind::Ship => Some(tuning::RUNNING_COST_PERMILLE_SHIP),
        VehicleKind::Aircraft => Some(tuning::RUNNING_COST_PERMILLE_AIRCRAFT),
        // Effects and disasters are not owned assets and cost nothing to run.
        VehicleKind::Effect | VehicleKind::Disaster => None,
    }
}

/// Cost of running one vehicle for one economy period.
///
/// Non-decreasing in `age_periods` up to the cap; at least
/// [`tuning::MIN_RUNNING_COST`] for any real transport vehicle.
pub fn running_cost(kind: VehicleKind, engine_running_cost: Money, age_periods: u32) -> Money {
    let Some(mode) = mode_permille(kind) else {
        return Money::ZERO;
    };

    let base = engine_running_cost.0.max(tuning::MIN_RUNNING_COST);
    let surcharge = (age_periods as i64)
        .saturating_mul(tuning::RUNNING_COST_AGE_SURCHARGE_PERMILLE)
        .min(tuning::RUNNING_COST_AGE_SURCHARGE_CAP_PERMILLE);

    let cost = base
        .saturating_mul(mode)
        .saturating_div(1_000)
        .saturating_mul(1_000 + surcharge)
        .saturating_div(1_000);

    Money(cost.max(tuning::MIN_RUNNING_COST))
}

#[cfg(test)]
mod tests {
    use super::*;
    use transport_types::enum_::VehicleKind;
    use transport_types::unit::Money;

    #[test]
    fn aircraft_cost_more_to_run_than_road_vehicles() {
        let air = running_cost(VehicleKind::Aircraft, Money(100), 0);
        let road = running_cost(VehicleKind::RoadVehicle, Money(100), 0);
        assert!(air > road);
    }

    #[test]
    fn older_vehicles_cost_more() {
        let new = running_cost(VehicleKind::Train, Money(100), 0);
        let old = running_cost(VehicleKind::Train, Money(100), 50);
        assert!(old > new);
    }

    #[test]
    fn age_surcharge_is_capped() {
        // The cap (1000 permille) is reached at 250 periods: 250 * 4 = 1000.
        let capped = running_cost(VehicleKind::Train, Money(100), 250);
        let ancient = running_cost(VehicleKind::Train, Money(100), 100_000);
        assert_eq!(capped, ancient);
    }

    #[test]
    fn a_vehicle_always_costs_something_to_run() {
        assert!(running_cost(VehicleKind::Ship, Money::ZERO, 0) >= Money(1));
    }

    #[test]
    fn non_transport_kinds_are_free() {
        assert_eq!(running_cost(VehicleKind::Effect, Money(500), 10), Money::ZERO);
        assert_eq!(running_cost(VehicleKind::Disaster, Money(500), 10), Money::ZERO);
    }
}

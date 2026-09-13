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

/// Book value of a vehicle after `age_periods`, floored at
/// [`tuning::DEPRECIATION_FLOOR_PERMILLE`] of its purchase price.
///
/// Non-increasing in `age_periods`; never negative.
pub fn depreciated_value(purchase_price: Money, age_periods: u32) -> Money {
    let lost = (age_periods as i64).saturating_mul(tuning::DEPRECIATION_PER_PERIOD_PERMILLE);
    let retained = (1_000 - lost).max(tuning::DEPRECIATION_FLOOR_PERMILLE);
    Money(
        purchase_price
            .0
            .max(0)
            .saturating_mul(retained)
            .saturating_div(1_000),
    )
}

/// Cash recovered from selling a vehicle: its book value less the dealer's cut.
pub fn resale_value(purchase_price: Money, age_periods: u32) -> Money {
    let book = depreciated_value(purchase_price, age_periods);
    Money(
        book.0
            .saturating_mul(tuning::RESALE_PERMILLE)
            .saturating_div(1_000),
    )
}

/// How much infrastructure one company owns, for maintenance purposes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InfrastructureCounts {
    pub rail_tiles: u32,
    pub road_tiles: u32,
    pub stations: u32,
    pub airports: u32,
    pub bridges: u32,
    pub tunnels: u32,
}

/// Maintenance owed for one period. Non-decreasing in every count; never
/// negative.
pub fn infrastructure_maintenance(counts: InfrastructureCounts) -> Money {
    let total = (counts.rail_tiles as i64).saturating_mul(tuning::MAINTENANCE_PER_RAIL_TILE)
        + (counts.road_tiles as i64).saturating_mul(tuning::MAINTENANCE_PER_ROAD_TILE)
        + (counts.stations as i64).saturating_mul(tuning::MAINTENANCE_PER_STATION)
        + (counts.airports as i64).saturating_mul(tuning::MAINTENANCE_PER_AIRPORT)
        + (counts.bridges as i64).saturating_mul(tuning::MAINTENANCE_PER_BRIDGE)
        + (counts.tunnels as i64).saturating_mul(tuning::MAINTENANCE_PER_TUNNEL);
    Money(total)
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

    #[test]
    fn a_new_vehicle_is_worth_its_purchase_price() {
        assert_eq!(depreciated_value(Money(10_000), 0), Money(10_000));
    }

    #[test]
    fn value_falls_with_age() {
        let young = depreciated_value(Money(10_000), 10);
        let old = depreciated_value(Money(10_000), 60);
        assert!(old < young);
    }

    #[test]
    fn value_never_falls_below_the_floor() {
        let ancient = depreciated_value(Money(10_000), 1_000_000);
        assert_eq!(ancient, Money(2_000));
    }

    #[test]
    fn resale_is_less_than_book_value() {
        let book = depreciated_value(Money(10_000), 20);
        let resale = resale_value(Money(10_000), 20);
        assert!(resale < book);
        assert!(resale > Money::ZERO);
    }

    #[test]
    fn an_empty_network_costs_nothing_to_maintain() {
        assert_eq!(
            infrastructure_maintenance(InfrastructureCounts::default()),
            Money::ZERO
        );
    }

    #[test]
    fn maintenance_grows_with_the_network() {
        let small = InfrastructureCounts {
            rail_tiles: 10,
            ..InfrastructureCounts::default()
        };
        let large = InfrastructureCounts {
            rail_tiles: 100,
            ..InfrastructureCounts::default()
        };
        assert!(infrastructure_maintenance(large) > infrastructure_maintenance(small));
    }

    #[test]
    fn an_airport_costs_more_than_a_station() {
        let airport = InfrastructureCounts {
            airports: 1,
            ..InfrastructureCounts::default()
        };
        let station = InfrastructureCounts {
            stations: 1,
            ..InfrastructureCounts::default()
        };
        assert!(infrastructure_maintenance(airport) > infrastructure_maintenance(station));
    }
}

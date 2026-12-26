//! Running costs, purchase prices, maintenance and construction.

use crate::tuning;
use transport_types::aviation::AirportType;
use transport_types::bridge_tunnel::BridgeType;
use transport_types::enum_::VehicleKind;
use transport_types::unit::Money;

/// Cost of running one vehicle for one economy period, from its yearly running cost.
///
/// OpenTTD charges `yearly * running ticks / ticks per year` (`RoadVehicle::OnNewEconomyDay` and its siblings), at any
/// age. At least [`tuning::MIN_RUNNING_COST`] for any real transport vehicle.
pub fn running_cost(kind: VehicleKind, yearly: Money) -> Money {
    match kind {
        VehicleKind::Train | VehicleKind::RoadVehicle | VehicleKind::Ship | VehicleKind::Aircraft => {}
        // Effects and disasters are not owned assets and cost nothing to run.
        VehicleKind::Effect | VehicleKind::Disaster => return Money::ZERO,
    }
    let cost = yearly.0.saturating_mul(tuning::TICKS_PER_PERIOD.into()) / i64::from(tuning::TICKS_PER_YEAR);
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

/// A thing that can be built, for costing purposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstructionKind {
    RailTile,
    RoadTile,
    Station,
    Bridge {
        length: u32,
        bridge_type: BridgeType,
    },
    Tunnel {
        length: u32,
    },
    Airport {
        airport_type: AirportType,
    },
}

/// Per-tile cost for one span tile of the given bridge type. No catch-all
/// arm: a new `BridgeType` variant must be priced explicitly here.
fn bridge_cost_per_tile(bridge_type: BridgeType) -> i64 {
    match bridge_type {
        BridgeType::Wooden => tuning::COST_BRIDGE_WOODEN_PER_TILE,
        BridgeType::SteelGirder => tuning::COST_BRIDGE_STEEL_GIRDER_PER_TILE,
        BridgeType::Suspension => tuning::COST_BRIDGE_SUSPENSION_PER_TILE,
        BridgeType::TubularSilicon => tuning::COST_BRIDGE_TUBULAR_SILICON_PER_TILE,
    }
}

/// Capital cost for the given airport class. No catch-all arm: a new
/// `AirportType` variant must be priced explicitly here.
fn airport_cost(airport_type: AirportType) -> i64 {
    match airport_type {
        AirportType::SmallAirfield => tuning::COST_AIRPORT_SMALL,
        AirportType::CityAirport => tuning::COST_AIRPORT_CITY,
        AirportType::MetropolitanAirport => tuning::COST_AIRPORT_METRO,
        AirportType::Heliport => tuning::COST_AIRPORT_HELIPORT,
    }
}

/// One-off cost of building something. Always strictly positive: nothing in
/// this simulation is free to build.
///
/// `length` fields count tiles actually charged for (e.g. the full ramp-to-ramp
/// tile span of a bridge, or the full portal-to-portal tile span of a
/// tunnel), matching what the command handlers already summed before this
/// table existed. A `length` of 0 is treated as 1: even a nominally
/// zero-length tunnel is still a bored portal pair, so it is never free.
pub fn construction_cost(kind: ConstructionKind) -> Money {
    let cost = match kind {
        ConstructionKind::RailTile => tuning::COST_RAIL_TILE,
        ConstructionKind::RoadTile => tuning::COST_ROAD_TILE,
        ConstructionKind::Station => tuning::COST_STATION,
        ConstructionKind::Bridge {
            length,
            bridge_type,
        } => (length.max(1) as i64).saturating_mul(bridge_cost_per_tile(bridge_type)),
        ConstructionKind::Tunnel { length } => {
            (length.max(1) as i64).saturating_mul(tuning::COST_TUNNEL_PER_TILE)
        }
        ConstructionKind::Airport { airport_type } => airport_cost(airport_type),
    };
    Money(cost.max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use transport_types::enum_::VehicleKind;
    use transport_types::unit::Money;

    #[test]
    fn a_month_costs_a_share_of_the_yearly_running_cost() {
        // MPS Regal Bus, 568 a year: 568 * 30 * 74 / (365 * 74) = 46, whatever the kind.
        assert_eq!(running_cost(VehicleKind::RoadVehicle, Money(568)), Money(46));
        assert_eq!(running_cost(VehicleKind::Aircraft, Money(568)), Money(46));
    }

    #[test]
    fn a_vehicle_always_costs_something_to_run() {
        assert!(running_cost(VehicleKind::Ship, Money::ZERO) >= Money(1));
    }

    #[test]
    fn non_transport_kinds_are_free() {
        assert_eq!(running_cost(VehicleKind::Effect, Money(500)), Money::ZERO);
        assert_eq!(running_cost(VehicleKind::Disaster, Money(500)), Money::ZERO);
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

    use transport_types::aviation::AirportType;
    use transport_types::bridge_tunnel::BridgeType;

    #[test]
    fn a_longer_bridge_costs_more() {
        let short = construction_cost(ConstructionKind::Bridge {
            length: 3,
            bridge_type: BridgeType::SteelGirder,
        });
        let long = construction_cost(ConstructionKind::Bridge {
            length: 12,
            bridge_type: BridgeType::SteelGirder,
        });
        assert!(long > short);
    }

    #[test]
    fn a_suspension_bridge_costs_more_than_a_wooden_one() {
        let wooden = construction_cost(ConstructionKind::Bridge {
            length: 6,
            bridge_type: BridgeType::Wooden,
        });
        let suspension = construction_cost(ConstructionKind::Bridge {
            length: 6,
            bridge_type: BridgeType::Suspension,
        });
        assert!(suspension > wooden);
    }

    #[test]
    fn a_tunnel_costs_more_than_a_bridge_of_the_same_length() {
        let bridge = construction_cost(ConstructionKind::Bridge {
            length: 8,
            bridge_type: BridgeType::SteelGirder,
        });
        let tunnel = construction_cost(ConstructionKind::Tunnel { length: 8 });
        assert!(tunnel > bridge);
    }

    #[test]
    fn airport_cost_rises_with_class() {
        let small = construction_cost(ConstructionKind::Airport {
            airport_type: AirportType::SmallAirfield,
        });
        let metro = construction_cost(ConstructionKind::Airport {
            airport_type: AirportType::MetropolitanAirport,
        });
        assert!(metro > small);
    }

    #[test]
    fn every_construction_costs_something() {
        assert!(construction_cost(ConstructionKind::RailTile) > Money::ZERO);
        assert!(construction_cost(ConstructionKind::RoadTile) > Money::ZERO);
        assert!(construction_cost(ConstructionKind::Station) > Money::ZERO);
        assert!(
            construction_cost(ConstructionKind::Tunnel { length: 0 }) > Money::ZERO,
            "a zero-length tunnel is still a portal pair"
        );
    }
}

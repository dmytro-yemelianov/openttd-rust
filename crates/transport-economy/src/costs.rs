//! Running costs, purchase prices, maintenance and construction.

use crate::tuning;
use transport_types::aviation::AirportType;
use transport_types::bridge_tunnel::{BridgeType, TransportMode};
use transport_types::enum_::VehicleKind;
use transport_types::rail::RailType;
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

/// What a vehicle bought for `price` is worth, and sells for, after `age_days`: it loses 1/256 every 8 days.
///
/// C++: vehicle.cpp DecreaseVehicleValue
pub fn vehicle_value(price: Money, age_days: u32) -> Money {
    let mut value = price.0.max(0);
    for _ in 0..age_days / 8 {
        let lost = value >> 8;
        if lost == 0 {
            break;
        }
        value -= lost;
    }
    Money(value)
}

/// What one company owns, in the pieces that OpenTTD counts for the upkeep (`CompanyInfrastructure`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InfrastructureCounts {
    /// Track pieces of each [`RailType`]
    pub rail_pieces: [u32; 4],
    /// Signals; one for each direction it shows
    pub signals: u32,
    /// Road pieces: a straight road tile has two
    pub road_pieces: u32,
    /// Tiles of stations other than airports
    pub station_tiles: u32,
    /// Sum of `AirportSpec::maintenance_cost`
    pub airport_factor: u32,
}

impl InfrastructureCounts {
    pub fn add_airport(&mut self, airport_type: AirportType) {
        self.airport_factor = self.airport_factor.saturating_add(airport_spec(airport_type).1);
    }

    pub fn add_rail(&mut self, rail_type: RailType, pieces: u32) {
        let count = &mut self.rail_pieces[rail_type as usize];
        *count = count.saturating_add(pieces);
    }
}

/// `RailTypeInfo::cost_multiplier`, and `maintenance_multiplier`, which is the same (`table/railtypes.h`).
fn rail_factor(rail_type: usize) -> i64 {
    [8, 12, 16, 24][rail_type]
}

/// Price without the terrain, and `maintenance_cost`: `table/airport_defaults.h`.
fn airport_spec(airport_type: AirportType) -> (i64, u32) {
    let (tiles, upkeep) = match airport_type {
        AirportType::SmallAirfield => (4 * 3, 7),
        AirportType::CityAirport => (6 * 6, 24),
        AirportType::MetropolitanAirport => (6 * 6, 28),
        AirportType::Heliport => (1, 4),
    };
    (tiles * tuning::PRICE_AIRPORT_TILE, upkeep)
}

/// Square root, rounded to the nearest integer.
///
/// C++: core/math_func.cpp IntSqrt
fn rounded_sqrt(n: i64) -> i64 {
    let root = n.max(0).isqrt();
    root + i64::from(n - root * root > root)
}

/// Upkeep of a network for one month. It grows faster than the network: large ones cost more per piece.
///
/// OpenTTD charges it only with the setting `economy.infrastructure_maintenance`; here it is always on.
///
/// C++: economy.cpp CompaniesGenStatistics
pub fn infrastructure_maintenance(counts: InfrastructureCounts) -> Money {
    let scaled = |price: i64, pieces: i64, total: i64, shift: u32| {
        price.saturating_mul(pieces).saturating_mul(1 + rounded_sqrt(total)) >> shift
    };
    let rail_total = counts.rail_pieces.iter().map(|&n| i64::from(n)).sum();
    let mut cost: i64 = 0;
    for (rail_type, &pieces) in counts.rail_pieces.iter().enumerate() {
        cost += scaled(tuning::UPKEEP_RAIL * rail_factor(rail_type), pieces.into(), rail_total, 11);
    }
    let (signals, road, stations) = (counts.signals.into(), counts.road_pieces.into(), counts.station_tiles.into());
    cost += scaled(tuning::UPKEEP_RAIL * 15, signals, signals, 8);
    cost += scaled(tuning::UPKEEP_ROAD * tuning::ROAD_UPKEEP_FACTOR, road, road, 12);
    cost += scaled(tuning::UPKEEP_STATION, stations, stations, 7);
    cost += (tuning::UPKEEP_AIRPORT * i64::from(counts.airport_factor)) >> 3;
    Money(cost)
}

/// A thing that can be built, for costing purposes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstructionKind {
    /// One track piece
    RailTile { rail_type: RailType },
    /// One road piece; a straight road tile has two
    RoadTile,
    Signal,
    /// A bus stop or a truck bay
    RoadStop,
    /// A station tile on land, with its track
    Station,
    /// A station tile on water
    Dock,
    /// `length` counts every tile, both ramps too
    Bridge { length: u32, bridge_type: BridgeType, mode: TransportMode },
    /// `length` counts every tile, both portals too
    Tunnel { length: u32, mode: TransportMode },
    Airport { airport_type: AirportType },
}

/// How the price of a bridge grows with its length.
///
/// C++: tunnelbridge_cmd.cpp CalcBridgeLenCostFactor
fn bridge_length_factor(length: u32) -> i64 {
    if length < 2 {
        return length.into();
    }
    let (mut left, mut factor, mut delta) = (i64::from(length) - 2, 2, 1);
    while left > 0 {
        let step = left.min(delta);
        factor += step * delta;
        left -= step;
        delta += 1;
    }
    factor
}

/// Price of a bridge without the track on it. `length` counts both ramps.
///
/// C++: tunnelbridge_cmd.cpp CmdBuildBridge
pub fn bridge_price(length: u32, bridge_type: BridgeType) -> Money {
    // `BridgeSpec::price` of the wooden, steel girder, steel suspension and tubular bridge (`table/bridge_land.h`)
    let factor = match bridge_type {
        BridgeType::Wooden => 80,
        BridgeType::SteelGirder => 144,
        BridgeType::Suspension => 185,
        BridgeType::TubularSilicon => 255,
    };
    Money((bridge_length_factor(length) * tuning::PRICE_BRIDGE * factor) >> 8)
}

/// Price of a tunnel without the track in it. `length` counts both portals.
///
/// C++: tunnelbridge_cmd.cpp CmdBuildTunnel
fn tunnel_price(length: u32) -> i64 {
    let (mut cost, mut shift, mut bump) = (0i64, tuning::TUNNEL_FIRST_SHIFT, tuning::TUNNEL_FIRST_BUMP);
    for tile in 1..=length.saturating_sub(2) {
        if tile == bump {
            shift += 1;
            bump *= 2;
        }
        cost = cost.saturating_add(tuning::PRICE_TUNNEL);
        cost = cost.saturating_add(cost >> shift);
    }
    cost.saturating_add(2 * tuning::PRICE_TUNNEL)
}

/// Price of the track or road along a bridge or tunnel.
fn track_price(length: u32, mode: TransportMode) -> i64 {
    let per_tile = match mode {
        TransportMode::Rail => tuning::PRICE_RAIL_PIECE,
        TransportMode::Road => 2 * tuning::PRICE_ROAD_PIECE,
    };
    i64::from(length) * per_tile
}

/// One-off cost of building something, without clearing or shaping the land. Always positive.
pub fn construction_cost(kind: ConstructionKind) -> Money {
    let cost = match kind {
        ConstructionKind::RailTile { rail_type } => (tuning::PRICE_RAIL_PIECE * rail_factor(rail_type as usize)) >> 3,
        ConstructionKind::RoadTile => tuning::PRICE_ROAD_PIECE,
        ConstructionKind::Signal => tuning::PRICE_SIGNAL,
        ConstructionKind::RoadStop => tuning::PRICE_ROAD_STOP,
        ConstructionKind::Station => tuning::PRICE_RAIL_STATION + tuning::PRICE_RAIL_PIECE,
        ConstructionKind::Dock => tuning::PRICE_DOCK,
        ConstructionKind::Bridge { length, bridge_type, mode } => {
            bridge_price(length, bridge_type).0 + track_price(length, mode)
        }
        ConstructionKind::Tunnel { length, mode } => tunnel_price(length).saturating_add(track_price(length, mode)),
        ConstructionKind::Airport { airport_type } => airport_spec(airport_type).0,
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
        assert_eq!(vehicle_value(Money(10_000), 0), Money(10_000));
        assert_eq!(vehicle_value(Money(10_000), 7), Money(10_000));
    }

    #[test]
    fn value_falls_with_age() {
        let young = vehicle_value(Money(10_000), 300);
        let old = vehicle_value(Money(10_000), 1_800);
        assert!(old < young);
    }

    /// 255 >> 8 is nothing, so the last 255 are never lost.
    #[test]
    fn value_never_falls_below_the_floor() {
        let ancient = vehicle_value(Money(10_000), u32::MAX);
        assert_eq!(ancient, Money(255));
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
            rail_pieces: [10, 0, 0, 0],
            ..InfrastructureCounts::default()
        };
        let large = InfrastructureCounts {
            rail_pieces: [100, 0, 0, 0],
            ..InfrastructureCounts::default()
        };
        assert!(infrastructure_maintenance(large) > infrastructure_maintenance(small));
    }

    #[test]
    fn an_airport_costs_more_than_a_station() {
        let airport = InfrastructureCounts {
            airport_factor: 4,
            ..InfrastructureCounts::default()
        };
        let station = InfrastructureCounts {
            station_tiles: 1,
            ..InfrastructureCounts::default()
        };
        assert!(infrastructure_maintenance(airport) > infrastructure_maintenance(station));
    }

    use transport_types::aviation::AirportType;

    #[test]
    fn a_longer_bridge_costs_more() {
        let short = construction_cost(ConstructionKind::Bridge {
            length: 3,
            bridge_type: BridgeType::SteelGirder,
            mode: TransportMode::Rail,
        });
        let long = construction_cost(ConstructionKind::Bridge {
            length: 12,
            bridge_type: BridgeType::SteelGirder,
            mode: TransportMode::Rail,
        });
        assert!(long > short);
    }

    #[test]
    fn a_suspension_bridge_costs_more_than_a_wooden_one() {
        let wooden = construction_cost(ConstructionKind::Bridge {
            length: 6,
            bridge_type: BridgeType::Wooden,
            mode: TransportMode::Rail,
        });
        let suspension = construction_cost(ConstructionKind::Bridge {
            length: 6,
            bridge_type: BridgeType::Suspension,
            mode: TransportMode::Rail,
        });
        assert!(suspension > wooden);
    }

    #[test]
    fn a_tunnel_costs_more_than_a_bridge_of_the_same_length() {
        let bridge = construction_cost(ConstructionKind::Bridge {
            length: 8,
            bridge_type: BridgeType::SteelGirder,
            mode: TransportMode::Rail,
        });
        let tunnel = construction_cost(ConstructionKind::Tunnel { length: 8, mode: TransportMode::Rail });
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
        assert!(construction_cost(ConstructionKind::RailTile { rail_type: RailType::Normal }) > Money::ZERO);
        assert!(construction_cost(ConstructionKind::RoadTile) > Money::ZERO);
        assert!(construction_cost(ConstructionKind::Station) > Money::ZERO);
        assert!(
            construction_cost(ConstructionKind::Tunnel { length: 0, mode: TransportMode::Rail }) > Money::ZERO,
            "a zero-length tunnel is still a portal pair"
        );
    }
}

//! Replays building prices and monthly upkeep of the real OpenTTD (`tools/port/oracle/record_game.sh`).

use transport_economy::costs::{
    bridge_price, construction_cost, infrastructure_maintenance, ConstructionKind, InfrastructureCounts,
};
use transport_types::aviation::AirportType;
use transport_types::bridge_tunnel::{BridgeType, TransportMode};
use transport_types::rail::RailType;

/// The rows of a trace, split at spaces.
fn rows(name: &str) -> Vec<Vec<String>> {
    let path = format!("{}/../../tests/oracle/{name}.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let rows: Vec<Vec<String>> =
        text.lines().filter(|l| !l.starts_with('#')).map(|l| l.split(' ').map(String::from).collect()).collect();
    assert!(!rows.is_empty(), "{path} holds no cases");
    rows
}

fn number(cell: &str) -> i64 {
    cell.parse().unwrap_or_else(|e| panic!("{cell}: {e}"))
}

/// The single price of that name in `build_prices`.
fn price(name: &str) -> i64 {
    let found: Vec<i64> = rows("build_prices").iter().filter(|r| r[0] == name).map(|r| number(&r[1])).collect();
    assert_eq!(found.len(), 1, "{name}");
    found[0]
}

#[test]
fn pieces_and_stations_have_the_price_of_openttd() {
    let cost = |kind| construction_cost(kind).0;
    for (id, rail_type) in [RailType::Normal, RailType::Electrified, RailType::Monorail].into_iter().enumerate() {
        assert_eq!(cost(ConstructionKind::RailTile { rail_type }), price(&format!("rail_type_{id}")), "{rail_type:?}");
    }
    assert_eq!(cost(ConstructionKind::RoadTile), price("road"));
    assert_eq!(cost(ConstructionKind::Signal), price("signal"));
    assert_eq!(cost(ConstructionKind::RoadStop), price("bus_stop"));
    assert_eq!(cost(ConstructionKind::RoadStop), price("truck_stop"));
    assert_eq!(cost(ConstructionKind::Dock), price("dock"));
    // The game adds the track under a platform to the price of the station.
    assert_eq!(cost(ConstructionKind::Station), price("rail_station") + price("rail"));
}

#[test]
fn airports_have_the_price_and_upkeep_of_openttd() {
    for (airport_type, name) in [
        (AirportType::SmallAirfield, "small"),
        (AirportType::CityAirport, "large"),
        (AirportType::MetropolitanAirport, "metropolitan"),
        (AirportType::Heliport, "heliport"),
    ] {
        assert_eq!(construction_cost(ConstructionKind::Airport { airport_type }).0, price(&format!("airport_{name}")));
        let mut counts = InfrastructureCounts::default();
        counts.add_airport(airport_type);
        assert_eq!(infrastructure_maintenance(counts).0, price(&format!("airport_upkeep_{name}")), "{name}");
    }
}

#[test]
fn bridges_have_the_price_of_openttd() {
    let mut checked = 0;
    for row in rows("bridge_prices") {
        let bridge_type = match number(&row[0]) {
            0 => BridgeType::Wooden,
            2 => BridgeType::SteelGirder,
            4 => BridgeType::Suspension,
            10 => BridgeType::TubularSilicon,
            _ => continue,
        };
        assert_eq!(bridge_price(number(&row[1]) as u32, bridge_type).0, number(&row[2]), "{row:?}");
        checked += 1;
    }
    assert_eq!(checked, 4 * 9);
}

#[test]
fn rail_tunnels_have_the_price_of_openttd() {
    for row in rows("tunnel_prices") {
        let kind = ConstructionKind::Tunnel { length: number(&row[0]) as u32, mode: TransportMode::Rail };
        assert_eq!(construction_cost(kind).0, number(&row[1]), "{row:?}");
    }
}

#[test]
fn monthly_upkeep_is_that_of_openttd() {
    let none = InfrastructureCounts::default;
    for row in rows("upkeep") {
        let pieces = number(&row[1]) as u32;
        let counts = match row[0].as_str() {
            "rail" => InfrastructureCounts { rail_pieces: [pieces, 0, 0, 0], ..none() },
            "signal" | "signal_twoway" => InfrastructureCounts { signals: pieces, ..none() },
            "road" | "before_road_bridge" | "road_bridge_5" => InfrastructureCounts { road_pieces: pieces, ..none() },
            "station" => InfrastructureCounts { station_tiles: pieces, ..none() },
            other => panic!("unknown row {other}"),
        };
        assert_eq!(infrastructure_maintenance(counts).0, number(&row[2]), "{row:?}");
    }
}

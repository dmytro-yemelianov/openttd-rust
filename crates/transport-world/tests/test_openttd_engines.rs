//! Our vehicle models are those that the real OpenTTD sells (`tests/oracle/engine_prices.tsv`).

use transport_world::aviation::AircraftDef;
use transport_world::road::RoadVehicleDef;
use transport_world::train::{TrainEngineDef, TrainWagonDef};

/// price, yearly running cost, speed, capacity, power, weight of the model called `name`.
fn sold(name: &str) -> [i64; 6] {
    let trace = "engine_prices";
    let path = format!("{}/../../tests/oracle/{trace}.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let row = text
        .lines()
        .map(|l| l.splitn(10, ' ').collect::<Vec<_>>())
        .find(|f| f.len() == 10 && f[9] == name)
        .unwrap_or_else(|| panic!("OpenTTD does not sell {name:?}"));
    std::array::from_fn(|i| row[i + 2].parse().unwrap())
}

#[test]
fn road_vehicles() {
    for d in [RoadVehicleDef::default_bus(), RoadVehicleDef::default_truck(), RoadVehicleDef::default_goods_truck()] {
        let ours = [d.cost.0, d.running_cost.0, d.max_speed_kmh.into(), d.capacity.0.into(), d.power_hp.into(), d.weight_empty_tonnes.into()];
        assert_eq!(ours, sold(&d.name), "{}", d.name);
    }
}

#[test]
fn locomotives() {
    for d in [TrainEngineDef::default_steam(), TrainEngineDef::default_diesel(), TrainEngineDef::default_electric()] {
        let [price, running, speed, _, power, weight] = sold(&d.name);
        let ours = [d.cost.0, d.running_cost.0, d.max_speed_kmh.into(), d.power_hp.into(), d.weight_tonnes.into()];
        assert_eq!(ours, [price, running, speed, power, weight], "{}", d.name);
    }
}

#[test]
fn wagons() {
    for d in [TrainWagonDef::passenger_coach(), TrainWagonDef::coal_hopper()] {
        let [price, _, _, capacity, _, weight] = sold(&d.name);
        assert_eq!([d.cost.0, d.capacity.0.into(), d.weight_empty_tonnes.into()], [price, capacity, weight], "{}", d.name);
    }
}

#[test]
fn aircraft() {
    for d in [AircraftDef::default_propeller(), AircraftDef::default_jetliner(), AircraftDef::default_helicopter()] {
        // Scripts see the speed at which aircraft cover the map, a quarter of the one that players see.
        let [price, running, speed, capacity, _, _] = sold(&d.name);
        let ours = [d.cost.0, d.running_cost.0, i64::from(d.max_speed_kmh / 4), d.capacity.into()];
        assert_eq!(ours, [price, running, speed, capacity], "{}", d.name);
    }
}

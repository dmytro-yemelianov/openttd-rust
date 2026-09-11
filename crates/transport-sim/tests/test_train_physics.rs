use transport_types::unit::CargoAmount;
use transport_types::{CargoType, EngineID, TileIndex, Track, VehicleID};
use transport_world::train::{TrainConsist, TrainEngineDef, TrainWagon, TrainWagonDef};

#[test]
fn test_train_engine_specifications() {
    let steam = TrainEngineDef::default_steam();
    let diesel = TrainEngineDef::default_diesel();
    let electric = TrainEngineDef::default_electric();

    assert!(diesel.power_hp > steam.power_hp);
    assert!(electric.power_hp > diesel.power_hp);
    assert!(electric.max_speed_kmh > diesel.max_speed_kmh);
    assert!(diesel.max_speed_kmh > steam.max_speed_kmh);
}

#[test]
fn test_mass_and_cargo_weight_calculations() {
    let engine = TrainEngineDef::default_diesel(); // 120 tonnes
    let mut consist = TrainConsist::new(VehicleID(1), engine, TileIndex::new(5, 5), Track::X);

    assert_eq!(consist.total_mass_tonnes(), 120);

    // Attach 4 empty coal hoppers (18 tonnes each)
    for _ in 0..4 {
        consist.attach_wagon(TrainWagon::new(
            TrainWagonDef::coal_hopper(),
            TileIndex::new(5, 5),
            Track::X,
        ));
    }
    assert_eq!(consist.total_mass_tonnes(), 120 + 4 * 18); // 192 tonnes

    // Load 30 tonnes of coal into each hopper
    for wagon in &mut consist.wagons {
        wagon.cargo.push((CargoType(1), CargoAmount(30)));
    }
    assert_eq!(consist.total_mass_tonnes(), 120 + 4 * 18 + 4 * 30); // 312 tonnes
}

#[test]
fn test_tractive_effort_and_acceleration_physics() {
    let engine = TrainEngineDef::default_diesel();

    // Consist A: Light locomotive alone (120 tonnes)
    let consist_a = TrainConsist::new(VehicleID(1), engine.clone(), TileIndex::new(1, 1), Track::X);

    // Consist B: Heavy freight train with 10 loaded coal hoppers (120 + 10 * 48 = 600 tonnes)
    let mut consist_b = TrainConsist::new(VehicleID(2), engine, TileIndex::new(1, 1), Track::X);
    for _ in 0..10 {
        let mut w = TrainWagon::new(TrainWagonDef::coal_hopper(), TileIndex::new(1, 1), Track::X);
        w.cargo.push((CargoType(1), CargoAmount(30)));
        consist_b.attach_wagon(w);
    }

    let accel_a = consist_a.compute_acceleration_kmh_s(0);
    let accel_b = consist_b.compute_acceleration_kmh_s(0);

    // Light train accelerates significantly faster than heavy train
    assert!(accel_a > accel_b * 3.0, "Light train must accelerate >3x faster than heavy 600t train");
}

#[test]
fn test_slope_grade_resistance_slows_acceleration() {
    let engine = TrainEngineDef::default_diesel();
    let consist = TrainConsist::new(VehicleID(1), engine, TileIndex::new(1, 1), Track::X);

    let flat_accel = consist.compute_acceleration_kmh_s(0);
    let uphill_accel = consist.compute_acceleration_kmh_s(3); // 3% steep grade
    let downhill_accel = consist.compute_acceleration_kmh_s(-3);

    assert!(downhill_accel > flat_accel);
    assert!(flat_accel > uphill_accel);
}

#[test]
fn test_braking_distance_scaling() {
    let engine = TrainEngineDef::default_diesel();
    let mut consist = TrainConsist::new(VehicleID(1), engine, TileIndex::new(1, 1), Track::X);

    consist.speed_kmh = 30;
    let dist_slow = consist.braking_distance_tiles();

    consist.speed_kmh = 160;
    let dist_fast = consist.braking_distance_tiles();

    assert!(dist_fast > dist_slow * 5, "Braking distance must scale quadratically with speed");
}

#[test]
fn test_train_wagon_chain_propagation() {
    let engine = TrainEngineDef::default_steam();
    let mut consist = TrainConsist::new(VehicleID(1), engine, TileIndex::new(5, 5), Track::X);

    // Attach 2 passenger coaches
    consist.attach_wagon(TrainWagon::new(
        TrainWagonDef::passenger_coach(),
        TileIndex::new(4, 5),
        Track::X,
    ));
    consist.attach_wagon(TrainWagon::new(
        TrainWagonDef::passenger_coach(),
        TileIndex::new(3, 5),
        Track::X,
    ));

    assert_eq!(consist.wagons[0].position, TileIndex::new(4, 5));
    assert_eq!(consist.wagons[1].position, TileIndex::new(3, 5));

    // Simulate locomotive stepping to (6, 5)
    let mut prev_pos = TileIndex::new(5, 5);
    let mut prev_track = Track::X;
    for wagon in &mut consist.wagons {
        let temp_pos = wagon.position;
        let temp_track = wagon.track;
        wagon.position = prev_pos;
        wagon.track = prev_track;
        prev_pos = temp_pos;
        prev_track = temp_track;
    }

    // First wagon now on (5, 5), second wagon on (4, 5)
    assert_eq!(consist.wagons[0].position, TileIndex::new(5, 5));
    assert_eq!(consist.wagons[1].position, TileIndex::new(4, 5));
}

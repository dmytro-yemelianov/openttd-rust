use transport_sim::{Command, CommandFailure, CommandResult, CommandSuccess, Simulator};
use transport_types::aviation::{AircraftFlightState, AircraftType, AirportTileElement, AirportType};
use transport_types::enum_::{OrderType, TileKind, VehicleKind};
use transport_types::id::VehicleID;
use transport_types::unit::Money;
use transport_types::{CompanyID, OrderIndex, TileIndex};
use transport_world::map::MapSize;
use transport_world::Company;

fn unwrap_success(result: CommandResult) -> CommandSuccess {
    match result {
        CommandResult::Success(s) => s,
        CommandResult::Failure(f) => panic!("Command unexpectedly failed: {f:?}"),
    }
}

fn unwrap_failure(result: CommandResult) -> CommandFailure {
    match result {
        CommandResult::Success(s) => panic!("Command unexpectedly succeeded: {s:?}"),
        CommandResult::Failure(f) => f,
    }
}

#[test]
fn test_airport_construction_and_tile_encoding() {
    let mut sim = Simulator::new(MapSize::new(64, 64));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "AeroStar Wings".into(), Money(500_000), 0x0000FF),
    );

    // 1. Build SmallAirfield (4x3) at (2, 2)
    let res = sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(2, 2),
        airport_type: AirportType::SmallAirfield,
    });
    let s = unwrap_success(res);
    let (airport_id_small, _station_id_small) = match s {
        CommandSuccess::AirportBuilt { airport_id, station_id } => (airport_id, station_id),
        _ => panic!("Expected AirportBuilt"),
    };

    let ap_small = sim.world.airports.get(&airport_id_small).unwrap();
    assert_eq!(ap_small.airport_type, AirportType::SmallAirfield);
    assert_eq!(ap_small.gate_tiles.len(), 2);
    assert_eq!(ap_small.runway_tiles.len(), 1);
    assert_eq!(ap_small.airport_type.runway_length(), 4);

    // Verify all 12 tiles are mapped and encoded
    for dy in 0..3 {
        for dx in 0..4 {
            let tile = TileIndex::new(2 + dx, 2 + dy);
            assert_eq!(sim.world.tile_to_airport.get(&tile), Some(&airport_id_small));
            let t = sim.world.map.get(tile).unwrap();
            assert_eq!(t.base.kind, TileKind::Airport);
            let info = sim.world.map.get_airport_info(tile).expect("valid airport info");
            assert_eq!(info.airport_type, AirportType::SmallAirfield);
        }
    }

    // 2. Build CityAirport (6x6) at (10, 2)
    let res = sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(10, 2),
        airport_type: AirportType::CityAirport,
    });
    let s = unwrap_success(res);
    let (airport_id_city, _) = match s {
        CommandSuccess::AirportBuilt { airport_id, station_id } => (airport_id, station_id),
        _ => panic!("Expected AirportBuilt"),
    };
    let ap_city = sim.world.airports.get(&airport_id_city).unwrap();
    assert_eq!(ap_city.gate_tiles.len(), 3);
    assert_eq!(ap_city.airport_type.runway_length(), 6);

    // 3. Build MetropolitanAirport (8x6) at (20, 2)
    let res = sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(20, 2),
        airport_type: AirportType::MetropolitanAirport,
    });
    let s = unwrap_success(res);
    let (airport_id_metro, _) = match s {
        CommandSuccess::AirportBuilt { airport_id, station_id } => (airport_id, station_id),
        _ => panic!("Expected AirportBuilt"),
    };
    let ap_metro = sim.world.airports.get(&airport_id_metro).unwrap();
    assert_eq!(ap_metro.gate_tiles.len(), 4);
    assert_eq!(ap_metro.runway_tiles.len(), 2);
    assert_eq!(ap_metro.airport_type.runway_length(), 8);

    // 4. Build Heliport (1x1) at (30, 2)
    let res = sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(30, 2),
        airport_type: AirportType::Heliport,
    });
    let s = unwrap_success(res);
    let (airport_id_heli, _) = match s {
        CommandSuccess::AirportBuilt { airport_id, station_id } => (airport_id, station_id),
        _ => panic!("Expected AirportBuilt"),
    };
    let ap_heli = sim.world.airports.get(&airport_id_heli).unwrap();
    assert_eq!(ap_heli.gate_tiles.len(), 1);
    assert_eq!(ap_heli.runway_tiles.len(), 0);
    assert_eq!(ap_heli.airport_type.runway_length(), 0);

    let heli_info = sim.world.map.get_airport_info(TileIndex::new(30, 2)).unwrap();
    assert_eq!(heli_info.element, AirportTileElement::Helipad);
}

#[test]
fn test_aircraft_purchasing_and_runway_length_compatibility() {
    let mut sim = Simulator::new(MapSize::new(64, 64));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Skyline Airways".into(), Money(500_000), 0x0000FF),
    );

    // Build SmallAirfield (runway_length = 4)
    let s = unwrap_success(sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(2, 2),
        airport_type: AirportType::SmallAirfield,
    }));
    let small_id = match s {
        CommandSuccess::AirportBuilt { airport_id, .. } => airport_id,
        _ => unreachable!(),
    };

    // SmallPropeller requires runway length 4 <= 4 -> SUCCEEDS
    let s_prop = unwrap_success(sim.process_command(Command::PurchaseAircraft {
        company_id,
        airport_id: small_id,
        aircraft_type: AircraftType::SmallPropeller,
    }));
    let prop_vid = match s_prop {
        CommandSuccess::AircraftPurchased(vid) => vid,
        _ => unreachable!(),
    };
    let prop_vehicle = sim.world.vehicles.get(&prop_vid).unwrap();
    assert_eq!(prop_vehicle.kind, VehicleKind::Aircraft);
    let prop_consist = sim.world.aircraft.get(&prop_vid).unwrap();
    assert!(matches!(prop_consist.flight_state, AircraftFlightState::ParkedAtGate { .. }));

    // Jetliner requires runway length 6 > 4 -> FAILS with IncompatibleAircraft
    let fail_jet = unwrap_failure(sim.process_command(Command::PurchaseAircraft {
        company_id,
        airport_id: small_id,
        aircraft_type: AircraftType::PassengerJetliner,
    }));
    assert!(matches!(fail_jet, CommandFailure::IncompatibleAircraft { .. }));

    // Build CityAirport (runway_length = 6)
    let s_city = unwrap_success(sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(10, 2),
        airport_type: AirportType::CityAirport,
    }));
    let city_id = match s_city {
        CommandSuccess::AirportBuilt { airport_id, .. } => airport_id,
        _ => unreachable!(),
    };

    // Jetliner requires runway length 6 <= 6 -> SUCCEEDS on CityAirport
    let s_jet = unwrap_success(sim.process_command(Command::PurchaseAircraft {
        company_id,
        airport_id: city_id,
        aircraft_type: AircraftType::PassengerJetliner,
    }));
    let jet_vid = match s_jet {
        CommandSuccess::AircraftPurchased(vid) => vid,
        _ => unreachable!(),
    };
    assert!(sim.world.aircraft.contains_key(&jet_vid));

    // Build Heliport (runway_length = 0)
    let s_heliport = unwrap_success(sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(20, 2),
        airport_type: AirportType::Heliport,
    }));
    let heliport_id = match s_heliport {
        CommandSuccess::AirportBuilt { airport_id, .. } => airport_id,
        _ => unreachable!(),
    };

    // Helicopter requires runway length 0 <= 0 -> SUCCEEDS on Heliport
    let s_heli = unwrap_success(sim.process_command(Command::PurchaseAircraft {
        company_id,
        airport_id: heliport_id,
        aircraft_type: AircraftType::Helicopter,
    }));
    let heli_vid = match s_heli {
        CommandSuccess::AircraftPurchased(vid) => vid,
        _ => unreachable!(),
    };
    assert!(sim.world.aircraft.contains_key(&heli_vid));

    // Propeller requires runway length 4 > 0 -> FAILS on Heliport
    let fail_prop = unwrap_failure(sim.process_command(Command::PurchaseAircraft {
        company_id,
        airport_id: heliport_id,
        aircraft_type: AircraftType::SmallPropeller,
    }));
    assert!(matches!(fail_prop, CommandFailure::IncompatibleAircraft { .. }));
}

#[test]
fn test_fixed_wing_flight_state_cycle() {
    let mut sim = Simulator::new(MapSize::new(64, 64));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Express Sky".into(), Money(500_000), 0x0000FF),
    );

    // Origin airport: CityAirport at (2, 2)
    let s_orig = unwrap_success(sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(2, 2),
        airport_type: AirportType::CityAirport,
    }));
    let (orig_id, orig_station) = match s_orig {
        CommandSuccess::AirportBuilt { airport_id, station_id } => (airport_id, station_id),
        _ => unreachable!(),
    };

    // Destination airport: CityAirport at (20, 2)
    let s_dest = unwrap_success(sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(20, 2),
        airport_type: AirportType::CityAirport,
    }));
    let (_dest_id, dest_station) = match s_dest {
        CommandSuccess::AirportBuilt { airport_id, station_id } => (airport_id, station_id),
        _ => unreachable!(),
    };

    // Purchase SmallPropeller at origin
    let s_plane = unwrap_success(sim.process_command(Command::PurchaseAircraft {
        company_id,
        airport_id: orig_id,
        aircraft_type: AircraftType::SmallPropeller,
    }));
    let plane_vid = match s_plane {
        CommandSuccess::AircraftPurchased(vid) => vid,
        _ => unreachable!(),
    };

    // Create order list to fly to destination airport then back to origin
    let s_ord = unwrap_success(sim.process_command(Command::CreateOrderList {}));
    let olid = match s_ord {
        CommandSuccess::OrderListCreated(id) => id,
        _ => unreachable!(),
    };
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id: olid,
        order: OrderType::GoToStation {
            station_id: dest_station,
            conditions: None,
        },
    }));
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id: olid,
        order: OrderType::GoToStation {
            station_id: orig_station,
            conditions: None,
        },
    }));

    {
        let v = sim.world.vehicles.get_mut(&plane_vid).unwrap();
        v.orders = olid;
        v.current_order = Some(OrderIndex(0));
    }

    // Initial state: ParkedAtGate
    assert!(matches!(
        sim.world.aircraft.get(&plane_vid).unwrap().flight_state,
        AircraftFlightState::ParkedAtGate { .. }
    ));

    // Step simulation: Gate wait expires -> TaxiingToRunway
    let mut saw_taxi = false;
    let mut saw_takeoff = false;
    let mut saw_climb = false;
    let mut saw_cruise = false;
    let mut saw_descent = false;
    let mut saw_touchdown = false;

    for _ in 0..2_000 {
        sim.tick();
        let ac = sim.world.aircraft.get(&plane_vid).unwrap();
        match ac.flight_state {
            AircraftFlightState::TaxiingToRunway { .. } => saw_taxi = true,
            AircraftFlightState::TakeoffRun { .. } => saw_takeoff = true,
            AircraftFlightState::Climbing { .. } => saw_climb = true,
            AircraftFlightState::Cruising { .. } => saw_cruise = true,
            AircraftFlightState::DescentApproach { .. } => saw_descent = true,
            AircraftFlightState::Touchdown { .. } => saw_touchdown = true,
            _ => {}
        }
    }

    assert!(saw_taxi, "Aircraft should have transitioned to TaxiingToRunway");
    assert!(saw_takeoff, "Aircraft should have performed TakeoffRun");
    assert!(saw_climb, "Aircraft should have climbed");
    assert!(saw_cruise, "Aircraft should have cruised at altitude");
    assert!(saw_descent, "Aircraft should have descended towards destination");
    assert!(saw_touchdown, "Aircraft should have touched down on runway");
}

#[test]
fn test_runway_mutual_exclusion_and_holding_pattern() {
    let mut sim = Simulator::new(MapSize::new(64, 64));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Air Safety Inc".into(), Money(500_000), 0x0000FF),
    );

    // Destination: SmallAirfield at (30, 10) with 1 runway
    let s_dest = unwrap_success(sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(30, 10),
        airport_type: AirportType::SmallAirfield,
    }));
    let (dest_id, dest_station) = match s_dest {
        CommandSuccess::AirportBuilt { airport_id, station_id } => (airport_id, station_id),
        _ => unreachable!(),
    };

    // Origin: CityAirport at (2, 10)
    let s_orig = unwrap_success(sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(2, 10),
        airport_type: AirportType::CityAirport,
    }));
    let orig_id = match s_orig {
        CommandSuccess::AirportBuilt { airport_id, .. } => airport_id,
        _ => unreachable!(),
    };

    // Purchase plane at origin
    let s_plane1 = unwrap_success(sim.process_command(Command::PurchaseAircraft {
        company_id,
        airport_id: orig_id,
        aircraft_type: AircraftType::SmallPropeller,
    }));
    let plane1_vid = match s_plane1 {
        CommandSuccess::AircraftPurchased(vid) => vid,
        _ => unreachable!(),
    };

    // Create order for plane 1 to go to dest_station
    let s_ord = unwrap_success(sim.process_command(Command::CreateOrderList {}));
    let olid = match s_ord {
        CommandSuccess::OrderListCreated(id) => id,
        _ => unreachable!(),
    };
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id: olid,
        order: OrderType::GoToStation {
            station_id: dest_station,
            conditions: None,
        },
    }));

    {
        let v1 = sim.world.vehicles.get_mut(&plane1_vid).unwrap();
        v1.orders = olid;
        v1.current_order = Some(OrderIndex(0));
        v1.position = TileIndex::new(30, 10);
    }

    // Artificially place plane 1 in Cruising state near destination
    {
        let ac1 = sim.world.aircraft.get_mut(&plane1_vid).unwrap();
        ac1.flight_state = AircraftFlightState::Cruising { altitude: 32 };
        ac1.destination_airport = Some(dest_id);
        ac1.altitude_z = 32;
    }

    // Lock the runway at destination airport to simulate runway occupancy by another vehicle
    {
        let ap = sim.world.airports.get_mut(&dest_id).unwrap();
        for slot in &mut ap.runway_reserved {
            *slot = Some(VehicleID(9999));
        }
    }

    // Step simulation: Plane 1 wants to land, but runway is occupied!
    sim.tick();

    let ac1 = sim.world.aircraft.get(&plane1_vid).unwrap();
    assert!(
        matches!(ac1.flight_state, AircraftFlightState::HoldingPattern { .. }),
        "Aircraft should enter HoldingPattern when all runways are occupied, got {:?}",
        ac1.flight_state
    );
    assert_eq!(
        ac1.altitude_z, 32,
        "Holding aircraft must maintain safe altitude (Z=32)"
    );

    // Release runway
    {
        let ap = sim.world.airports.get_mut(&dest_id).unwrap();
        for slot in &mut ap.runway_reserved {
            *slot = None;
        }
    }

    // Step simulation: Holding pattern releases aircraft for approach
    sim.tick();
    let ac1_after = sim.world.aircraft.get(&plane1_vid).unwrap();
    assert!(
        matches!(ac1_after.flight_state, AircraftFlightState::DescentApproach { .. }),
        "Aircraft should transition from HoldingPattern to DescentApproach once runway is clear, got {:?}",
        ac1_after.flight_state
    );
}

#[test]
fn test_helicopter_vtol_point_to_point() {
    let mut sim = Simulator::new(MapSize::new(64, 64));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Rotary Transit".into(), Money(500_000), 0x0000FF),
    );

    // Heliport A at (5, 5)
    let s_h1 = unwrap_success(sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(5, 5),
        airport_type: AirportType::Heliport,
    }));
    let (h1_id, _h1_station) = match s_h1 {
        CommandSuccess::AirportBuilt { airport_id, station_id } => (airport_id, station_id),
        _ => unreachable!(),
    };

    // Heliport B at (25, 25)
    let s_h2 = unwrap_success(sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(25, 25),
        airport_type: AirportType::Heliport,
    }));
    let (_h2_id, h2_station) = match s_h2 {
        CommandSuccess::AirportBuilt { airport_id, station_id } => (airport_id, station_id),
        _ => unreachable!(),
    };

    // Purchase Helicopter at Heliport A
    let s_heli = unwrap_success(sim.process_command(Command::PurchaseAircraft {
        company_id,
        airport_id: h1_id,
        aircraft_type: AircraftType::Helicopter,
    }));
    let heli_vid = match s_heli {
        CommandSuccess::AircraftPurchased(vid) => vid,
        _ => unreachable!(),
    };

    // Orders to fly to Heliport B
    let s_ord = unwrap_success(sim.process_command(Command::CreateOrderList {}));
    let olid = match s_ord {
        CommandSuccess::OrderListCreated(id) => id,
        _ => unreachable!(),
    };
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id: olid,
        order: OrderType::GoToStation {
            station_id: h2_station,
            conditions: None,
        },
    }));

    {
        let v = sim.world.vehicles.get_mut(&heli_vid).unwrap();
        v.orders = olid;
        v.current_order = Some(OrderIndex(0));
    }

    // Helicopter should take off vertically without runway
    let pad = sim.world.vehicles[&heli_vid].position;
    let mut saw_vtol_climb = false;
    let mut saw_cruise = false;

    for _ in 0..1_500 {
        sim.tick();
        let ac = sim.world.aircraft.get(&heli_vid).unwrap();
        if matches!(ac.flight_state, AircraftFlightState::Climbing { .. }) {
            saw_vtol_climb = true;
            assert_eq!(sim.world.vehicles[&heli_vid].position, pad, "it rises on the spot");
        }
        if matches!(ac.flight_state, AircraftFlightState::Cruising { .. }) {
            saw_cruise = true;
        }
    }

    assert!(saw_vtol_climb, "Helicopter must perform vertical climb directly from helipad");
    assert!(saw_cruise, "Helicopter must cruise towards target helipad");
    let landed = sim.world.aircraft.get(&heli_vid).unwrap();
    assert!(matches!(landed.flight_state, AircraftFlightState::ParkedAtGate { .. }), "{:?}", landed.flight_state);
    assert_eq!((landed.speed_kmh, landed.altitude_z), (0, 0));
    assert_eq!(sim.world.vehicles[&heli_vid].position, TileIndex::new(25, 25));
}

#[test]
fn test_airport_demolition_and_cleanup() {
    let mut sim = Simulator::new(MapSize::new(64, 64));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Urban Demolition".into(), Money(500_000), 0x0000FF),
    );

    // Build SmallAirfield (4x3) at (5, 5)
    let s = unwrap_success(sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(5, 5),
        airport_type: AirportType::SmallAirfield,
    }));
    let airport_id = match s {
        CommandSuccess::AirportBuilt { airport_id, .. } => airport_id,
        _ => unreachable!(),
    };

    assert!(sim.world.airports.contains_key(&airport_id));
    assert!(sim.world.tile_to_airport.contains_key(&TileIndex::new(5, 5)));

    // Demolish airport
    unwrap_success(sim.process_command(Command::DemolishAirport {
        company_id,
        airport_id,
    }));

    // Verify airport removed from world collections
    assert!(!sim.world.airports.contains_key(&airport_id));

    // Verify tiles reverted to clear and index cleaned up
    for dy in 0..3 {
        for dx in 0..4 {
            let tile = TileIndex::new(5 + dx, 5 + dy);
            assert_eq!(sim.world.tile_to_airport.get(&tile), None);
            let t = sim.world.map.get(tile).unwrap();
            assert_eq!(t.base.kind, TileKind::Clear);
        }
    }
}

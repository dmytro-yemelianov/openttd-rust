use transport_people::driver::PeopleDriver;
use transport_people::peep::{Peep, PeepState};
use transport_sim::kernel::Microkernel;
use transport_types::enum_::{OrderType, VehicleKind, VehicleState};
use transport_types::{
    CompanyID, EngineID, Money, OrderListID, PersonID, StationID, TileIndex, VehicleID,
};
use transport_world::definitions::Station;
use transport_world::entities::{Company, Vehicle};
use transport_world::map::MapSize;

fn get_people_driver(kernel: &mut Microkernel) -> &mut PeopleDriver {
    kernel.drivers[0]
        .as_any_mut()
        .unwrap()
        .downcast_mut::<PeopleDriver>()
        .expect("Expected PeopleDriver")
}

#[test]
fn test_multi_leg_journey_transfer_and_completion() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let company_id = CompanyID(1);
    kernel.world.companies.insert(
        company_id,
        Company::new(company_id, "Transit Lines".into(), Money(1000), 0x00FF00),
    );

    // Setup 3 stations: Dock A (id 10), Dock B (id 20 - interchange), Dock C (id 30 - final)
    let dock_a_tile = TileIndex::new(2, 2);
    let dock_b_tile = TileIndex::new(8, 2);
    let dock_c_tile = TileIndex::new(14, 2);

    let st_a = Station::new(StationID(10), "Dock A".into(), vec![dock_a_tile]);
    let st_b = Station::new(StationID(20), "Dock B".into(), vec![dock_b_tile]);
    let st_c = Station::new(StationID(30), "Dock C".into(), vec![dock_c_tile]);

    kernel.world.stations.insert(StationID(10), st_a);
    kernel.world.stations.insert(StationID(20), st_b);
    kernel.world.stations.insert(StationID(30), st_c);

    kernel.world.tile_to_station.insert(dock_a_tile, StationID(10));
    kernel.world.tile_to_station.insert(dock_b_tile, StationID(20));
    kernel.world.tile_to_station.insert(dock_c_tile, StationID(30));

    // Ship 1 at Dock A loading
    let ship1_id = VehicleID(1);
    let orders1_id = OrderListID(1);
    kernel.world.order_lists.insert(
        orders1_id,
        vec![OrderType::GoToStation {
            station_id: StationID(20),
            conditions: None,
        }],
    );
    let mut ship1 = Vehicle::new(
        ship1_id,
        company_id,
        EngineID(1),
        VehicleKind::Ship,
        dock_a_tile,
        orders1_id,
    );
    ship1.state = VehicleState::Loading;
    kernel.world.vehicles.insert(ship1_id, ship1);

    // Ship 2 at Dock B loading
    let ship2_id = VehicleID(2);
    let orders2_id = OrderListID(2);
    kernel.world.order_lists.insert(
        orders2_id,
        vec![OrderType::GoToStation {
            station_id: StationID(30),
            conditions: None,
        }],
    );
    let mut ship2 = Vehicle::new(
        ship2_id,
        company_id,
        EngineID(1),
        VehicleKind::Ship,
        dock_b_tile,
        orders2_id,
    );
    ship2.state = VehicleState::Loading;
    kernel.world.vehicles.insert(ship2_id, ship2);

    let mut people_driver = PeopleDriver::new();
    people_driver.configure_turnstile(StationID(10), Money(15));
    people_driver.configure_turnstile(StationID(20), Money(20));
    people_driver.configure_turnstile(StationID(30), Money(0));
    people_driver.configure_manifest(ship1_id, 10);
    people_driver.configure_manifest(ship2_id, 10);

    // Create peep with 2-leg journey: Dock A -> Dock B, then Dock B -> Dock C
    let peep_id = PersonID(101);
    let peep = Peep::new(peep_id, dock_a_tile, StationID(20), Money(100))
        .with_journey_legs(vec![StationID(20), StationID(30)]);
    people_driver.add_peep(peep);

    // Initial state: peep at Dock A turnstile queue
    people_driver.peeps.get_mut(&peep_id).unwrap().state =
        PeepState::InStationQueue { station_id: StationID(10) };

    kernel.register_driver(people_driver);

    // Tick 1: Board Ship 1 at Dock A
    kernel.tick().unwrap();
    {
        let driver = get_people_driver(&mut kernel);
        let p = driver.peeps.get(&peep_id).unwrap();
        assert_eq!(p.state, PeepState::AboardVehicle { vehicle_id: ship1_id });
        assert_eq!(p.wallet, Money(85)); // 100 - 15
        assert_eq!(p.fare_paid, Money(15));
    }

    // Move Ship 1 to Dock B (intermediate interchange station) where it arrives and idles
    {
        let s1 = kernel.world.vehicles.get_mut(&ship1_id).unwrap();
        s1.position = dock_b_tile;
        s1.state = VehicleState::Idle;
    }

    // Tick 2: Alight at Dock B -> transitions to interchange queue for leg 2!
    kernel.tick().unwrap();
    {
        let driver = get_people_driver(&mut kernel);
        let p = driver.peeps.get(&peep_id).unwrap();
        assert_eq!(p.state, PeepState::InStationQueue { station_id: StationID(20) });
        assert_eq!(p.destination_station, StationID(30));
        assert_eq!(p.current_leg, 1);
    }

    // Tick 3: Board Ship 2 at Dock B
    kernel.tick().unwrap();
    {
        let driver = get_people_driver(&mut kernel);
        let p = driver.peeps.get(&peep_id).unwrap();
        assert_eq!(p.state, PeepState::AboardVehicle { vehicle_id: ship2_id });
        assert_eq!(p.wallet, Money(65)); // 85 - 20
        assert_eq!(p.fare_paid, Money(35)); // 15 + 20
    }

    // Move Ship 2 to Dock C (final destination) where it arrives and idles
    {
        let s2 = kernel.world.vehicles.get_mut(&ship2_id).unwrap();
        s2.position = dock_c_tile;
        s2.state = VehicleState::Idle;
    }

    // Tick 4: Alight at Dock C -> journey completed!
    kernel.tick().unwrap();
    {
        let driver = get_people_driver(&mut kernel);
        let p = driver.peeps.get(&peep_id).unwrap();
        assert_eq!(p.state, PeepState::Completed);
        assert_eq!(p.current_tile, dock_c_tile);
    }
}

#[test]
fn test_turnstile_affordability_enforcement() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let company_id = CompanyID(1);
    kernel.world.companies.insert(
        company_id,
        Company::new(company_id, "Transit Lines".into(), Money(1000), 0x00FF00),
    );

    let dock_tile = TileIndex::new(5, 5);
    let st_id = StationID(10);
    kernel.world.stations.insert(
        st_id,
        Station::new(st_id, "Dock A".into(), vec![dock_tile]),
    );
    kernel.world.tile_to_station.insert(dock_tile, st_id);

    let ship_id = VehicleID(1);
    let orders_id = OrderListID(1);
    kernel.world.order_lists.insert(
        orders_id,
        vec![OrderType::GoToStation {
            station_id: StationID(99),
            conditions: None,
        }],
    );
    let mut ship = Vehicle::new(
        ship_id,
        company_id,
        EngineID(1),
        VehicleKind::Ship,
        dock_tile,
        orders_id,
    );
    ship.state = VehicleState::Loading;
    kernel.world.vehicles.insert(ship_id, ship);

    let mut people_driver = PeopleDriver::new();
    // Turnstile ticket fare is $50
    people_driver.configure_turnstile(st_id, Money(50));
    people_driver.configure_manifest(ship_id, 5);

    // Peep 1 has $100 (can afford)
    let p1_id = PersonID(1);
    let mut p1 = Peep::new(p1_id, dock_tile, StationID(99), Money(100));
    p1.state = PeepState::InStationQueue { station_id: st_id };
    people_driver.add_peep(p1);

    // Peep 2 has $20 (cannot afford)
    let p2_id = PersonID(2);
    let mut p2 = Peep::new(p2_id, dock_tile, StationID(99), Money(20));
    p2.state = PeepState::InStationQueue { station_id: st_id };
    people_driver.add_peep(p2);

    kernel.register_driver(people_driver);

    // Tick: Turnstile processes queue
    kernel.tick().unwrap();

    let driver = get_people_driver(&mut kernel);
    let p1 = driver.peeps.get(&p1_id).unwrap();
    let p2 = driver.peeps.get(&p2_id).unwrap();

    // Peep 1 boarded successfully
    assert_eq!(p1.state, PeepState::AboardVehicle { vehicle_id: ship_id });
    assert_eq!(p1.wallet, Money(50));

    // Peep 2 rejected due to insufficient fare, remains in queue
    assert_ne!(p2.state, PeepState::AboardVehicle { vehicle_id: ship_id });
    assert_eq!(p2.wallet, Money(20));
}

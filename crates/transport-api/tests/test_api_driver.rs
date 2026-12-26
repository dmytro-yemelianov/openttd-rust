use std::sync::Arc;
use transport_api::driver::ApiSubsystemDriver;
use transport_api::ingress::CommandQueue;
use transport_api::ring::{EventRingBuffer, ReadResult};
use transport_api::Event;
use transport_economy::costs::{construction_cost, ConstructionKind};
use transport_sim::kernel::Microkernel;
use transport_sim::{Command, CommandResult, CommandSuccess, Simulator};
use transport_types::{
    AircraftType, AirportType, BridgeType, CapabilityToken, CargoAmount, CargoType, CompanyID,
    EngineID, Money, OrderListID, RailType, RoadBits, RoadStopType, RoadType, SignalType,
    StationID, Ticks, TileIndex, TileKind, TransportMode, Track, VehicleID,
};
use transport_world::map::{Map, MapSize, RailTileInfo};
use transport_world::train::TrainWagonDef;
use transport_world::Company;

#[test]
fn test_ring_buffer_wait_free_pub_sub() {
    let ring = Arc::new(EventRingBuffer::new(16));
    let mut consumer = ring.consumer();

    assert_eq!(consumer.pop(), ReadResult::Empty);

    // Push 5 events
    for i in 1u16..=5u16 {
        ring.push(Event::VehicleMoved {
            vehicle_id: VehicleID(i as u32),
            old_tile: TileIndex::new(i, 1),
            new_tile: TileIndex::new(i + 1, 1),
            tick: Ticks(i as u32),
        });
    }

    assert_eq!(ring.head(), 5);

    // Consumer reads all 5 in order
    let (items, dropped) = consumer.drain_available();
    assert_eq!(dropped, 0);
    assert_eq!(items.len(), 5);

    for (idx, item) in items.iter().enumerate() {
        let expected_i = (idx + 1) as u32;
        match &**item {
            Event::VehicleMoved { vehicle_id, .. } => {
                assert_eq!(*vehicle_id, VehicleID(expected_i));
            }
            _ => panic!("Unexpected event variant"),
        }
    }

    // Now empty
    assert_eq!(consumer.pop(), ReadResult::Empty);
}

#[test]
fn test_ring_buffer_consumer_lag_drop_detection() {
    let ring = Arc::new(EventRingBuffer::new(4));
    let mut consumer = ring.consumer();

    // Push 10 events into a ring of capacity 4
    for i in 0..10 {
        ring.push(Event::CargoLoaded {
            vehicle_id: VehicleID(1),
            station_id: StationID(1),
            cargo_type: CargoType(1),
            amount: CargoAmount(i * 10),
            tick: Ticks(i),
        });
    }

    assert_eq!(ring.head(), 10);

    // Consumer at tail=0 lagged behind capacity 4:
    // Dropped frames = (10 - 0) - 4 = 6 frames dropped.
    // Retained window is items 6, 7, 8, 9.
    match consumer.pop() {
        ReadResult::Lagged { dropped, item } => {
            assert_eq!(dropped, 6);
            match &*item {
                Event::CargoLoaded { amount, .. } => assert_eq!(amount.0, 60),
                _ => panic!("Unexpected event variant"),
            }
        }
        other => panic!("Expected ReadResult::Lagged, got {other:?}"),
    }

    // Subsequent reads read the remaining items 7, 8, 9
    let (remaining, additional_dropped) = consumer.drain_available();
    assert_eq!(additional_dropped, 0);
    assert_eq!(remaining.len(), 3);

    match &*remaining[0] {
        Event::CargoLoaded { amount, .. } => assert_eq!(amount.0, 70),
        _ => panic!(),
    }
    match &*remaining[1] {
        Event::CargoLoaded { amount, .. } => assert_eq!(amount.0, 80),
        _ => panic!(),
    }
    match &*remaining[2] {
        Event::CargoLoaded { amount, .. } => assert_eq!(amount.0, 90),
        _ => panic!(),
    }

    assert_eq!(consumer.pop(), ReadResult::Empty);
}

#[test]
fn test_deterministic_command_ingress_sorting() {
    let queue = CommandQueue::new();

    // Submit out of order
    queue.submit(
        10,
        CompanyID(2),
        Command::CreateCompany {
            name: "Co 2".into(),
            money: Money(1000),
            color: 0,
        },
        CapabilityToken::Company(CompanyID(2)),
    );

    queue.submit(
        5,
        CompanyID(2),
        Command::CreateCompany {
            name: "Co 2 early".into(),
            money: Money(1000),
            color: 0,
        },
        CapabilityToken::Company(CompanyID(2)),
    );

    queue.submit(
        5,
        CompanyID(1),
        Command::CreateCompany {
            name: "Co 1 early".into(),
            money: Money(1000),
            color: 0,
        },
        CapabilityToken::Company(CompanyID(1)),
    );

    let drained = queue.drain_for_tick();
    assert_eq!(drained.len(), 3);

    // Must be sorted by (sequence, company_id)
    assert_eq!(drained[0].sequence, 5);
    assert_eq!(drained[0].company_id, CompanyID(1));

    assert_eq!(drained[1].sequence, 5);
    assert_eq!(drained[1].company_id, CompanyID(2));

    assert_eq!(drained[2].sequence, 10);
    assert_eq!(drained[2].company_id, CompanyID(2));
}

#[test]
fn test_api_driver_microkernel_integration() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));

    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let mut consumer = event_ring.consumer();

    // 1. Submit unauthorized command (Observer token cannot mutate company)
    command_queue.submit(
        1,
        CompanyID(1),
        Command::CreateCompany {
            name: "Hacker Corp".into(),
            money: Money(999999),
            color: 0xFF0000,
        },
        CapabilityToken::Observer,
    );

    // 2. Submit authorized command (System token)
    command_queue.submit(
        2,
        CompanyID(1),
        Command::CreateCompany {
            name: "Authorized Corp".into(),
            money: Money(50000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );

    // Run tick
    kernel.tick().unwrap();

    // Verify company was created only for authorized command. The Observer
    // submission above never mutates state, so exactly one company exists:
    // allocated by `World::next_company_id_checked` (Task 7d) from the
    // highest existing `CompanyID`, i.e. `CompanyID(0)` in an empty world --
    // NOT the `CompanyID(1)` used above purely to route/authorize the
    // command, which is unrelated to the id the new company is actually
    // assigned.
    assert_eq!(kernel.world.companies.len(), 1);
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");
    assert_eq!(company_id, CompanyID(0));
    let comp = kernel.world.companies.get(&company_id).unwrap();
    assert_eq!(comp.name, "Authorized Corp");
    assert_eq!(comp.money, Money(50000));

    // Submit BuildStation command
    command_queue.submit(
        3,
        company_id,
        Command::BuildStation {
            company_id,
            name: "Central Terminal".into(),
            tiles: vec![TileIndex::new(5, 5)],
        },
        CapabilityToken::Company(company_id),
    );

    kernel.tick().unwrap();
    assert_eq!(kernel.world.stations.len(), 1);
    // Likewise allocated by `World::next_station_id_checked` from the
    // highest existing `StationID`, i.e. `StationID(0)` for the first
    // station in an empty world.
    let station_id = *kernel.world.stations.keys().next().expect("station must exist");
    assert_eq!(station_id, StationID(0));

    // 3. Register MovementDriver and create a vehicle with an order to test live event emission
    kernel.register_driver(transport_sim::drivers::MovementDriver::new());

    let orders_id = OrderListID(1);
    kernel.world.order_lists.insert(
        orders_id,
        vec![transport_types::enum_::OrderType::GoToStation {
            station_id,
            conditions: None,
        }],
    );

    command_queue.submit(
        4,
        company_id,
        Command::PurchaseVehicle {
            company_id,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: TileIndex::new(3, 5),
            order_list_id: orders_id,
        },
        CapabilityToken::Company(company_id),
    );

    // In this tick, PurchaseVehicle executes
    kernel.tick().unwrap();
    assert_eq!(kernel.world.vehicles.len(), 1);

    // MovementDriver sails the ship from (3,5) over (4,5) to station (5,5): about 86 ticks per tile at 24 km/h
    for _ in 0..250 {
        kernel.tick().unwrap();
    }

    // Check consumer read: must observe lifecycle and VehicleMoved events in exact chronological order!
    let (events, dropped) = consumer.drain_available();
    assert_eq!(dropped, 0);
    assert_eq!(events.len(), 5, "Expected 5 events across setup and movement ticks");

    match &*events[0] {
        Event::CompanyCreated { company_id: created_company_id, name, .. } => {
            assert_eq!(*created_company_id, company_id);
            assert_eq!(name, "Authorized Corp");
        }
        _ => panic!("Expected CompanyCreated in event 0"),
    }

    match &*events[1] {
        Event::StationBuilt { station_id: built_station_id, company_id: owner_id, .. } => {
            assert_eq!(*built_station_id, station_id);
            assert_eq!(*owner_id, company_id);
        }
        _ => panic!("Expected StationBuilt in event 1"),
    }

    match &*events[2] {
        Event::VehiclePurchased { vehicle_id, company_id: owner_id, .. } => {
            assert_eq!(*vehicle_id, VehicleID(0));
            assert_eq!(*owner_id, company_id);
        }
        _ => panic!("Expected VehiclePurchased in event 2"),
    }

    match &*events[3] {
        Event::VehicleMoved {
            vehicle_id,
            old_tile,
            new_tile,
            ..
        } => {
            assert_eq!(*vehicle_id, VehicleID(0));
            assert_eq!(*old_tile, TileIndex::new(3, 5));
            assert_eq!(*new_tile, TileIndex::new(4, 5));
        }
        _ => panic!("Expected VehicleMoved in event 3"),
    }

    match &*events[4] {
        Event::VehicleMoved {
            vehicle_id,
            old_tile,
            new_tile,
            ..
        } => {
            assert_eq!(*vehicle_id, VehicleID(0));
            assert_eq!(*old_tile, TileIndex::new(4, 5));
            assert_eq!(*new_tile, TileIndex::new(5, 5));
        }
        _ => panic!("Expected VehicleMoved in event 4"),
    }
}

/// `ApiSubsystemDriver::execute_command` (the microkernel command path used
/// by transport-api, transport-orm and the AI driver) is a second, entirely
/// separate implementation of every `Command` from `Simulator`'s own
/// `process_command_unified`. Adding `Command::SellVehicle` to the shared
/// enum in `transport-sim` forces both match statements to handle it; this
/// test exercises the `transport-api` copy specifically, since
/// `test_vehicle_resale.rs` in `transport-sim` only covers the other one.
#[test]
fn test_sell_vehicle_via_microkernel_command_queue() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));

    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Resale Corp".into(),
            money: Money(50_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let orders_id = OrderListID(1);
    kernel.world.order_lists.insert(orders_id, Vec::new());

    // EngineID(1) is the "Yate Cargo Ship" seeded by `World::new`, cost
    // Money(32500).
    command_queue.submit(
        2,
        company_id,
        Command::PurchaseVehicle {
            company_id,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: TileIndex::new(3, 5),
            order_list_id: orders_id,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(kernel.world.vehicles.len(), 1);
    // The first vehicle purchased into an empty world gets VehicleID(0):
    // `World::next_vehicle_id_checked` (Task 5 fix round 1) allocates from
    // the highest existing id, starting at 0, not from `vehicles.len() + 1`.
    let vehicle_id = VehicleID(0);
    assert!(kernel.world.vehicles.contains_key(&vehicle_id));
    let money_after_purchase = kernel.world.companies[&company_id].money;

    // Sold one tick after purchase: age_periods == 0 (well under one
    // economy period), so depreciated_value(32500, 0) == 32500
    // and resale_value = 32500 * RESALE_PERMILLE(800) / 1000 == 26000.
    let expected_proceeds = Money(26_000);

    command_queue.submit(
        3,
        company_id,
        Command::SellVehicle {
            company_id,
            vehicle_id,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert!(!kernel.world.vehicles.contains_key(&vehicle_id));
    assert_eq!(
        kernel.world.companies[&company_id].money,
        money_after_purchase.saturating_add(expected_proceeds)
    );
}

/// Selling an unowned/unknown vehicle through the microkernel command path
/// must not mutate the world: no such command failure type exists on this
/// path (unlike `Simulator::process_command_unified`, which returns a typed
/// `CommandResult::Failure`), so `ApiSubsystemDriver::execute_command` simply
/// discards it -- but "discards" must mean "touches nothing", not "does
/// something silently wrong".
#[test]
fn test_selling_an_unknown_vehicle_via_microkernel_changes_nothing() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));

    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Resale Corp".into(),
            money: Money(50_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let money_before = kernel.world.companies[&company_id].money;
    command_queue.submit(
        2,
        company_id,
        Command::SellVehicle {
            company_id,
            vehicle_id: VehicleID(999),
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(kernel.world.companies[&company_id].money, money_before);
    assert!(kernel.world.vehicles.is_empty());
}

/// Regression for a critical defect found in Task 5 fix-round-1 review:
/// `ApiSubsystemDriver::execute_command`'s `Command::PurchaseVehicle` arm
/// allocated `VehicleID((ctx.world.vehicles.len() + 1) as u32)` -- a
/// length-based scheme that was harmless while the map only ever grew, but
/// `Command::SellVehicle` (Task 5) shrinks it. Sequence: purchase 3 vehicles
/// (ids 1, 2, 3), sell id 2 (`len()` drops to 2), purchase again -- the buggy
/// scheme computes `len() + 1 == 3`, colliding with the still-owned vehicle
/// 3 and silently overwriting it via `HashMap::insert`, with no error and no
/// compensation to the original owner. Fixed by allocating through
/// `World::next_vehicle_id_checked` (derived from the highest existing
/// `VehicleID`, the same allocator `Simulator::process_command_unified`
/// already used) instead of a second, length-based scheme.
///
/// Deliberately does **not** hardcode any purchased vehicle's numeric ID: the
/// buggy length-based scheme and the fixed max-ID-based scheme assign
/// different absolute numbers for the very first purchase in an empty world
/// (1 vs. 0), and a test that assumed one particular numbering would not
/// faithfully exercise the other. Every ID this test cares about is instead
/// read back from the `Event::VehiclePurchased` the driver itself emits.
#[test]
fn test_purchasing_after_a_sale_does_not_reuse_a_live_vehicle_id() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));

    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);
    let mut consumer = event_ring.consumer();

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Fleet Co".into(),
            money: Money(500_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");
    consumer.drain_available();

    let orders_id = OrderListID(1);
    kernel.world.order_lists.insert(orders_id, Vec::new());

    // Purchases a vehicle at position (x, 5) and returns the `VehicleID` the
    // driver actually assigned it, read back from the `Event::VehiclePurchased`
    // it emits -- never assumed from a hardcoded literal.
    fn purchase_at(
        kernel: &mut Microkernel,
        command_queue: &CommandQueue,
        consumer: &mut transport_api::ring::RingConsumer<Event>,
        seq: u64,
        company_id: CompanyID,
        orders_id: OrderListID,
        x: u16,
    ) -> VehicleID {
        command_queue.submit(
            seq,
            company_id,
            Command::PurchaseVehicle {
                company_id,
                engine_id: EngineID(1),
                kind: transport_types::enum_::VehicleKind::Ship,
                position: TileIndex::new(x, 5),
                order_list_id: orders_id,
            },
            CapabilityToken::Company(company_id),
        );
        kernel.tick().unwrap();
        let (events, _dropped) = consumer.drain_available();
        events
            .iter()
            .find_map(|e| match &**e {
                Event::VehiclePurchased { vehicle_id, .. } => Some(*vehicle_id),
                _ => None,
            })
            .expect("PurchaseVehicle must emit a VehiclePurchased event")
    }

    let id1 = purchase_at(&mut kernel, &command_queue, &mut consumer, 10, company_id, orders_id, 1);
    let id2 = purchase_at(&mut kernel, &command_queue, &mut consumer, 11, company_id, orders_id, 2);
    let id3 = purchase_at(&mut kernel, &command_queue, &mut consumer, 12, company_id, orders_id, 3);
    assert_eq!(kernel.world.vehicles.len(), 3);
    assert!(id1 != id2 && id2 != id3 && id1 != id3, "three purchases must yield three distinct ids");

    let vehicle_3_position_before = kernel.world.vehicles[&id3].position;
    assert_eq!(vehicle_3_position_before, TileIndex::new(3, 5));

    // Sell the middle vehicle (id2).
    command_queue.submit(
        900,
        company_id,
        Command::SellVehicle {
            company_id,
            vehicle_id: id2,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    consumer.drain_available();
    assert_eq!(kernel.world.vehicles.len(), 2);
    assert!(!kernel.world.vehicles.contains_key(&id2));

    // Purchase a fourth vehicle -- must not collide with the still-owned
    // vehicle id3.
    let id4 = purchase_at(&mut kernel, &command_queue, &mut consumer, 13, company_id, orders_id, 4);

    // (a) The newly purchased vehicle's ID collides with nothing still alive
    // (id1, id3) and does not resurrect the sold id2 either.
    assert_ne!(id4, id1);
    assert_ne!(id4, id2);
    assert_ne!(
        id4, id3,
        "purchasing after a sale must not reuse a still-owned vehicle's id -- \
         under the length-based bug, id4 collides with id3"
    );

    // (c) The world holds the expected number of vehicles: the never-sold
    // id1, the still-owned id3, and the brand-new id4. Under the bug this is
    // 2: the new purchase silently overwrites id3's map entry instead of
    // adding a new one.
    assert_eq!(
        kernel.world.vehicles.len(),
        3,
        "selling the middle vehicle then purchasing a new one must yield 3 \
         live vehicles (id1, id3, and the new one), not silently merge the \
         new purchase into an existing vehicle's slot"
    );

    // (b) id3 -- never sold -- must still be present and unchanged.
    let vehicle_3 = kernel
        .world
        .vehicles
        .get(&id3)
        .expect("id3 was never sold and must still be present");
    assert_eq!(
        vehicle_3.position, vehicle_3_position_before,
        "id3's data must be untouched by a later purchase -- under the bug, \
         a length-based VehicleID allocator reuses id3 and this vehicle's \
         entry is silently overwritten by the newly purchased one"
    );
    assert_eq!(kernel.world.vehicles[&id4].position, TileIndex::new(4, 5));
}

/// Regression for Task 7d, Defect 1 (CRITICAL, live): the exact same defect
/// shape as `test_purchasing_after_a_sale_does_not_reuse_a_live_vehicle_id`
/// above, but for `StationID` instead of `VehicleID`.
/// `ApiSubsystemDriver::execute_command`'s `Command::BuildStation` arm
/// allocated `StationID((ctx.world.stations.len() + 1) as u32)` -- a
/// length-based scheme. `Command::DemolishAirport` removes a station from
/// that very same `world.stations` map (every airport owns one, created by
/// `BuildAirport`), so: build a station, build an airport (whose own station
/// lands between the first and second player-built stations in id order),
/// build a second station, demolish the airport, build a third station -- the
/// length-based scheme recomputes an id that collides with, and silently
/// overwrites via `HashMap::insert`, the still-live second station. Fixed by
/// allocating through `World::next_station_id_checked` (derived from the
/// highest existing `StationID`), the same checked allocator
/// `Simulator::process_command_unified`'s `BuildStation` arm already used.
///
/// Deliberately does not hardcode any station's numeric id: every id this
/// test cares about is read back from the `Event::StationBuilt` events
/// `ApiSubsystemDriver` itself emits, or from `Airport::station_id`, exactly
/// as `test_purchasing_after_a_sale_does_not_reuse_a_live_vehicle_id` reads
/// `VehicleID`s back from `Event::VehiclePurchased` rather than assuming a
/// particular numbering.
#[test]
fn test_building_a_station_after_demolishing_an_airport_does_not_collide_with_a_live_station() {
    let mut kernel = Microkernel::new(MapSize::new(32, 32));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));

    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);
    let mut consumer = event_ring.consumer();

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Terminal Holdings".into(),
            money: Money(1_000_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");
    consumer.drain_available();

    // Builds a station and returns the `StationID` the driver actually
    // assigned it, read back from the `Event::StationBuilt` it emits --
    // never assumed from a hardcoded literal.
    fn build_station(
        kernel: &mut Microkernel,
        command_queue: &CommandQueue,
        consumer: &mut transport_api::ring::RingConsumer<Event>,
        seq: u64,
        company_id: CompanyID,
        name: &str,
        tile: TileIndex,
    ) -> StationID {
        command_queue.submit(
            seq,
            company_id,
            Command::BuildStation {
                company_id,
                name: name.to_string(),
                tiles: vec![tile],
            },
            CapabilityToken::Company(company_id),
        );
        kernel.tick().unwrap();
        let (events, _dropped) = consumer.drain_available();
        events
            .iter()
            .find_map(|e| match &**e {
                Event::StationBuilt {
                    station_id, name: n, ..
                } if n == name => Some(*station_id),
                _ => None,
            })
            .expect("BuildStation must emit a matching StationBuilt event")
    }

    // Station A: allocated while `stations.len() == 0`.
    let station_a = build_station(
        &mut kernel,
        &command_queue,
        &mut consumer,
        10,
        company_id,
        "Station A",
        TileIndex::new(1, 1),
    );

    // An airport builds its own station too, sandwiched between A and B.
    command_queue.submit(
        11,
        company_id,
        Command::BuildAirport {
            company_id,
            top_left: TileIndex::new(10, 10),
            airport_type: AirportType::CityAirport,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    consumer.drain_available();
    let airport_id = *kernel
        .world
        .airports
        .keys()
        .next()
        .expect("airport must exist");
    let airport_station_id = kernel.world.airports[&airport_id].station_id;

    // Station B: allocated while `stations.len() == 2` (A + the airport's).
    let station_b = build_station(
        &mut kernel,
        &command_queue,
        &mut consumer,
        12,
        company_id,
        "Station B",
        TileIndex::new(2, 2),
    );
    let station_b_tiles_before = kernel.world.stations[&station_b].tiles.clone();

    assert_ne!(station_a, airport_station_id);
    assert_ne!(station_b, airport_station_id);
    assert_ne!(station_a, station_b);
    assert_eq!(kernel.world.stations.len(), 3);

    // Demolish the airport: removes its own station, shrinking
    // `stations.len()` by one while B -- allocated AFTER it, so a HIGHER id
    // under the length-based scheme -- stays alive.
    command_queue.submit(
        13,
        company_id,
        Command::DemolishAirport {
            company_id,
            airport_id,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    assert!(!kernel.world.stations.contains_key(&airport_station_id));
    assert_eq!(kernel.world.stations.len(), 2);

    // Station C: under the length-based bug, `stations.len() == 2` here
    // again -- the same value as when B was built -- so `len() + 1`
    // recomputes B's own id and silently overwrites it via `HashMap::insert`.
    let station_c = build_station(
        &mut kernel,
        &command_queue,
        &mut consumer,
        14,
        company_id,
        "Station C",
        TileIndex::new(3, 3),
    );

    assert_ne!(
        station_c, station_a,
        "the new station's id must not collide with station A"
    );
    assert_ne!(
        station_c, station_b,
        "the new station's id must not collide with station B -- under the \
         length-based bug, demolishing the airport's station and then \
         building a new one reuses B's own id"
    );
    assert_eq!(
        kernel.world.stations.len(),
        3,
        "must hold exactly A, B and the new station C -- under the bug, C's \
         insert silently overwrites B's slot, leaving only 2"
    );
    let station_b_now = kernel
        .world
        .stations
        .get(&station_b)
        .expect("station B must still be present and must not have been overwritten");
    assert_eq!(
        station_b_now.tiles, station_b_tiles_before,
        "station B's data must be untouched by the later BuildStation -- \
         under the bug it is silently overwritten by station C's data"
    );
    assert_eq!(
        kernel.world.stations[&station_c].tiles,
        vec![TileIndex::new(3, 3)]
    );
}

#[test]
fn test_command_ingress_exceeding_tick_capacity() {
    let queue = CommandQueue::new();

    // Submit 300 commands
    for i in 1..=300 {
        queue.submit(
            i,
            CompanyID(1),
            Command::CreateOrderList {},
            CapabilityToken::Company(CompanyID(1)),
        );
    }

    assert_eq!(queue.pending_count(), 300);

    // Tick 1: drains exactly MAX_INGRESS_PER_TICK (256)
    let batch1 = queue.drain_for_tick();
    assert_eq!(batch1.len(), 256);
    assert_eq!(queue.pending_count(), 44);

    // Verify ordering in batch 1
    assert_eq!(batch1.first().unwrap().sequence, 1);
    assert_eq!(batch1.last().unwrap().sequence, 256);

    // Tick 2: drains remaining 44
    let batch2 = queue.drain_for_tick();
    assert_eq!(batch2.len(), 44);
    assert_eq!(queue.pending_count(), 0);

    assert_eq!(batch2.first().unwrap().sequence, 257);
    assert_eq!(batch2.last().unwrap().sequence, 300);
}

#[test]
fn test_multi_consumer_independent_rates() {
    let ring = Arc::new(EventRingBuffer::new(8));

    let mut fast_consumer = ring.consumer();
    let mut slow_consumer = ring.consumer();

    // Push 20 events
    for i in 0..20 {
        ring.push(Event::CargoLoaded {
            vehicle_id: VehicleID(1),
            station_id: StationID(1),
            cargo_type: CargoType(1),
            amount: CargoAmount(i * 10),
            tick: Ticks(i),
        });

        // Fast consumer drains on every push: 0 drops
        let (drained, dropped) = fast_consumer.drain_available();
        assert_eq!(dropped, 0);
        assert_eq!(drained.len(), 1);
    }

    // Slow consumer only drains at the end: buffer size is 8, so 20 - 8 = 12 dropped
    let (drained, dropped) = slow_consumer.drain_available();
    assert_eq!(dropped, 12);
    assert_eq!(drained.len(), 8);

    // Verify fast consumer was unaffected by slow consumer
    assert_eq!(fast_consumer.pop(), ReadResult::Empty);
}

/// Carves the same water-gap terrain `transport-sim`'s
/// `test_bridges_and_tunnels.rs` uses for its steel girder bridge: land at
/// height 1 on (9,10) and (14,10), water at height 0 from (11,10) to
/// (12,10), ramp heads at (10,10) and (13,10).
fn carve_bridge_terrain(map: &mut Map) {
    for x in 9..=14 {
        let t = map.get_mut(TileIndex::new(x, 10)).unwrap();
        if x == 11 || x == 12 {
            t.base.kind = TileKind::Water;
            t.base.height = 0;
        } else {
            t.base.kind = TileKind::Clear;
            t.base.height = 1;
        }
    }
}

/// Carves the same mountain-ridge terrain `transport-sim`'s
/// `test_bridges_and_tunnels.rs` uses for its tunnel: portals at
/// (11,15)/(14,15), peaks in between.
fn carve_tunnel_terrain(map: &mut Map) {
    for x in 10..=15 {
        let t = map.get_mut(TileIndex::new(x, 15)).unwrap();
        t.base.kind = TileKind::Clear;
        t.base.height = match x {
            12 => 5,
            13 => 6,
            _ => 2,
        };
    }
}

/// `ApiSubsystemDriver::execute_command`'s `BuildBridge`, `BuildTunnel` and
/// `BuildAirport` arms -- like every other command on this path before Task
/// 7 -- built entirely for free: `Simulator::process_command_unified`'s
/// copies already charged (first via ad hoc `cost_per_tile`/
/// `construction_cost` methods on `BridgeType`/`AirportType`, now via the
/// shared `transport_economy::costs::construction_cost` table), but this
/// microkernel-driven path did not deduct anything at all. These three
/// tests pin that both paths now charge the identical, non-zero amount for
/// an identical construction, run side by side from identical starting
/// balances.
#[test]
fn build_bridge_charges_the_same_amount_via_simulator_and_microkernel() {
    let starting_money = Money(500_000);

    // -- `Simulator::process_command_unified` path --
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x0000FF),
    );
    carve_bridge_terrain(&mut sim.world.map);
    let sim_result = sim.process_command(Command::BuildBridge {
        company_id: sim_company,
        start_tile: TileIndex::new(10, 10),
        end_tile: TileIndex::new(13, 10),
        transport_mode: TransportMode::Rail,
        bridge_type: BridgeType::SteelGirder,
    });
    assert!(
        matches!(sim_result, CommandResult::Success(_)),
        "got {sim_result:?}"
    );
    assert_eq!(sim.world.bridges.len(), 1);
    let sim_cost = starting_money.saturating_sub(sim.world.companies[&sim_company].money);

    // -- `ApiSubsystemDriver::execute_command` / microkernel path --
    let mut kernel = Microkernel::new(MapSize::new(32, 32));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let api_company = CompanyID(1);
    command_queue.submit(
        1,
        api_company,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x0000FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let api_company = *kernel.world.companies.keys().next().expect("company must exist");
    carve_bridge_terrain(&mut kernel.world.map);

    command_queue.submit(
        2,
        api_company,
        Command::BuildBridge {
            company_id: api_company,
            start_tile: TileIndex::new(10, 10),
            end_tile: TileIndex::new(13, 10),
            transport_mode: TransportMode::Rail,
            bridge_type: BridgeType::SteelGirder,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.bridges.len(),
        1,
        "microkernel path must have actually built the bridge"
    );
    let api_cost = starting_money.saturating_sub(kernel.world.companies[&api_company].money);

    assert!(api_cost > Money::ZERO, "microkernel path must not build for free");
    assert_eq!(
        sim_cost, api_cost,
        "Simulator and the microkernel driver must charge the same bridge cost"
    );
    assert_eq!(
        sim_cost,
        construction_cost(ConstructionKind::Bridge {
            length: 4,
            bridge_type: BridgeType::SteelGirder,
            mode: TransportMode::Rail,
        })
    );
}

#[test]
fn build_tunnel_charges_the_same_amount_via_simulator_and_microkernel() {
    let starting_money = Money(500_000);

    let mut sim = Simulator::new(MapSize::new(32, 32));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x9900FF),
    );
    carve_tunnel_terrain(&mut sim.world.map);
    let sim_result = sim.process_command(Command::BuildTunnel {
        company_id: sim_company,
        start_tile: TileIndex::new(11, 15),
        end_tile: Some(TileIndex::new(14, 15)),
        transport_mode: TransportMode::Rail,
    });
    assert!(
        matches!(sim_result, CommandResult::Success(_)),
        "got {sim_result:?}"
    );
    assert_eq!(sim.world.tunnels.len(), 1);
    let sim_cost = starting_money.saturating_sub(sim.world.companies[&sim_company].money);

    let mut kernel = Microkernel::new(MapSize::new(32, 32));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let api_company = CompanyID(1);
    command_queue.submit(
        1,
        api_company,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x9900FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let api_company = *kernel.world.companies.keys().next().expect("company must exist");
    carve_tunnel_terrain(&mut kernel.world.map);

    command_queue.submit(
        2,
        api_company,
        Command::BuildTunnel {
            company_id: api_company,
            start_tile: TileIndex::new(11, 15),
            end_tile: Some(TileIndex::new(14, 15)),
            transport_mode: TransportMode::Rail,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.tunnels.len(),
        1,
        "microkernel path must have actually bored the tunnel"
    );
    let api_cost = starting_money.saturating_sub(kernel.world.companies[&api_company].money);

    assert!(api_cost > Money::ZERO, "microkernel path must not build for free");
    assert_eq!(
        sim_cost, api_cost,
        "Simulator and the microkernel driver must charge the same tunnel cost"
    );
    assert_eq!(
        sim_cost,
        construction_cost(ConstructionKind::Tunnel { length: 4, mode: TransportMode::Rail })
    );
}

#[test]
fn build_airport_charges_the_same_amount_via_simulator_and_microkernel() {
    let starting_money = Money(500_000);

    let mut sim = Simulator::new(MapSize::new(32, 32));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x00FF00),
    );
    let sim_result = sim.process_command(Command::BuildAirport {
        company_id: sim_company,
        top_left: TileIndex::new(10, 10),
        airport_type: AirportType::CityAirport,
    });
    assert!(
        matches!(sim_result, CommandResult::Success(_)),
        "got {sim_result:?}"
    );
    assert_eq!(sim.world.airports.len(), 1);
    let sim_cost = starting_money.saturating_sub(sim.world.companies[&sim_company].money);

    let mut kernel = Microkernel::new(MapSize::new(32, 32));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let api_company = CompanyID(1);
    command_queue.submit(
        1,
        api_company,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let api_company = *kernel.world.companies.keys().next().expect("company must exist");

    command_queue.submit(
        2,
        api_company,
        Command::BuildAirport {
            company_id: api_company,
            top_left: TileIndex::new(10, 10),
            airport_type: AirportType::CityAirport,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.airports.len(),
        1,
        "microkernel path must have actually built the airport"
    );
    let api_cost = starting_money.saturating_sub(kernel.world.companies[&api_company].money);

    assert!(api_cost > Money::ZERO, "microkernel path must not build for free");
    assert_eq!(
        sim_cost, api_cost,
        "Simulator and the microkernel driver must charge the same airport cost"
    );
    assert_eq!(
        sim_cost,
        construction_cost(ConstructionKind::Airport {
            airport_type: AirportType::CityAirport,
        })
    );
}

/// A broke company must not be able to build a bridge, tunnel or airport
/// through the microkernel path either: `ApiSubsystemDriver::execute_command`
/// has no `CommandFailure` to return, so an unaffordable construction must
/// be discarded the same way every other invalid command on this path
/// already is -- silently, and with zero mutation.
#[test]
fn a_broke_company_cannot_build_anything_via_the_microkernel_path() {
    let mut kernel = Microkernel::new(MapSize::new(32, 32));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Penniless Co".into(),
            money: Money(1),
            color: 0xFF00FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");
    carve_bridge_terrain(&mut kernel.world.map);
    carve_tunnel_terrain(&mut kernel.world.map);

    command_queue.submit(
        2,
        company_id,
        Command::BuildBridge {
            company_id,
            start_tile: TileIndex::new(10, 10),
            end_tile: TileIndex::new(13, 10),
            transport_mode: TransportMode::Rail,
            bridge_type: BridgeType::SteelGirder,
        },
        CapabilityToken::Company(company_id),
    );
    command_queue.submit(
        3,
        company_id,
        Command::BuildTunnel {
            company_id,
            start_tile: TileIndex::new(11, 15),
            end_tile: Some(TileIndex::new(14, 15)),
            transport_mode: TransportMode::Rail,
        },
        CapabilityToken::Company(company_id),
    );
    command_queue.submit(
        4,
        company_id,
        Command::BuildAirport {
            company_id,
            top_left: TileIndex::new(20, 20),
            airport_type: AirportType::MetropolitanAirport,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert!(kernel.world.bridges.is_empty());
    assert!(kernel.world.tunnels.is_empty());
    assert!(kernel.world.airports.is_empty());
    assert!(kernel.world.tile_to_bridge.is_empty());
    assert!(kernel.world.tile_to_tunnel.is_empty());
    assert!(kernel.world.tile_to_airport.is_empty());
    assert_eq!(kernel.world.companies[&company_id].money, Money(1));
}

// ---------------------------------------------------------------------------
// Task 7b: `BuildRail`, `BuildRoad`, `BuildStation` and `PurchaseVehicle` were
// the last four commands executing for free through
// `ApiSubsystemDriver::execute_command` -- `Simulator::process_command_unified`
// already charged all four. Each command gets three tests below: a "charges
// the hand-computed cost" test (pinned to a literal, not a recomputation of
// the cost function), a "broke company changes nothing" test, and a
// "Simulator and the microkernel agree" parity test, mirroring the pattern
// Task 7 used for `BuildBridge`/`BuildTunnel`/`BuildAirport` above.
// ---------------------------------------------------------------------------

#[test]
fn build_rail_charges_the_hand_computed_cost_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Rail Co".into(),
            money: Money(1_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let tile = TileIndex::new(5, 5);
    command_queue.submit(
        2,
        company_id,
        Command::BuildRail {
            company_id,
            tile,
            track: Track::X,
            rail_type: RailType::Normal,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.map.get(tile).unwrap().base.kind,
        TileKind::Rail,
        "rail must actually have been built"
    );
    // PRICE_RAIL_PIECE = 100 (transport-economy/src/tuning.rs).
    assert_eq!(
        kernel.world.companies[&company_id].money,
        Money(900),
        "BuildRail must charge exactly PRICE_RAIL_PIECE (100) via the microkernel path"
    );
}

#[test]
fn build_rail_rejected_when_broke_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Penniless Rail Co".into(),
            money: Money(1),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let tile = TileIndex::new(5, 5);
    command_queue.submit(
        2,
        company_id,
        Command::BuildRail {
            company_id,
            tile,
            track: Track::X,
            rail_type: RailType::Normal,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.map.get(tile).unwrap().base.kind,
        TileKind::Clear,
        "an unaffordable BuildRail must not touch the map"
    );
    assert_eq!(kernel.world.companies[&company_id].money, Money(1));
}

#[test]
fn build_rail_charges_the_same_amount_via_simulator_and_microkernel() {
    let starting_money = Money(10_000);

    let mut sim = Simulator::new(MapSize::new(20, 20));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x0000FF),
    );
    let sim_result = sim.process_command(Command::BuildRail {
        company_id: sim_company,
        tile: TileIndex::new(5, 5),
        track: Track::X,
        rail_type: RailType::Normal,
    });
    assert!(
        matches!(sim_result, CommandResult::Success(_)),
        "got {sim_result:?}"
    );
    let sim_cost = starting_money.saturating_sub(sim.world.companies[&sim_company].money);

    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let api_company = CompanyID(1);
    command_queue.submit(
        1,
        api_company,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x0000FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let api_company = *kernel.world.companies.keys().next().expect("company must exist");

    command_queue.submit(
        2,
        api_company,
        Command::BuildRail {
            company_id: api_company,
            tile: TileIndex::new(5, 5),
            track: Track::X,
            rail_type: RailType::Normal,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.map.get(TileIndex::new(5, 5)).unwrap().base.kind,
        TileKind::Rail,
        "microkernel path must have actually built the rail"
    );
    let api_cost = starting_money.saturating_sub(kernel.world.companies[&api_company].money);

    assert!(api_cost > Money::ZERO, "microkernel path must not build for free");
    assert_eq!(
        sim_cost, api_cost,
        "Simulator and the microkernel driver must charge the same rail cost"
    );
    assert_eq!(sim_cost, construction_cost(ConstructionKind::RailTile { rail_type: RailType::Normal }));
}

#[test]
fn build_road_charges_the_hand_computed_cost_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Road Co".into(),
            money: Money(1_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let tile = TileIndex::new(6, 6);
    command_queue.submit(
        2,
        company_id,
        Command::BuildRoad {
            company_id,
            tile,
            road_bits: RoadBits::X,
            road_type: RoadType::Standard,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.map.get(tile).unwrap().base.kind,
        TileKind::Road,
        "road must actually have been built"
    );
    // PRICE_ROAD_PIECE = 95, RoadBits::X has 2 bits set (NW+SE) => 95 * 2 = 190.
    assert_eq!(
        kernel.world.companies[&company_id].money,
        Money(810),
        "BuildRoad must charge exactly PRICE_ROAD_PIECE * bit-count (95 * 2 = 190) via the microkernel path"
    );
}

#[test]
fn build_road_rejected_when_broke_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Penniless Road Co".into(),
            money: Money(1),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let tile = TileIndex::new(6, 6);
    command_queue.submit(
        2,
        company_id,
        Command::BuildRoad {
            company_id,
            tile,
            road_bits: RoadBits::X,
            road_type: RoadType::Standard,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.map.get(tile).unwrap().base.kind,
        TileKind::Clear,
        "an unaffordable BuildRoad must not touch the map"
    );
    assert_eq!(kernel.world.companies[&company_id].money, Money(1));
}

#[test]
fn build_road_charges_the_same_amount_via_simulator_and_microkernel() {
    let starting_money = Money(10_000);

    let mut sim = Simulator::new(MapSize::new(20, 20));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x0000FF),
    );
    let sim_result = sim.process_command(Command::BuildRoad {
        company_id: sim_company,
        tile: TileIndex::new(6, 6),
        road_bits: RoadBits::X,
        road_type: RoadType::Standard,
    });
    assert!(
        matches!(sim_result, CommandResult::Success(_)),
        "got {sim_result:?}"
    );
    let sim_cost = starting_money.saturating_sub(sim.world.companies[&sim_company].money);

    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let api_company = CompanyID(1);
    command_queue.submit(
        1,
        api_company,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x0000FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let api_company = *kernel.world.companies.keys().next().expect("company must exist");

    command_queue.submit(
        2,
        api_company,
        Command::BuildRoad {
            company_id: api_company,
            tile: TileIndex::new(6, 6),
            road_bits: RoadBits::X,
            road_type: RoadType::Standard,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.map.get(TileIndex::new(6, 6)).unwrap().base.kind,
        TileKind::Road,
        "microkernel path must have actually built the road"
    );
    let api_cost = starting_money.saturating_sub(kernel.world.companies[&api_company].money);

    assert!(api_cost > Money::ZERO, "microkernel path must not build for free");
    assert_eq!(
        sim_cost, api_cost,
        "Simulator and the microkernel driver must charge the same road cost"
    );
    assert_eq!(
        sim_cost,
        Money(construction_cost(ConstructionKind::RoadTile).0.saturating_mul(RoadBits::X.count() as i64))
    );
}

#[test]
fn build_station_charges_the_hand_computed_cost_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Station Co".into(),
            money: Money(10_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    // Two tiles: a multi-tile station must cost proportionally more.
    let tiles = vec![TileIndex::new(2, 2), TileIndex::new(3, 2)];
    command_queue.submit(
        2,
        company_id,
        Command::BuildStation {
            company_id,
            name: "Central".into(),
            tiles: tiles.clone(),
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(kernel.world.stations.len(), 1, "station must actually have been built");
    // A station tile on land is 380 and its track 100, 2 tiles => 480 * 2 = 960.
    assert_eq!(
        kernel.world.companies[&company_id].money,
        Money(9_040),
        "BuildStation must charge exactly the price of a tile * tile-count (480 * 2 = 960) via the microkernel path"
    );
}

#[test]
fn build_station_rejected_when_broke_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Penniless Station Co".into(),
            money: Money(1),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let tiles = vec![TileIndex::new(2, 2)];
    command_queue.submit(
        2,
        company_id,
        Command::BuildStation {
            company_id,
            name: "Central".into(),
            tiles,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert!(kernel.world.stations.is_empty(), "an unaffordable BuildStation must not create a station");
    assert!(kernel.world.tile_to_station.is_empty());
    assert_eq!(kernel.world.companies[&company_id].money, Money(1));
}

#[test]
fn build_station_charges_the_same_amount_via_simulator_and_microkernel() {
    let starting_money = Money(10_000);
    let tiles = vec![TileIndex::new(2, 2), TileIndex::new(3, 2)];

    let mut sim = Simulator::new(MapSize::new(20, 20));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x0000FF),
    );
    let sim_result = sim.process_command(Command::BuildStation {
        company_id: sim_company,
        name: "Central".into(),
        tiles: tiles.clone(),
    });
    assert!(
        matches!(sim_result, CommandResult::Success(_)),
        "got {sim_result:?}"
    );
    let sim_cost = starting_money.saturating_sub(sim.world.companies[&sim_company].money);

    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let api_company = CompanyID(1);
    command_queue.submit(
        1,
        api_company,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x0000FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let api_company = *kernel.world.companies.keys().next().expect("company must exist");

    command_queue.submit(
        2,
        api_company,
        Command::BuildStation {
            company_id: api_company,
            name: "Central".into(),
            tiles,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.stations.len(),
        1,
        "microkernel path must have actually built the station"
    );
    let api_cost = starting_money.saturating_sub(kernel.world.companies[&api_company].money);

    assert!(api_cost > Money::ZERO, "microkernel path must not build for free");
    assert_eq!(
        sim_cost, api_cost,
        "Simulator and the microkernel driver must charge the same station cost"
    );
    assert_eq!(
        sim_cost,
        Money(construction_cost(ConstructionKind::Station).0.saturating_mul(2))
    );
}

#[test]
fn purchase_vehicle_charges_the_hand_computed_cost_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Fleet Co".into(),
            money: Money(50_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let orders_id = OrderListID(1);
    kernel.world.order_lists.insert(orders_id, Vec::new());

    command_queue.submit(
        2,
        company_id,
        Command::PurchaseVehicle {
            company_id,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: TileIndex::new(3, 5),
            order_list_id: orders_id,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(kernel.world.vehicles.len(), 1, "vehicle must actually have been purchased");
    // EngineID(1) ("Yate Cargo Ship", seeded by `World::new`) costs Money(32500).
    assert_eq!(
        kernel.world.companies[&company_id].money,
        Money(17_500),
        "PurchaseVehicle must charge exactly the engine's cost (32500) via the microkernel path"
    );
}

/// Regression for Task 7d, Defect 5: `ApiSubsystemDriver::execute_command`'s
/// `Command::PurchaseVehicle` arm never populated `world.train_consists` for
/// a `VehicleKind::Train` purchase, unlike
/// `Simulator::process_command_unified`'s (see
/// `test_train_purchase_populates_consist_and_attaches_wagons` in
/// `transport-sim`, and the now-obsolete workaround comment this gap forced
/// in `attach_wagon_charges_the_hand_computed_cost_via_microkernel` above).
/// Fixed by mirroring the Simulator's behaviour exactly: a `TrainConsist`
/// seeded from the rail track under the spawn tile (falling back to
/// `Track::X` when there is none) with engine `TrainEngineDef::default_steam()`.
#[test]
fn purchase_vehicle_of_kind_train_populates_train_consists_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Railways Co".into(),
            money: Money(100_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let orders_id = OrderListID(1);
    kernel.world.order_lists.insert(orders_id, Vec::new());

    let track_tile = TileIndex::new(3, 3);
    command_queue.submit(
        2,
        company_id,
        Command::BuildRail {
            company_id,
            tile: track_tile,
            track: Track::X,
            rail_type: RailType::Normal,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    command_queue.submit(
        3,
        company_id,
        Command::PurchaseVehicle {
            company_id,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Train,
            position: track_tile,
            order_list_id: orders_id,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.vehicles.len(),
        1,
        "vehicle must actually have been purchased"
    );
    let vehicle_id = *kernel
        .world
        .vehicles
        .keys()
        .next()
        .expect("vehicle must exist");

    let consist = kernel.world.train_consists.get(&vehicle_id).expect(
        "PurchaseVehicle of kind Train must populate world.train_consists via \
         the microkernel path, matching Simulator::process_command_unified",
    );
    assert_eq!(consist.vehicle_id, vehicle_id);
    assert_eq!(
        consist.current_track,
        Track::X,
        "the consist's track must be seeded from the rail actually under the spawn tile"
    );
    assert!(
        consist.wagons.is_empty(),
        "a freshly purchased train must start with no wagons"
    );

    // A wagon can now be attached directly, with no test-side workaround.
    command_queue.submit(
        4,
        company_id,
        Command::AttachWagon {
            company_id,
            vehicle_id,
            wagon_def: TrainWagonDef::passenger_coach(),
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    assert_eq!(
        kernel.world.train_consists[&vehicle_id].wagons.len(),
        1,
        "the wagon must attach onto the auto-created consist"
    );
}

#[test]
fn purchase_vehicle_rejected_when_broke_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Penniless Fleet Co".into(),
            money: Money(1),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let orders_id = OrderListID(1);
    kernel.world.order_lists.insert(orders_id, Vec::new());

    command_queue.submit(
        2,
        company_id,
        Command::PurchaseVehicle {
            company_id,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: TileIndex::new(3, 5),
            order_list_id: orders_id,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert!(kernel.world.vehicles.is_empty(), "an unaffordable PurchaseVehicle must not create a vehicle");
    assert_eq!(kernel.world.companies[&company_id].money, Money(1));
}

#[test]
fn purchase_vehicle_charges_the_same_amount_via_simulator_and_microkernel() {
    let starting_money = Money(50_000);

    let mut sim = Simulator::new(MapSize::new(20, 20));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x0000FF),
    );
    let sim_orders_id = OrderListID(1);
    sim.world.order_lists.insert(sim_orders_id, Vec::new());
    let sim_result = sim.process_command(Command::PurchaseVehicle {
        company_id: sim_company,
        engine_id: EngineID(1),
        kind: transport_types::enum_::VehicleKind::Ship,
        position: TileIndex::new(3, 5),
        order_list_id: sim_orders_id,
    });
    assert!(
        matches!(sim_result, CommandResult::Success(_)),
        "got {sim_result:?}"
    );
    let sim_cost = starting_money.saturating_sub(sim.world.companies[&sim_company].money);

    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let api_company = CompanyID(1);
    command_queue.submit(
        1,
        api_company,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x0000FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let api_company = *kernel.world.companies.keys().next().expect("company must exist");

    let api_orders_id = OrderListID(1);
    kernel.world.order_lists.insert(api_orders_id, Vec::new());

    command_queue.submit(
        2,
        api_company,
        Command::PurchaseVehicle {
            company_id: api_company,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: TileIndex::new(3, 5),
            order_list_id: api_orders_id,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.vehicles.len(),
        1,
        "microkernel path must have actually purchased the vehicle"
    );
    let api_cost = starting_money.saturating_sub(kernel.world.companies[&api_company].money);

    assert!(api_cost > Money::ZERO, "microkernel path must not purchase for free");
    assert_eq!(
        sim_cost, api_cost,
        "Simulator and the microkernel driver must charge the same vehicle purchase cost"
    );
    assert_eq!(sim_cost, Money(32_500));
}

// ---------------------------------------------------------------------------
// Task 7c, Problem 1: a code review found that `BuildStation` and
// `PurchaseVehicle` had been turned from free no-ops (Task 7b's bug) into
// PAID no-ops -- the microkernel arms charged the full cost *before*
// performing the placement validation `Simulator::process_command_unified`
// performs first, so an invalid command still took the company's money and
// built/purchased nothing. These tests pin that an invalid command now costs
// nothing and mutates nothing, matching the Simulator arm's
// validate-before-charge order.
// ---------------------------------------------------------------------------

#[test]
fn build_station_rejected_when_tile_out_of_bounds_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Station Co".into(),
            money: Money(10_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    // (25, 25) is outside a 20x20 map.
    let tiles = vec![TileIndex::new(2, 2), TileIndex::new(25, 25)];
    command_queue.submit(
        2,
        company_id,
        Command::BuildStation {
            company_id,
            name: "Central".into(),
            tiles,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert!(
        kernel.world.stations.is_empty(),
        "an out-of-bounds BuildStation must not create a station"
    );
    assert!(kernel.world.tile_to_station.is_empty());
    assert_eq!(
        kernel.world.companies[&company_id].money,
        Money(10_000),
        "a rejected BuildStation must not charge anything"
    );
}

#[test]
fn build_station_rejected_when_tile_occupied_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Station Co".into(),
            money: Money(10_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    // Build a first, valid, single-tile station.
    command_queue.submit(
        2,
        company_id,
        Command::BuildStation {
            company_id,
            name: "First".into(),
            tiles: vec![TileIndex::new(2, 2)],
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    assert_eq!(kernel.world.stations.len(), 1);
    let money_after_first = kernel.world.companies[&company_id].money;

    // A second station that reuses tile (2, 2) -- already occupied -- plus a
    // fresh tile. Under the bug this charged for both tiles and silently
    // skipped the occupied one while still inserting a (broken) station.
    command_queue.submit(
        3,
        company_id,
        Command::BuildStation {
            company_id,
            name: "Second".into(),
            tiles: vec![TileIndex::new(2, 2), TileIndex::new(3, 3)],
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.stations.len(),
        1,
        "an occupied-tile BuildStation must not create a second station"
    );
    assert!(
        kernel.world.map.station_at(TileIndex::new(3, 3)).is_none(),
        "the fresh tile in a rejected multi-tile BuildStation must not be touched either"
    );
    assert_eq!(
        kernel.world.companies[&company_id].money,
        money_after_first,
        "a rejected BuildStation must not charge anything, even partially"
    );
}

#[test]
fn purchase_vehicle_rejected_when_order_list_missing_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Fleet Co".into(),
            money: Money(10_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    // OrderListID(1) was never created.
    command_queue.submit(
        2,
        company_id,
        Command::PurchaseVehicle {
            company_id,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: TileIndex::new(3, 5),
            order_list_id: OrderListID(1),
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert!(
        kernel.world.vehicles.is_empty(),
        "PurchaseVehicle with an unknown order_list_id must not create a vehicle"
    );
    assert_eq!(
        kernel.world.companies[&company_id].money,
        Money(10_000),
        "a rejected PurchaseVehicle must not charge anything"
    );
}

#[test]
fn purchase_vehicle_rejected_when_position_out_of_bounds_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Fleet Co".into(),
            money: Money(10_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let orders_id = OrderListID(1);
    kernel.world.order_lists.insert(orders_id, Vec::new());

    // (99, 99) is outside a 20x20 map.
    command_queue.submit(
        2,
        company_id,
        Command::PurchaseVehicle {
            company_id,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: TileIndex::new(99, 99),
            order_list_id: orders_id,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert!(
        kernel.world.vehicles.is_empty(),
        "PurchaseVehicle with an out-of-bounds position must not create a vehicle"
    );
    assert_eq!(
        kernel.world.companies[&company_id].money,
        Money(10_000),
        "a rejected PurchaseVehicle must not charge anything"
    );
}

// ---------------------------------------------------------------------------
// Task 7c, Problem 2: `BuildSignal`, `AttachWagon`, `BuildRoadStop` and
// `PurchaseAircraft` were the last four commands executing for free through
// `ApiSubsystemDriver::execute_command` -- `Simulator::process_command_unified`
// already charged all four. Each gets the same three-test treatment Task 7b
// used for `BuildRail`/`BuildRoad`/`BuildStation`/`PurchaseVehicle` above: a
// "charges the hand-computed cost" test, a "broke company changes nothing"
// test, and a "Simulator and the microkernel agree" parity test.
// ---------------------------------------------------------------------------

#[test]
fn build_signal_charges_the_hand_computed_cost_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Signal Co".into(),
            money: Money(10_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let tile = TileIndex::new(5, 5);
    command_queue.submit(
        2,
        company_id,
        Command::BuildRail {
            company_id,
            tile,
            track: Track::X,
            rail_type: RailType::Normal,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    // PRICE_RAIL_PIECE = 100.
    assert_eq!(kernel.world.companies[&company_id].money, Money(9_900));

    command_queue.submit(
        3,
        company_id,
        Command::BuildSignal {
            company_id,
            tile,
            signal: SignalType::PathSignal,
            one_way: false,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    let info = RailTileInfo::decode(kernel.world.map.get(tile).unwrap().extension.data);
    assert_eq!(
        info.signal,
        SignalType::PathSignal,
        "the signal must actually have been placed"
    );
    assert_eq!(
        kernel.world.companies[&company_id].money,
        Money(9_835),
        "BuildSignal must charge exactly the hand-computed flat cost (65) via the microkernel path"
    );
}

#[test]
fn build_signal_rejected_when_broke_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    // Exactly enough for the rail tile (100), nothing left for the signal (50).
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Penniless Signal Co".into(),
            money: Money(100),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let tile = TileIndex::new(5, 5);
    command_queue.submit(
        2,
        company_id,
        Command::BuildRail {
            company_id,
            tile,
            track: Track::X,
            rail_type: RailType::Normal,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    assert_eq!(kernel.world.companies[&company_id].money, Money(0));

    command_queue.submit(
        3,
        company_id,
        Command::BuildSignal {
            company_id,
            tile,
            signal: SignalType::PathSignal,
            one_way: false,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    let info = RailTileInfo::decode(kernel.world.map.get(tile).unwrap().extension.data);
    assert_eq!(
        info.signal,
        SignalType::None,
        "an unaffordable BuildSignal must not place a signal"
    );
    assert_eq!(kernel.world.companies[&company_id].money, Money(0));
}

#[test]
fn build_signal_charges_the_same_amount_via_simulator_and_microkernel() {
    let starting_money = Money(10_000);
    let tile = TileIndex::new(5, 5);

    let mut sim = Simulator::new(MapSize::new(20, 20));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x0000FF),
    );
    sim.world
        .map
        .build_rail(tile, Track::X, RailType::Normal, Some(sim_company))
        .unwrap();
    let money_before_signal = sim.world.companies[&sim_company].money;
    let sim_result = sim.process_command(Command::BuildSignal {
        company_id: sim_company,
        tile,
        signal: SignalType::PathSignal,
        one_way: false,
    });
    assert!(
        matches!(sim_result, CommandResult::Success(_)),
        "got {sim_result:?}"
    );
    let sim_cost = money_before_signal.saturating_sub(sim.world.companies[&sim_company].money);

    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let api_company = CompanyID(1);
    command_queue.submit(
        1,
        api_company,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x0000FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let api_company = *kernel.world.companies.keys().next().expect("company must exist");
    kernel
        .world
        .map
        .build_rail(tile, Track::X, RailType::Normal, Some(api_company))
        .unwrap();
    let money_before_signal_api = kernel.world.companies[&api_company].money;

    command_queue.submit(
        2,
        api_company,
        Command::BuildSignal {
            company_id: api_company,
            tile,
            signal: SignalType::PathSignal,
            one_way: false,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();

    let api_cost =
        money_before_signal_api.saturating_sub(kernel.world.companies[&api_company].money);

    assert!(
        api_cost > Money::ZERO,
        "microkernel path must not build a signal for free"
    );
    assert_eq!(
        sim_cost, api_cost,
        "Simulator and the microkernel driver must charge the same signal cost"
    );
    assert_eq!(sim_cost, Money(65));
}

#[test]
fn attach_wagon_charges_the_hand_computed_cost_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Railways Co".into(),
            money: Money(100_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let orders_id = OrderListID(1);
    kernel.world.order_lists.insert(orders_id, Vec::new());

    let track_tile = TileIndex::new(3, 3);
    command_queue.submit(
        2,
        company_id,
        Command::BuildRail {
            company_id,
            tile: track_tile,
            track: Track::X,
            rail_type: RailType::Normal,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    // PRICE_RAIL_PIECE = 100.
    assert_eq!(kernel.world.companies[&company_id].money, Money(99_900));

    // `VehicleKind::Ship`, not `Train`: this test is about `AttachWagon`'s
    // charge-before-validate ordering specifically, not about
    // `PurchaseVehicle`'s auto-created `TrainConsist` (Task 7d, Defect 5,
    // now fixed -- see `purchase_vehicle_of_kind_train_populates_train_consists_via_microkernel`
    // above), so the consist this test needs is still built directly below
    // to keep this test focused on its own concern.
    command_queue.submit(
        3,
        company_id,
        Command::PurchaseVehicle {
            company_id,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: track_tile,
            order_list_id: orders_id,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    // EngineID(1) ("Yate Cargo Ship") costs Money(32500).
    assert_eq!(kernel.world.companies[&company_id].money, Money(67_400));
    let vehicle_id = *kernel
        .world
        .vehicles
        .keys()
        .next()
        .expect("vehicle must exist");
    kernel.world.train_consists.insert(
        vehicle_id,
        transport_world::train::TrainConsist::new(
            vehicle_id,
            transport_world::train::TrainEngineDef::default_steam(),
            track_tile,
            Track::X,
        ),
    );

    command_queue.submit(
        4,
        company_id,
        Command::AttachWagon {
            company_id,
            vehicle_id,
            wagon_def: TrainWagonDef::passenger_coach(),
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    let consist = kernel.world.train_consists.get(&vehicle_id).unwrap();
    assert_eq!(
        consist.wagons.len(),
        1,
        "the wagon must actually have been attached"
    );
    // TrainWagonDef::passenger_coach().cost == Money(1929).
    assert_eq!(
        kernel.world.companies[&company_id].money,
        Money(65_471),
        "AttachWagon must charge exactly the wagon definition's cost (1929) via the microkernel path"
    );
}

#[test]
fn attach_wagon_rejected_when_broke_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    // Exactly enough for the rail tile (100) plus the vehicle (32500); nothing
    // left over for the wagon (1929).
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Penniless Railways Co".into(),
            money: Money(32_600),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let orders_id = OrderListID(1);
    kernel.world.order_lists.insert(orders_id, Vec::new());

    let track_tile = TileIndex::new(3, 3);
    command_queue.submit(
        2,
        company_id,
        Command::BuildRail {
            company_id,
            tile: track_tile,
            track: Track::X,
            rail_type: RailType::Normal,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    // `VehicleKind::Ship`, not `Train` -- see the comment in
    // `attach_wagon_charges_the_hand_computed_cost_via_microkernel` on why
    // the consist is built directly below instead.
    command_queue.submit(
        3,
        company_id,
        Command::PurchaseVehicle {
            company_id,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: track_tile,
            order_list_id: orders_id,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    assert_eq!(kernel.world.companies[&company_id].money, Money(0));
    let vehicle_id = *kernel
        .world
        .vehicles
        .keys()
        .next()
        .expect("vehicle must exist");
    kernel.world.train_consists.insert(
        vehicle_id,
        transport_world::train::TrainConsist::new(
            vehicle_id,
            transport_world::train::TrainEngineDef::default_steam(),
            track_tile,
            Track::X,
        ),
    );

    command_queue.submit(
        4,
        company_id,
        Command::AttachWagon {
            company_id,
            vehicle_id,
            wagon_def: TrainWagonDef::passenger_coach(),
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    let consist = kernel.world.train_consists.get(&vehicle_id).unwrap();
    assert!(
        consist.wagons.is_empty(),
        "an unaffordable AttachWagon must not attach a wagon"
    );
    assert_eq!(kernel.world.companies[&company_id].money, Money(0));
}

#[test]
fn attach_wagon_charges_the_same_amount_via_simulator_and_microkernel() {
    let starting_money = Money(100_000);
    let track_tile = TileIndex::new(3, 3);

    let mut sim = Simulator::new(MapSize::new(20, 20));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x0000FF),
    );
    let sim_orders_id = OrderListID(1);
    sim.world.order_lists.insert(sim_orders_id, Vec::new());
    sim.world
        .map
        .build_rail(track_tile, Track::X, RailType::Normal, Some(sim_company))
        .unwrap();
    let sim_purchase = sim.process_command(Command::PurchaseVehicle {
        company_id: sim_company,
        engine_id: EngineID(1),
        kind: transport_types::enum_::VehicleKind::Train,
        position: track_tile,
        order_list_id: sim_orders_id,
    });
    let sim_vehicle_id = match sim_purchase {
        CommandResult::Success(CommandSuccess::VehiclePurchased(id)) => id,
        other => panic!("Expected vehicle purchased, got {other:?}"),
    };
    let money_before_wagon = sim.world.companies[&sim_company].money;
    let sim_result = sim.process_command(Command::AttachWagon {
        company_id: sim_company,
        vehicle_id: sim_vehicle_id,
        wagon_def: TrainWagonDef::passenger_coach(),
    });
    assert!(
        matches!(sim_result, CommandResult::Success(_)),
        "got {sim_result:?}"
    );
    let sim_cost = money_before_wagon.saturating_sub(sim.world.companies[&sim_company].money);

    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let api_company = CompanyID(1);
    command_queue.submit(
        1,
        api_company,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x0000FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let api_company = *kernel.world.companies.keys().next().expect("company must exist");
    let api_orders_id = OrderListID(1);
    kernel.world.order_lists.insert(api_orders_id, Vec::new());
    kernel
        .world
        .map
        .build_rail(track_tile, Track::X, RailType::Normal, Some(api_company))
        .unwrap();

    // `VehicleKind::Ship`, not `Train` -- see the comment in
    // `attach_wagon_charges_the_hand_computed_cost_via_microkernel` on why
    // the consist is built directly below instead.
    command_queue.submit(
        2,
        api_company,
        Command::PurchaseVehicle {
            company_id: api_company,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: track_tile,
            order_list_id: api_orders_id,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();
    let api_vehicle_id = *kernel
        .world
        .vehicles
        .keys()
        .next()
        .expect("vehicle must exist");
    kernel.world.train_consists.insert(
        api_vehicle_id,
        transport_world::train::TrainConsist::new(
            api_vehicle_id,
            transport_world::train::TrainEngineDef::default_steam(),
            track_tile,
            Track::X,
        ),
    );
    let money_before_wagon_api = kernel.world.companies[&api_company].money;

    command_queue.submit(
        3,
        api_company,
        Command::AttachWagon {
            company_id: api_company,
            vehicle_id: api_vehicle_id,
            wagon_def: TrainWagonDef::passenger_coach(),
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();

    let api_cost =
        money_before_wagon_api.saturating_sub(kernel.world.companies[&api_company].money);

    assert!(
        api_cost > Money::ZERO,
        "microkernel path must not attach a wagon for free"
    );
    assert_eq!(
        sim_cost, api_cost,
        "Simulator and the microkernel driver must charge the same wagon cost"
    );
    assert_eq!(sim_cost, Money(1_929));
}

#[test]
fn build_road_stop_charges_the_hand_computed_cost_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Bus Co".into(),
            money: Money(10_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let tile = TileIndex::new(5, 5);
    command_queue.submit(
        2,
        company_id,
        Command::BuildRoadStop {
            company_id,
            tile,
            stop_type: RoadStopType::BusStop,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.stations.len(),
        1,
        "the road stop must actually have been built"
    );
    assert_eq!(kernel.world.map.get(tile).unwrap().base.kind, TileKind::Road);
    assert_eq!(
        kernel.world.companies[&company_id].money,
        Money(9_800),
        "BuildRoadStop must charge exactly the hand-computed flat cost (200) via the microkernel path"
    );
}

#[test]
fn build_road_stop_rejected_when_broke_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Penniless Bus Co".into(),
            money: Money(1),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    let tile = TileIndex::new(5, 5);
    command_queue.submit(
        2,
        company_id,
        Command::BuildRoadStop {
            company_id,
            tile,
            stop_type: RoadStopType::BusStop,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert!(
        kernel.world.stations.is_empty(),
        "an unaffordable BuildRoadStop must not create a station"
    );
    assert!(kernel.world.tile_to_station.is_empty());
    assert_eq!(
        kernel.world.map.get(tile).unwrap().base.kind,
        TileKind::Clear,
        "an unaffordable BuildRoadStop must not touch the map"
    );
    assert_eq!(kernel.world.companies[&company_id].money, Money(1));
}

#[test]
fn build_road_stop_charges_the_same_amount_via_simulator_and_microkernel() {
    let starting_money = Money(10_000);
    let tile = TileIndex::new(5, 5);

    let mut sim = Simulator::new(MapSize::new(20, 20));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x0000FF),
    );
    let sim_result = sim.process_command(Command::BuildRoadStop {
        company_id: sim_company,
        tile,
        stop_type: RoadStopType::BusStop,
    });
    assert!(
        matches!(sim_result, CommandResult::Success(_)),
        "got {sim_result:?}"
    );
    let sim_cost = starting_money.saturating_sub(sim.world.companies[&sim_company].money);

    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let api_company = CompanyID(1);
    command_queue.submit(
        1,
        api_company,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x0000FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let api_company = *kernel.world.companies.keys().next().expect("company must exist");

    command_queue.submit(
        2,
        api_company,
        Command::BuildRoadStop {
            company_id: api_company,
            tile,
            stop_type: RoadStopType::BusStop,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.stations.len(),
        1,
        "microkernel path must have actually built the road stop"
    );
    let api_cost = starting_money.saturating_sub(kernel.world.companies[&api_company].money);

    assert!(
        api_cost > Money::ZERO,
        "microkernel path must not build a road stop for free"
    );
    assert_eq!(
        sim_cost, api_cost,
        "Simulator and the microkernel driver must charge the same road stop cost"
    );
    assert_eq!(sim_cost, Money(200));
}

/// Regression for Task 7d, Defect 4 (api-path half): identical shape to
/// `test_build_road_stop_attaches_to_the_same_nearby_station_across_many_fresh_hashmaps`
/// in `transport-sim`'s `test_road_vehicles.rs`, but for
/// `ApiSubsystemDriver::execute_command`'s own copy of the same "find a
/// nearby station to attach to" search, which had the identical
/// first-`HashMap`-match bug (`memory/safeguards.md` section 1). Fixed the
/// same way, and with the same rule, on both paths: sort candidates by
/// `StationID`, pick the lowest.
///
/// See the Simulator-side test for why the specific candidate `StationID`s
/// below (deliberately unsorted and non-contiguous -- the winner, 3, is
/// neither first nor last) and the 40-trial repetition -- a fresh
/// `Microkernel`/`World`, and so a fresh `HashMap` with its own
/// independently-seeded hasher, each time -- make this meaningful rather
/// than accidentally passing: under the buggy "first HashMap match" rule, at
/// least one of 40 independently-seeded hashers would overwhelmingly likely
/// iterate the six candidates in an order that picks something other than
/// `StationID(3)`.
#[test]
fn build_road_stop_attaches_to_the_same_nearby_station_across_many_fresh_hashmaps_via_microkernel(
) {
    let target_tile = TileIndex::new(20, 20);
    let candidates: [(u32, TileIndex); 6] = [
        (40, TileIndex::new(19, 19)),
        (3, TileIndex::new(19, 20)),
        (27, TileIndex::new(19, 21)),
        (11, TileIndex::new(20, 19)),
        (8, TileIndex::new(21, 19)),
        (19, TileIndex::new(21, 21)),
    ];
    let lowest = StationID(3);

    for trial in 0..40 {
        let mut kernel = Microkernel::new(MapSize::new(32, 32));
        let command_queue = Arc::new(CommandQueue::new());
        let event_ring = Arc::new(EventRingBuffer::new(32));
        let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
        kernel.register_driver(driver);

        let company_id = CompanyID(1);
        command_queue.submit(
            1,
            company_id,
            Command::CreateCompany {
                name: "Determinism Co".into(),
                money: Money(50_000),
                color: 0x00FF00,
            },
            CapabilityToken::System,
        );
        kernel.tick().unwrap();
        let company_id = *kernel.world.companies.keys().next().expect("company must exist");

        for &(id, tile) in &candidates {
            let sid = StationID(id);
            let mut station =
                transport_world::Station::new(sid, format!("Candidate {id}"), vec![tile]);
            station.company_id = Some(company_id);
            kernel.world.stations.insert(sid, station);
        }

        command_queue.submit(
            2,
            company_id,
            Command::BuildRoadStop {
                company_id,
                tile: target_tile,
                stop_type: RoadStopType::BusStop,
            },
            CapabilityToken::Company(company_id),
        );
        kernel.tick().unwrap();

        let chosen = *kernel
            .world
            .tile_to_station
            .get(&target_tile)
            .unwrap_or_else(|| panic!("trial {trial}: BuildRoadStop must register the new tile"));
        assert_eq!(
            chosen, lowest,
            "trial {trial}: must deterministically attach to the lowest-StationID \
             nearby candidate ({lowest:?}), not whichever station a HashMap \
             happened to iterate first"
        );
    }
}

#[test]
fn purchase_aircraft_charges_the_hand_computed_cost_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Airline Co".into(),
            money: Money(60_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    command_queue.submit(
        2,
        company_id,
        Command::BuildAirport {
            company_id,
            top_left: TileIndex::new(2, 2),
            airport_type: AirportType::SmallAirfield,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    // The small airport costs 7_200.
    assert_eq!(kernel.world.companies[&company_id].money, Money(52_800));
    let airport_id = *kernel
        .world
        .airports
        .keys()
        .next()
        .expect("airport must exist");

    command_queue.submit(
        3,
        company_id,
        Command::PurchaseAircraft {
            company_id,
            airport_id,
            aircraft_type: AircraftType::SmallPropeller,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.vehicles.len(),
        1,
        "the aircraft must actually have been purchased"
    );
    assert_eq!(kernel.world.aircraft.len(), 1);
    // AircraftDef::default_propeller costs Money(38_281).
    assert_eq!(
        kernel.world.companies[&company_id].money,
        Money(14_519),
        "PurchaseAircraft must charge exactly the aircraft's price (38281) via the microkernel path"
    );
}

#[test]
fn purchase_aircraft_rejected_when_broke_and_changes_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let company_id = CompanyID(1);
    // Exactly enough for the airport (7_200), nothing left for the aircraft.
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Penniless Airline Co".into(),
            money: Money(7_200),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel.world.companies.keys().next().expect("company must exist");

    command_queue.submit(
        2,
        company_id,
        Command::BuildAirport {
            company_id,
            top_left: TileIndex::new(2, 2),
            airport_type: AirportType::SmallAirfield,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    assert_eq!(kernel.world.companies[&company_id].money, Money(0));
    let airport_id = *kernel
        .world
        .airports
        .keys()
        .next()
        .expect("airport must exist");

    command_queue.submit(
        3,
        company_id,
        Command::PurchaseAircraft {
            company_id,
            airport_id,
            aircraft_type: AircraftType::SmallPropeller,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert!(
        kernel.world.vehicles.is_empty(),
        "an unaffordable PurchaseAircraft must not create a vehicle"
    );
    assert!(kernel.world.aircraft.is_empty());
    assert_eq!(kernel.world.companies[&company_id].money, Money(0));
}

#[test]
fn purchase_aircraft_charges_the_same_amount_via_simulator_and_microkernel() {
    let starting_money = Money(60_000);

    let mut sim = Simulator::new(MapSize::new(20, 20));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x0000FF),
    );
    let sim_airport_result = sim.process_command(Command::BuildAirport {
        company_id: sim_company,
        top_left: TileIndex::new(2, 2),
        airport_type: AirportType::SmallAirfield,
    });
    let sim_airport_id = match sim_airport_result {
        CommandResult::Success(CommandSuccess::AirportBuilt { airport_id, .. }) => airport_id,
        other => panic!("Expected AirportBuilt, got {other:?}"),
    };
    let money_before_aircraft = sim.world.companies[&sim_company].money;
    let sim_result = sim.process_command(Command::PurchaseAircraft {
        company_id: sim_company,
        airport_id: sim_airport_id,
        aircraft_type: AircraftType::SmallPropeller,
    });
    assert!(
        matches!(sim_result, CommandResult::Success(_)),
        "got {sim_result:?}"
    );
    let sim_cost = money_before_aircraft.saturating_sub(sim.world.companies[&sim_company].money);

    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let api_company = CompanyID(1);
    command_queue.submit(
        1,
        api_company,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x0000FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let api_company = *kernel.world.companies.keys().next().expect("company must exist");

    command_queue.submit(
        2,
        api_company,
        Command::BuildAirport {
            company_id: api_company,
            top_left: TileIndex::new(2, 2),
            airport_type: AirportType::SmallAirfield,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();
    let api_airport_id = *kernel
        .world
        .airports
        .keys()
        .next()
        .expect("airport must exist");
    let money_before_aircraft_api = kernel.world.companies[&api_company].money;

    command_queue.submit(
        3,
        api_company,
        Command::PurchaseAircraft {
            company_id: api_company,
            airport_id: api_airport_id,
            aircraft_type: AircraftType::SmallPropeller,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap();

    let api_cost =
        money_before_aircraft_api.saturating_sub(kernel.world.companies[&api_company].money);

    assert!(
        api_cost > Money::ZERO,
        "microkernel path must not purchase an aircraft for free"
    );
    assert_eq!(
        sim_cost, api_cost,
        "Simulator and the microkernel driver must charge the same aircraft purchase cost"
    );
    assert_eq!(sim_cost, Money(38_281));
}

// ---------------------------------------------------------------------------
// Whole-branch review, Finding 3: `Simulator::process_command_unified`'s
// `SellVehicle` arm reads `self.world.tick` -- which, since callers normally
// invoke `process_command` directly between `Simulator::tick()` calls,
// reflects however many ticks have ALREADY elapsed. `ApiSubsystemDriver::
// execute_command`'s copy instead read `ctx.tick`, the tick value
// `Microkernel::tick()` hands `Phase::Ingress` (where command handling runs)
// BEFORE that same cycle's own end-of-cycle `advance_tick()`. For a vehicle
// sold in the exact cycle that crosses a period boundary, this priced the
// API path's sale one whole depreciation step younger than the identical
// sale on the Simulator path. Fixed by having the API driver compute age
// from `Ticks(ctx.tick.0 + 1)`, matching the "advanced tick" convention
// `EconomyDriver` already uses for periodic running costs.
// ---------------------------------------------------------------------------

/// Sells an identical vehicle (same engine, same age at time of sale) via
/// both dispatch paths and asserts identical proceeds, with the sale
/// processed in the exact cycle that crosses the first period
/// boundary -- the scenario Finding 3 pinpoints as where the two paths used
/// to disagree.
#[test]
fn sell_vehicle_pays_identical_proceeds_via_simulator_and_microkernel_at_a_period_boundary() {
    let starting_money = Money(500_000);

    // -- `Simulator::process_command_unified` path: every setup command is
    // an immediate `process_command` call (no `tick()` involved), so
    // `built_at == Ticks(0)`; then exactly `TICKS_PER_MONTH` `tick()` calls to reach
    // the period boundary, then an immediate (untracked) sale. --
    let mut sim = Simulator::new(MapSize::new(16, 16));
    let sim_company = CompanyID(1);
    sim.world.companies.insert(
        sim_company,
        Company::new(sim_company, "Sim Co".into(), starting_money, 0x00FF00),
    );
    let sim_order_list_id = match sim.process_command(Command::CreateOrderList {}) {
        CommandResult::Success(CommandSuccess::OrderListCreated(id)) => id,
        other => panic!("expected an order list, got {other:?}"),
    };
    let sim_vehicle_id = match sim.process_command(Command::PurchaseVehicle {
        company_id: sim_company,
        engine_id: EngineID(1),
        kind: transport_types::enum_::VehicleKind::Ship,
        position: TileIndex::new(4, 4),
        order_list_id: sim_order_list_id,
    }) {
        CommandResult::Success(CommandSuccess::VehiclePurchased(id)) => id,
        other => panic!("expected a purchase, got {other:?}"),
    };
    assert_eq!(sim.world.vehicles[&sim_vehicle_id].built_at, Ticks(0));

    for _ in 0..transport_sim::TICKS_PER_MONTH {
        sim.tick();
    }
    let sim_before_sale = sim.world.companies[&sim_company].money;
    let sim_proceeds = match sim.process_command(Command::SellVehicle {
        company_id: sim_company,
        vehicle_id: sim_vehicle_id,
    }) {
        CommandResult::Success(CommandSuccess::VehicleSold { proceeds, .. }) => proceeds,
        other => panic!("expected a sale, got {other:?}"),
    };
    assert_eq!(
        sim_proceeds,
        Money(25_792),
        "one month old: 32500 less 8 permille, times RESALE_PERMILLE(800) / 1000"
    );
    let sim_delta = sim_before_sale.saturating_sub(sim.world.companies[&sim_company].money);
    assert_eq!(
        sim_delta,
        Money(0).saturating_sub(sim_proceeds),
        "sanity check: the Simulator's balance change must equal -proceeds"
    );

    // -- `ApiSubsystemDriver::execute_command` / microkernel path: ALL setup
    // commands are submitted before the FIRST `tick()` call, so they process
    // within that one Ingress phase (ctx.tick == 0) -- matching
    // `built_at == Ticks(0)` above. Then empty ticks, then the
    // `SellVehicle` command is submitted and processed by the last
    // `tick()` call of the month -- i.e. exactly as many completed ticks as the
    // Simulator side above, with the sale landing IN the cycle that crosses
    // the boundary rather than after an extra one. --
    let mut kernel = Microkernel::new(MapSize::new(16, 16));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let seed_company_id = CompanyID(0);
    command_queue.submit(
        1,
        seed_company_id,
        Command::CreateCompany {
            name: "Api Co".into(),
            money: starting_money,
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );
    command_queue.submit(
        2,
        seed_company_id,
        Command::CreateOrderList {},
        CapabilityToken::Company(seed_company_id),
    );
    let seed_order_list_id = OrderListID(0);
    command_queue.submit(
        3,
        seed_company_id,
        Command::PurchaseVehicle {
            company_id: seed_company_id,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: TileIndex::new(4, 4),
            order_list_id: seed_order_list_id,
        },
        CapabilityToken::Company(seed_company_id),
    );
    kernel.tick().unwrap(); // all three process in this ONE cycle, ctx.tick == 0

    let api_company = *kernel
        .world
        .companies
        .keys()
        .next()
        .expect("company must exist");
    let api_vehicle_id = *kernel
        .world
        .vehicles
        .keys()
        .next()
        .expect("vehicle must exist");
    assert_eq!(kernel.world.vehicles[&api_vehicle_id].built_at, Ticks(0));

    for _ in 0..transport_sim::TICKS_PER_MONTH - 2 {
        kernel.tick().unwrap();
    }
    assert_eq!(kernel.world.tick, Ticks(transport_sim::TICKS_PER_MONTH - 1));

    let api_before_sale = kernel.world.companies[&api_company].money;
    command_queue.submit(
        4,
        api_company,
        Command::SellVehicle {
            company_id: api_company,
            vehicle_id: api_vehicle_id,
        },
        CapabilityToken::Company(api_company),
    );
    kernel.tick().unwrap(); // the month's last tick(): the sale sees ctx.tick one short of the boundary
    assert_eq!(kernel.world.tick, Ticks(transport_sim::TICKS_PER_MONTH));
    let api_proceeds = kernel.world.companies[&api_company]
        .money
        .saturating_sub(api_before_sale);

    assert!(!kernel.world.vehicles.contains_key(&api_vehicle_id));
    assert_eq!(
        sim_proceeds, api_proceeds,
        "selling the identical vehicle at the identical wall-clock moment \
         (one month of completed ticks since purchase) must pay identical proceeds \
         on both dispatch paths: Simulator {sim_proceeds:?} vs microkernel \
         {api_proceeds:?}"
    );
}

// ---------------------------------------------------------------------------
// Whole-branch review, Finding 4: `ApiSubsystemDriver::execute_command`'s
// `BuildBridge` and `BuildTunnel` arms charged and built without ANY of the
// occupancy/terrain/station-span validation `Simulator::
// process_command_unified`'s copies apply -- the same "charging for
// nothing" class of defect already fixed for `BuildStation` and
// `PurchaseVehicle` in earlier tasks. Each test below builds one bridge/
// tunnel successfully, then attempts a second one across the exact same
// tiles: `Simulator` rejects this (the tiles are already occupied by the
// first structure), so the microkernel path must reject it too -- costing
// nothing and creating nothing.
// ---------------------------------------------------------------------------

#[test]
fn build_bridge_over_an_existing_bridge_is_rejected_and_costs_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(32, 32));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let seed_company_id = CompanyID(0);
    command_queue.submit(
        1,
        seed_company_id,
        Command::CreateCompany {
            name: "Bridge Co".into(),
            money: Money(500_000),
            color: 0x0000FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel
        .world
        .companies
        .keys()
        .next()
        .expect("company must exist");
    carve_bridge_terrain(&mut kernel.world.map);

    // First bridge: must succeed normally.
    command_queue.submit(
        2,
        company_id,
        Command::BuildBridge {
            company_id,
            start_tile: TileIndex::new(10, 10),
            end_tile: TileIndex::new(13, 10),
            transport_mode: TransportMode::Rail,
            bridge_type: BridgeType::SteelGirder,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    assert_eq!(kernel.world.bridges.len(), 1, "the first bridge must have been built");

    // Second bridge across the EXACT SAME tiles: `Simulator::
    // process_command_unified`'s `BuildBridge` arm rejects this via its
    // `tile_to_bridge`/`tile_to_tunnel` occupancy check (lib.rs), which the
    // microkernel path previously had no equivalent of at all -- it would
    // charge for and silently clobber the tile/bridge state of the first
    // bridge.
    let money_before_second = kernel.world.companies[&company_id].money;
    command_queue.submit(
        3,
        company_id,
        Command::BuildBridge {
            company_id,
            start_tile: TileIndex::new(10, 10),
            end_tile: TileIndex::new(13, 10),
            transport_mode: TransportMode::Rail,
            bridge_type: BridgeType::SteelGirder,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.bridges.len(),
        1,
        "a bridge rejected for occupying already-bridged tiles must not create a second bridge"
    );
    assert_eq!(
        kernel.world.companies[&company_id].money, money_before_second,
        "a rejected BuildBridge must leave the company's balance EXACTLY unchanged"
    );
}

#[test]
fn build_tunnel_over_an_existing_tunnel_is_rejected_and_costs_nothing_via_microkernel() {
    let mut kernel = Microkernel::new(MapSize::new(32, 32));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(32));
    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let seed_company_id = CompanyID(0);
    command_queue.submit(
        1,
        seed_company_id,
        Command::CreateCompany {
            name: "Tunnel Co".into(),
            money: Money(500_000),
            color: 0x9900FF,
        },
        CapabilityToken::System,
    );
    kernel.tick().unwrap();
    let company_id = *kernel
        .world
        .companies
        .keys()
        .next()
        .expect("company must exist");
    carve_tunnel_terrain(&mut kernel.world.map);

    // First tunnel: must succeed normally.
    command_queue.submit(
        2,
        company_id,
        Command::BuildTunnel {
            company_id,
            start_tile: TileIndex::new(11, 15),
            end_tile: Some(TileIndex::new(14, 15)),
            transport_mode: TransportMode::Rail,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();
    assert_eq!(kernel.world.tunnels.len(), 1, "the first tunnel must have been bored");

    // Second tunnel across the EXACT SAME tiles: `Simulator::
    // process_command_unified`'s `BuildTunnel` arm rejects this via its
    // `tile_to_bridge`/`tile_to_tunnel` occupancy check, which the
    // microkernel path previously had no equivalent of at all.
    let money_before_second = kernel.world.companies[&company_id].money;
    command_queue.submit(
        3,
        company_id,
        Command::BuildTunnel {
            company_id,
            start_tile: TileIndex::new(11, 15),
            end_tile: Some(TileIndex::new(14, 15)),
            transport_mode: TransportMode::Rail,
        },
        CapabilityToken::Company(company_id),
    );
    kernel.tick().unwrap();

    assert_eq!(
        kernel.world.tunnels.len(),
        1,
        "a tunnel rejected for occupying already-bored tiles must not create a second tunnel"
    );
    assert_eq!(
        kernel.world.companies[&company_id].money, money_before_second,
        "a rejected BuildTunnel must leave the company's balance EXACTLY unchanged"
    );
}

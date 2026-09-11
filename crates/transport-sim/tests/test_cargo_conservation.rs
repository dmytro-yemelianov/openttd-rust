use transport_sim::{
    compute_cargo_payment, CargoPacket, CargoPacketQueue, Command, CommandResult, CommandSuccess,
    Simulator,
};
use transport_types::enum_::{CargoClass, OrderType, VehicleKind};
use transport_types::unit::{CargoAmount, Money, Ticks};
use transport_types::{CargoPacketID, CargoType, EngineID, StationID, TileIndex};
use transport_world::definitions::Cargo;
use transport_world::map::MapSize;

fn unwrap_success(result: CommandResult) -> CommandSuccess {
    match result {
        CommandResult::Success(s) => s,
        CommandResult::Failure(f) => panic!("Command failed: {f:?}"),
    }
}

#[test]
fn test_cargo_packet_exact_split_and_merge_invariants() {
    let original = CargoPacket::with_feeder_share(
        CargoPacketID(1),
        CargoType(2),
        100,
        StationID(5),
        Ticks(42),
        Money(1055), // Non-multiple of 100 to test rounding preservation
    );

    // Split into 35 and 65
    let (p1, p2) = original.split(35, CargoPacketID(2)).unwrap();
    assert_eq!(p1.count, 35);
    assert_eq!(p2.count, 65);
    assert_eq!(p1.count + p2.count, original.count);

    // Feeder shares must sum to exact original without losing a single coin
    assert_eq!(
        p1.feeder_share.0 + p2.feeder_share.0,
        original.feeder_share.0
    );
    assert_eq!(p1.feeder_share, Money(369));
    assert_eq!(p2.feeder_share, Money(686));

    // Re-merge
    let mut merged = p1;
    merged.merge(p2).unwrap();
    assert_eq!(merged.count, 100);
    assert_eq!(merged.feeder_share, original.feeder_share);
    assert_eq!(merged.loaded_at_tick, original.loaded_at_tick);
}

#[test]
fn test_cargo_packet_queue_partial_split_conservation() {
    let mut queue = CargoPacketQueue::new();
    queue.push(CargoPacket::with_feeder_share(
        CargoPacketID(10),
        CargoType(0),
        50,
        StationID(1),
        Ticks(100),
        Money(500),
    ));
    queue.push(CargoPacket::with_feeder_share(
        CargoPacketID(11),
        CargoType(0),
        80,
        StationID(1),
        Ticks(120),
        Money(800),
    ));

    let initial_count = queue.total_count();
    let initial_feeder = queue.total_feeder_share();
    assert_eq!(initial_count, 130);
    assert_eq!(initial_feeder, Money(1300));

    let mut id_counter = 20;
    let taken = queue.take_up_to(70, || {
        id_counter += 1;
        CargoPacketID(id_counter)
    });

    let taken_count: u32 = taken.iter().map(|p| p.count).sum();
    let taken_feeder: i64 = taken.iter().map(|p| p.feeder_share.0).sum();

    assert_eq!(taken_count, 70);
    assert_eq!(queue.total_count(), 60);

    // Exact count and feeder conservation
    assert_eq!(taken_count + queue.total_count(), initial_count);
    assert_eq!(taken_feeder + queue.total_feeder_share().0, initial_feeder.0);
}

#[test]
fn test_station_vehicle_transfer_cargo_conservation_and_capacity() {
    let mut sim = Simulator::new(MapSize::new(16, 16));

    // Register cargo type 0 (Passengers)
    sim.world.cargo_types.insert(
        CargoType(0),
        Cargo::new(
            CargoType(0),
            "Passengers".to_string(),
            CargoClass::Passenger,
        ),
    );

    let cid = match unwrap_success(sim.process_command(Command::CreateCompany {
        name: "Shipping Ltd".to_string(),
        money: Money(1_000_000),
        color: 2,
    })) {
        CommandSuccess::CompanyCreated(id) => id,
        other => panic!("Expected CompanyCreated, got {other:?}"),
    };

    // Build Station at tile (2, 2)
    let station_tile = TileIndex::new(2, 2);
    let sid = match unwrap_success(sim.process_command(Command::BuildStation {
        company_id: cid,
        name: "Harbor".to_string(),
        tiles: vec![station_tile],
    })) {
        CommandSuccess::StationBuilt(id) => id,
        other => panic!("Expected StationBuilt, got {other:?}"),
    };

    // Add 120 waiting units at station
    let station = sim.world.stations.get_mut(&sid).unwrap();
    station.add_waiting_cargo(CargoType(0), CargoAmount(120));

    let station_waiting_before = station
        .get_goods(CargoType(0))
        .map(|g| g.amount.0)
        .unwrap_or(0);
    assert_eq!(station_waiting_before, 120);

    // Create Order List visiting harbor
    let olid = match unwrap_success(sim.process_command(Command::CreateOrderList {})) {
        CommandSuccess::OrderListCreated(id) => id,
        other => panic!("Expected OrderListCreated, got {other:?}"),
    };
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id: olid,
        order: OrderType::GoToStation {
            station_id: sid,
            conditions: None,
        },
    }));

    // Purchase vehicle positioned at harbor
    let vid = match unwrap_success(sim.process_command(Command::PurchaseVehicle {
        company_id: cid,
        engine_id: EngineID(1),
        kind: VehicleKind::Ship,
        position: station_tile,
        order_list_id: olid,
    })) {
        CommandSuccess::VehiclePurchased(id) => id,
        other => panic!("Expected VehiclePurchased, got {other:?}"),
    };

    let vehicle_cargo_before: u32 = sim
        .world
        .vehicles
        .get(&vid)
        .unwrap()
        .cargo
        .iter()
        .map(|(_, a)| a.0)
        .sum();
    assert_eq!(vehicle_cargo_before, 0);

    // Execute LoadCargo command
    unwrap_success(sim.process_command(Command::LoadCargo {
        vehicle_id: vid,
        station_id: sid,
        cargo_type: CargoType(0),
        amount: CargoAmount(50),
    }));

    let station_after = sim.world.stations.get(&sid).unwrap();
    let station_waiting_after = station_after
        .get_goods(CargoType(0))
        .map(|g| g.amount.0)
        .unwrap_or(0);

    let vehicle_after = sim.world.vehicles.get(&vid).unwrap();
    let vehicle_cargo_after: u32 = vehicle_after.cargo.iter().map(|(_, a)| a.0).sum();

    // Verify strict conservation:
    // station_waiting_before + vehicle_cargo_before == station_waiting_after + vehicle_cargo_after
    assert_eq!(
        station_waiting_before + vehicle_cargo_before,
        station_waiting_after + vehicle_cargo_after
    );
    assert_eq!(vehicle_cargo_after, 50);
    assert_eq!(station_waiting_after, 70);

    // Verify payment computation
    let payment = compute_cargo_payment(50, 10, 50, Money(100));
    assert!(payment.0 > 0);
}

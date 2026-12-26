use transport_sim::{Command, CommandResult, CommandSuccess, Simulator};
use transport_types::unit::{CargoAmount, Money, Ticks};
use transport_types::{CargoType, CompanyID, StationID, TileIndex, VehicleID};
use transport_world::cargo_packet::CargoPacket;
use transport_world::map::MapSize;
use transport_world::{Company, Station};

fn unwrap_success(result: CommandResult) -> CommandSuccess {
    match result {
        CommandResult::Success(s) => s,
        CommandResult::Failure(f) => panic!("Command failed: {f:?}"),
    }
}

#[test]
fn vehicle_packets_and_aggregate_cargo_agree() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Provenance Co".into(), Money(50_000), 0x00FF00),
    );

    let station_id = StationID(1);
    sim.world.stations.insert(
        station_id,
        Station::new(station_id, "Origin".into(), vec![TileIndex::new(4, 4)]),
    );
    sim.world.rebuild_derived_indexes();

    let _vehicle_id = VehicleID(1);
    // A vehicle that has loaded 20 units of cargo 0 at station 1 on tick 7.
    let mut packets = transport_world::cargo_packet::CargoPacketQueue::new();
    packets.push(CargoPacket::new(
        transport_types::CargoPacketID(1),
        CargoType(0),
        20,
        station_id,
        Ticks(7),
    ));

    let totals = packets.totals();
    assert_eq!(totals, vec![(CargoType(0), CargoAmount(20))]);
}

#[test]
fn loading_a_vehicle_records_its_source_station_and_tick() {
    use transport_types::enum_::{OrderType, VehicleKind, VehicleState};
    use transport_types::{EngineID, OrderListID};
    use transport_world::entities::Vehicle;

    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Provenance Co".into(), Money(50_000), 0x00FF00),
    );

    let origin = StationID(1);
    let origin_tile = TileIndex::new(4, 4);
    let mut station = Station::new(origin, "Origin".into(), vec![origin_tile]);
    station.add_waiting_cargo(CargoType(0), CargoAmount(20));
    sim.world.stations.insert(origin, station);

    // A one-order list that keeps the vehicle parked at `origin`: without it,
    // `advance_vehicle_orders` sees an empty/missing order list and resets
    // the vehicle to `Idle` before cargo transfer runs on the same tick, so
    // the cargo transfer step never observes a `Loading` vehicle.
    let order_list_id = OrderListID(0);
    sim.world.order_lists.insert(
        order_list_id,
        vec![OrderType::GoToStation {
            station_id: origin,
            conditions: None,
        }],
    );

    // Place a vehicle already in Loading state on the station tile, so the
    // logistics driver picks cargo up on the very next tick. No pathfinding
    // is involved: this test is about provenance, not movement.
    let vehicle_id = VehicleID(1);
    let mut vehicle = Vehicle::new(
        vehicle_id,
        company_id,
        EngineID(1),
        VehicleKind::RoadVehicle,
        origin_tile,
        order_list_id,
    );
    vehicle.state = VehicleState::Loading;
    sim.world.vehicles.insert(vehicle_id, vehicle);
    sim.world.rebuild_derived_indexes();

    // `Simulator::tick()` runs cargo transfer before it advances `world.tick`,
    // so the tick a packet records is the value `world.tick` held going into
    // the tick that loaded it, not the value left behind afterwards. Capture
    // that pre-advance value at the moment loading actually happens.
    let mut loaded_on_tick = None;
    for _ in 0..5 {
        let tick_before = sim.world.tick;
        sim.tick();
        if !sim.world.vehicles[&vehicle_id].cargo.is_empty() {
            loaded_on_tick = Some(tick_before);
            break;
        }
    }

    let vehicle = &sim.world.vehicles[&vehicle_id];
    assert!(
        !vehicle.cargo.is_empty(),
        "the driver must have loaded cargo for this test to mean anything"
    );

    // The packets must account for exactly the cargo the vehicle holds...
    let mut aggregate = vehicle.cargo.clone();
    aggregate.sort_by_key(|(t, _)| t.0);
    assert_eq!(vehicle.packets.totals(), aggregate);

    // ...and must carry the provenance the aggregate cannot.
    let packet = vehicle.packets.iter().next().expect("a packet was loaded");
    assert_eq!(packet.source_station, origin);
    assert_eq!(
        packet.loaded_at_tick,
        loaded_on_tick.expect("cargo loaded, so a tick must have been recorded")
    );
}

/// `Command::LoadCargo` and `Command::UnloadCargo` are a second mutation path
/// for `vehicle.cargo`, separate from the tick-driven logistics driver. Both
/// must keep `vehicle.packets` in exact step with `vehicle.cargo`: loading
/// must create a matching packet (otherwise `packets` under-states what the
/// vehicle carries) and unloading must remove the same amount from `packets`
/// (otherwise `packets` over-states it -- stale packets that outlive the
/// cargo they describe, which is the bug this test guards against).
#[test]
fn load_and_unload_commands_keep_packets_in_step_with_cargo() {
    use transport_types::enum_::VehicleKind;
    use transport_types::EngineID;

    let mut sim = Simulator::new(MapSize::new(16, 16));

    let company_id = match unwrap_success(sim.process_command(Command::CreateCompany {
        name: "Provenance Freight".to_string(),
        money: Money(1_000_000),
        color: 0x00FF00,
    })) {
        CommandSuccess::CompanyCreated(id) => id,
        other => panic!("Expected CompanyCreated, got {other:?}"),
    };

    let station_tile = TileIndex::new(2, 2);
    let station_id = match unwrap_success(sim.process_command(Command::BuildStation {
        company_id,
        name: "Harbor".to_string(),
        tiles: vec![station_tile],
    })) {
        CommandSuccess::StationBuilt(id) => id,
        other => panic!("Expected StationBuilt, got {other:?}"),
    };

    sim.world
        .stations
        .get_mut(&station_id)
        .unwrap()
        .add_waiting_cargo(CargoType(0), CargoAmount(100));

    let order_list_id = match unwrap_success(sim.process_command(Command::CreateOrderList {})) {
        CommandSuccess::OrderListCreated(id) => id,
        other => panic!("Expected OrderListCreated, got {other:?}"),
    };

    let vehicle_id = match unwrap_success(sim.process_command(Command::PurchaseVehicle {
        company_id,
        engine_id: EngineID(1),
        kind: VehicleKind::Ship,
        position: station_tile,
        order_list_id,
    })) {
        CommandSuccess::VehiclePurchased(id) => id,
        other => panic!("Expected VehiclePurchased, got {other:?}"),
    };

    // Load 50 units through the command handler (not the tick-driven driver).
    unwrap_success(sim.process_command(Command::LoadCargo {
        vehicle_id,
        station_id,
        cargo_type: CargoType(0),
        amount: CargoAmount(50),
    }));

    let vehicle = &sim.world.vehicles[&vehicle_id];
    assert!(
        !vehicle.cargo.is_empty(),
        "LoadCargo must have loaded cargo for this test to mean anything"
    );
    let mut cargo_after_load = vehicle.cargo.clone();
    cargo_after_load.sort_by_key(|(t, _)| t.0);
    assert_eq!(
        vehicle.packets.totals(),
        cargo_after_load,
        "Command::LoadCargo must create a matching packet, not just update the aggregate"
    );
    let packet_units_after_load = vehicle.packets.total_count();

    // Partially unload 20 of the 50 units through the command handler.
    unwrap_success(sim.process_command(Command::UnloadCargo {
        vehicle_id,
        station_id,
        cargo_type: CargoType(0),
        amount: CargoAmount(20),
    }));

    let vehicle = &sim.world.vehicles[&vehicle_id];
    let remaining_cargo: u32 = vehicle.cargo.iter().map(|(_, a)| a.0).sum();
    assert_eq!(remaining_cargo, 30, "sanity check: 50 - 20 == 30 in cargo");

    let mut cargo_after_unload = vehicle.cargo.clone();
    cargo_after_unload.sort_by_key(|(t, _)| t.0);
    assert_eq!(
        vehicle.packets.totals(),
        cargo_after_unload,
        "Command::UnloadCargo must remove the same amount from packets as it \
         removes from cargo, not leave stale packets behind"
    );

    let packet_units_after_unload = vehicle.packets.total_count();
    assert!(
        packet_units_after_unload < packet_units_after_load,
        "packets must shrink on unload: {packet_units_after_unload} was not less than {packet_units_after_load}"
    );
}

//! Task 3: delivery revenue paid from distance, transit time and cargo
//! factors, wired into every live cargo-unloading path.
//!
//! `transport_economy::delivery_revenue` (Task 1) is the single source of
//! truth for the payment rule. These tests check both engines that unload
//! cargo automatically on every tick -- `Simulator::handle_cargo_transfer`
//! and `LogisticsDriver` (run through `Microkernel`) -- actually call it with
//! the vehicle's real packet provenance, rather than the old flat
//! `amount * 10` stub.

use transport_economy::{delivery_revenue, CargoPaymentParams};
use transport_types::unit::Money;

#[test]
fn a_fast_long_haul_beats_a_slow_one_of_the_same_size() {
    let cargo = CargoPaymentParams {
        payment_factor: 150,
        payment_factor_percentage: 100,
        penalty_factor: 0,
    };
    let fast = delivery_revenue(40, 60, 45, cargo);
    let slow = delivery_revenue(40, 60, 700, cargo);
    assert!(fast > slow);
}

#[test]
fn delivery_pays_more_than_the_old_flat_rate_for_a_long_well_run_haul() {
    // The stub paid `amount * 10` regardless of distance or speed. A 40 unit
    // delivery over 60 tiles delivered promptly must now beat that, otherwise
    // long-haul routes are worse off than before.
    let cargo = CargoPaymentParams {
        payment_factor: 150,
        payment_factor_percentage: 100,
        penalty_factor: 0,
    };
    assert!(delivery_revenue(40, 60, 45, cargo) > Money(400));
}

/// `Simulator::handle_cargo_transfer` is one of the two live engines that
/// unload a vehicle's cargo automatically (used by transport-cli,
/// transport-wasm, and most transport-sim tests). It must pay exactly what
/// `delivery_revenue` says for the real distance travelled (recorded on the
/// packet at load time via its `source_station`) and the real transit time
/// (`loaded_at_tick` vs. the tick delivery happens), not a flat per-unit
/// rate.
#[test]
fn simulator_pays_delivery_revenue_matching_the_pure_rule() {
    use transport_sim::{Command, CommandResult, CommandSuccess, Simulator};
    use transport_types::enum_::{OrderType, VehicleKind};
    use transport_types::unit::CargoAmount;
    use transport_types::{CargoType, CompanyID, EngineID, StationID, TileIndex};
    use transport_world::map::MapSize;
    use transport_world::{Company, Station};

    fn unwrap_success(result: CommandResult) -> CommandSuccess {
        match result {
            CommandResult::Success(s) => s,
            CommandResult::Failure(f) => panic!("Command failed: {f:?}"),
        }
    }

    let mut sim = Simulator::new(MapSize::new(16, 16));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Revenue Co".into(), Money(100_000), 0x00FF00),
    );

    let origin = StationID(1);
    let origin_tile = TileIndex::new(2, 2);
    let mut origin_station = Station::new(origin, "Origin".into(), vec![origin_tile]);
    origin_station.add_waiting_cargo(CargoType(0), CargoAmount(30));
    sim.world.stations.insert(origin, origin_station);

    // 5 tiles due east: with the simple 1-tile-per-tick movement model, this
    // gives a known, exact transit time (5 ticks) to check the rule against.
    let destination = StationID(2);
    let destination_tile = TileIndex::new(7, 2);
    let destination_station = Station::new(destination, "Destination".into(), vec![destination_tile]);
    sim.world.stations.insert(destination, destination_station);
    sim.world.rebuild_derived_indexes();

    let order_list_id = match unwrap_success(sim.process_command(Command::CreateOrderList {})) {
        CommandSuccess::OrderListCreated(id) => id,
        other => panic!("Expected OrderListCreated, got {other:?}"),
    };
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id,
        order: OrderType::GoToStation {
            station_id: origin,
            conditions: None,
        },
    }));
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id,
        order: OrderType::GoToStation {
            station_id: destination,
            conditions: None,
        },
    }));

    let vehicle_id = match unwrap_success(sim.process_command(Command::PurchaseVehicle {
        company_id,
        engine_id: EngineID(1),
        kind: VehicleKind::Ship,
        position: origin_tile,
        order_list_id,
    })) {
        CommandSuccess::VehiclePurchased(id) => id,
        other => panic!("Expected VehiclePurchased, got {other:?}"),
    };

    let balance_before = sim.world.companies[&company_id].money;

    let mut loaded_at_tick = None;
    let mut delivered_tick = None;
    let mut delivered_amount = None;
    for _ in 0..30 {
        let tick_before = sim.world.tick;
        sim.tick();
        let vehicle = &sim.world.vehicles[&vehicle_id];
        if loaded_at_tick.is_none() && !vehicle.cargo.is_empty() {
            loaded_at_tick = Some(tick_before);
        }
        if loaded_at_tick.is_some() && vehicle.cargo.is_empty() && delivered_tick.is_none() {
            delivered_tick = Some(tick_before);
            delivered_amount = sim.world.stations[&destination]
                .get_goods(CargoType(0))
                .map(|g| g.delivered_since_last_visit.0);
            break;
        }
    }

    let loaded_at_tick =
        loaded_at_tick.expect("the driver must have loaded cargo for this test to mean anything");
    let delivered_tick = delivered_tick
        .expect("the vehicle must have delivered its cargo for this test to mean anything");
    let delivered_amount =
        delivered_amount.expect("destination station must show delivered goods");
    assert_eq!(delivered_amount, 30, "sanity check: all 30 loaded units arrived");

    let distance = 5; // Manhattan distance between (2, 2) and (7, 2).
    let transit_ticks = delivered_tick.0 - loaded_at_tick.0;
    assert_eq!(transit_ticks, distance, "sanity check: 1 tile per tick");

    // CargoType(0) is seeded by `World::new` with every payment field at 0,
    // which `delivery_revenue` resolves to the tuning defaults.
    let cargo_params = CargoPaymentParams {
        payment_factor: 0,
        payment_factor_percentage: 0,
        penalty_factor: 0,
    };
    let expected_revenue = delivery_revenue(delivered_amount, distance, transit_ticks, cargo_params);

    let balance_after = sim.world.companies[&company_id].money;
    assert_eq!(
        balance_after,
        Money(balance_before.0 + expected_revenue.0),
        "revenue paid must match transport_economy::delivery_revenue exactly, \
         not a flat per-unit rate"
    );
}

/// `LogisticsDriver`, run through `Microkernel`, is the other live engine
/// that unloads cargo automatically (used by transport-api, transport-orm,
/// and AI tests). It must pay exactly the same thing
/// `Simulator::handle_cargo_transfer` does for an identical delivery --
/// calling the same `delivery_revenue` function, not a second copy of the
/// old flat rate.
#[test]
fn microkernel_logistics_driver_pays_delivery_revenue_matching_the_pure_rule() {
    use transport_sim::drivers::{LogisticsDriver, MovementDriver};
    use transport_sim::kernel::Microkernel;
    use transport_types::enum_::{OrderType, VehicleKind, VehicleState};
    use transport_types::unit::CargoAmount;
    use transport_types::{CargoType, CompanyID, EngineID, OrderListID, StationID, TileIndex, VehicleID};
    use transport_world::entities::Vehicle;
    use transport_world::map::MapSize;
    use transport_world::{Company, Station};

    let mut kernel = Microkernel::new(MapSize::new(16, 16));
    let company_id = CompanyID(1);
    kernel.world.companies.insert(
        company_id,
        Company::new(company_id, "Microkernel Revenue Co".into(), Money(100_000), 0x00FF00),
    );

    let origin = StationID(1);
    let origin_tile = TileIndex::new(2, 2);
    let mut origin_station = Station::new(origin, "Origin".into(), vec![origin_tile]);
    origin_station.company_id = Some(company_id);
    origin_station.add_waiting_cargo(CargoType(0), CargoAmount(30));
    kernel.world.stations.insert(origin, origin_station);

    let destination = StationID(2);
    let destination_tile = TileIndex::new(7, 2);
    let mut destination_station =
        Station::new(destination, "Destination".into(), vec![destination_tile]);
    destination_station.company_id = Some(company_id);
    kernel.world.stations.insert(destination, destination_station);
    kernel.world.rebuild_derived_indexes();

    let order_list_id = OrderListID(0);
    kernel.world.order_lists.insert(
        order_list_id,
        vec![
            OrderType::GoToStation {
                station_id: origin,
                conditions: None,
            },
            OrderType::GoToStation {
                station_id: destination,
                conditions: None,
            },
        ],
    );

    let vehicle_id = VehicleID(1);
    let mut vehicle = Vehicle::new(
        vehicle_id,
        company_id,
        EngineID(1),
        VehicleKind::Ship,
        origin_tile,
        order_list_id,
    );
    vehicle.state = VehicleState::Idle;
    kernel.world.vehicles.insert(vehicle_id, vehicle);

    kernel.register_driver(MovementDriver::new());
    kernel.register_driver(LogisticsDriver::new());

    let balance_before = kernel.world.companies[&company_id].money;

    let mut loaded_at_tick = None;
    let mut delivered_tick = None;
    let mut delivered_amount = None;
    for _ in 0..30 {
        let tick_before = kernel.world.tick;
        kernel.tick().expect("microkernel tick failed");
        let vehicle = &kernel.world.vehicles[&vehicle_id];
        if loaded_at_tick.is_none() && !vehicle.cargo.is_empty() {
            loaded_at_tick = Some(tick_before);
        }
        if loaded_at_tick.is_some() && vehicle.cargo.is_empty() && delivered_tick.is_none() {
            delivered_tick = Some(tick_before);
            delivered_amount = kernel.world.stations[&destination]
                .get_goods(CargoType(0))
                .map(|g| g.delivered_since_last_visit.0);
            break;
        }
    }

    let loaded_at_tick =
        loaded_at_tick.expect("the driver must have loaded cargo for this test to mean anything");
    let delivered_tick = delivered_tick
        .expect("the vehicle must have delivered its cargo for this test to mean anything");
    let delivered_amount =
        delivered_amount.expect("destination station must show delivered goods");
    assert_eq!(delivered_amount, 30, "sanity check: all 30 loaded units arrived");

    let distance = 5; // Manhattan distance between (2, 2) and (7, 2).
    let transit_ticks = delivered_tick.0 - loaded_at_tick.0;
    assert_eq!(transit_ticks, distance, "sanity check: 1 tile per tick");

    let cargo_params = CargoPaymentParams {
        payment_factor: 0,
        payment_factor_percentage: 0,
        penalty_factor: 0,
    };
    let expected_revenue = delivery_revenue(delivered_amount, distance, transit_ticks, cargo_params);

    let balance_after = kernel.world.companies[&company_id].money;
    assert_eq!(
        balance_after,
        Money(balance_before.0 + expected_revenue.0),
        "revenue paid must match transport_economy::delivery_revenue exactly, \
         not a flat per-unit rate"
    );
}

/// Task 3 fix round 1, Ruling B: every cargo-unload path must pay the same
/// revenue for an identical delivery. `Command::UnloadCargo`
/// (`Simulator::process_command`) and the automatic tick-driven logistics
/// path (`Simulator::handle_cargo_transfer`) are two independent pieces of
/// code that both remove cargo and packets from a vehicle and credit its
/// company; this pins them together so they cannot silently pay different
/// amounts for the same delivery.
#[test]
fn command_unload_cargo_pays_the_same_revenue_as_the_automatic_logistics_path() {
    use transport_sim::{Command, CommandResult, CommandSuccess, Simulator};
    use transport_types::enum_::{OrderType, VehicleKind};
    use transport_types::unit::{CargoAmount, Ticks};
    use transport_types::{
        CargoPacketID, CargoType, CompanyID, EngineID, OrderListID, StationID, TileIndex,
        VehicleID,
    };
    use transport_world::cargo_packet::CargoPacket;
    use transport_world::entities::Vehicle;
    use transport_world::map::MapSize;
    use transport_world::{Company, Station};

    fn unwrap_success(result: CommandResult) -> CommandSuccess {
        match result {
            CommandResult::Success(s) => s,
            CommandResult::Failure(f) => panic!("Command failed: {f:?}"),
        }
    }

    // Both scenarios carry an identical vehicle: 25 units of CargoType(0),
    // loaded at station 1 (tile (2,2)) on tick 3, sitting at destination
    // station 2 (tile (9,2), 7 tiles east) on tick 10 -- so both must compute
    // the same distance (7) and the same transit time (7).
    fn build_scenario() -> (Simulator, CompanyID, VehicleID, StationID) {
        let mut sim = Simulator::new(MapSize::new(16, 16));
        let company_id = CompanyID(1);
        sim.world.companies.insert(
            company_id,
            Company::new(company_id, "Parity Co".into(), Money(100_000), 0x00FF00),
        );

        let source = StationID(1);
        let source_tile = TileIndex::new(2, 2);
        sim.world
            .stations
            .insert(source, Station::new(source, "Source".into(), vec![source_tile]));

        let destination = StationID(2);
        let destination_tile = TileIndex::new(9, 2);
        sim.world.stations.insert(
            destination,
            Station::new(destination, "Destination".into(), vec![destination_tile]),
        );
        sim.world.rebuild_derived_indexes();

        let order_list_id = OrderListID(0);
        sim.world.order_lists.insert(
            order_list_id,
            vec![OrderType::GoToStation {
                station_id: destination,
                conditions: None,
            }],
        );

        let vehicle_id = VehicleID(1);
        let mut vehicle = Vehicle::new(
            vehicle_id,
            company_id,
            EngineID(1),
            VehicleKind::Ship,
            destination_tile,
            order_list_id,
        );
        vehicle.cargo.push((CargoType(0), CargoAmount(25)));
        vehicle.packets.push(CargoPacket::new(
            CargoPacketID(1),
            CargoType(0),
            25,
            source,
            Ticks(3),
        ));
        sim.world.vehicles.insert(vehicle_id, vehicle);
        sim.world.tick = Ticks(10);

        (sim, company_id, vehicle_id, destination)
    }

    // Path A: the automatic tick-driven logistics path. The vehicle is
    // already parked at the destination station with an empty order list
    // pointing right back at it, so `Simulator::tick()`'s Step 2 sets it to
    // `Loading` and Step 3 unloads it in the same call.
    let (mut sim_a, company_id, vehicle_id, _destination_a) = build_scenario();
    let before_a = sim_a.world.companies[&company_id].money;
    sim_a.tick();
    let after_a = sim_a.world.companies[&company_id].money;
    let revenue_a = after_a.0 - before_a.0;
    assert!(
        sim_a.world.vehicles[&vehicle_id].cargo.is_empty(),
        "sanity check: the automatic path must have unloaded the cargo"
    );

    // Path B: the explicit Command::UnloadCargo path, same tick, same cargo.
    let (mut sim_b, company_id_b, vehicle_id_b, destination_b) = build_scenario();
    let before_b = sim_b.world.companies[&company_id_b].money;
    unwrap_success(sim_b.process_command(Command::UnloadCargo {
        vehicle_id: vehicle_id_b,
        station_id: destination_b,
        cargo_type: CargoType(0),
        amount: CargoAmount(25),
    }));
    let after_b = sim_b.world.companies[&company_id_b].money;
    let revenue_b = after_b.0 - before_b.0;

    assert!(
        revenue_a > 0,
        "sanity check: the automatic path must have paid something"
    );
    assert_eq!(
        revenue_a, revenue_b,
        "Command::UnloadCargo and the automatic logistics path must pay identical \
         revenue for an identical delivery: {revenue_a} vs {revenue_b}"
    );
}

#[test]
fn a_served_supply_chain_earns_its_operator_money() {
    use transport_sim::{Command, CommandResult, CommandSuccess, Simulator};
    use transport_types::enum_::{OrderType, VehicleKind};
    use transport_types::unit::CargoAmount;
    use transport_types::{CompanyID, EngineID, StationID, TileIndex};
    use transport_types::CargoType;
    use transport_world::map::MapSize;
    use transport_world::{Company, Station};

    fn unwrap_success(result: CommandResult) -> CommandSuccess {
        match result {
            CommandResult::Success(s) => s,
            CommandResult::Failure(f) => panic!("Command failed: {f:?}"),
        }
    }

    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Hauler Co".into(), Money(100_000), 0x00FF00),
    );

    // Origin holds cargo; destination accepts it. Set-up mirrors
    // crates/transport-sim/tests/test_industry_supply_chain.rs, which already
    // builds a working producer/consumer pair with a vehicle on orders.
    let origin = StationID(1);
    let mut origin_station =
        Station::new(origin, "Pit Head".into(), vec![TileIndex::new(4, 4)]);
    origin_station.company_id = Some(company_id);
    origin_station.add_waiting_cargo(CargoType(0), CargoAmount(200));
    sim.world.stations.insert(origin, origin_station);

    let destination = StationID(2);
    let mut destination_station =
        Station::new(destination, "Works".into(), vec![TileIndex::new(20, 4)]);
    destination_station.company_id = Some(company_id);
    destination_station.set_cargo_accepted(CargoType(0), true);
    sim.world.stations.insert(destination, destination_station);
    sim.world.rebuild_derived_indexes();

    // Purchase a vehicle and give it a two-stop order list running between the
    // pair, copying the order set-up from test_order_execution.rs.
    let order_list_id = match unwrap_success(sim.process_command(Command::CreateOrderList {})) {
        CommandSuccess::OrderListCreated(id) => id,
        other => panic!("Expected OrderListCreated, got {other:?}"),
    };
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id,
        order: OrderType::GoToStation {
            station_id: origin,
            conditions: None,
        },
    }));
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id,
        order: OrderType::GoToStation {
            station_id: destination,
            conditions: None,
        },
    }));
    unwrap_success(sim.process_command(Command::PurchaseVehicle {
        company_id,
        engine_id: EngineID(1),
        kind: VehicleKind::Ship,
        position: TileIndex::new(4, 4),
        order_list_id,
    }));

    let before = sim.world.companies[&company_id].money;
    for _ in 0..2_000 {
        sim.tick();
    }
    let after = sim.world.companies[&company_id].money;

    assert!(
        after > before,
        "a route delivering 200 units over 16 tiles must out-earn its running costs \
         and maintenance: {before:?} -> {after:?}"
    );
}

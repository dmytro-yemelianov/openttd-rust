//! Regression tests: a capability token only ever acts for its own company,
//! judged by the command's contents and never by the envelope alone.

use std::sync::Arc;
use transport_api::{ApiSubsystemDriver, CommandQueue, EventRingBuffer};
use transport_sim::kernel::Microkernel;
use transport_sim::{Command, Simulator};
use transport_types::enum_::{OrderType, TileKind, VehicleKind};
use transport_types::{
    AirportType, CapabilityToken, CargoAmount, CargoType, CompanyID, EngineID, Money, OrderIndex,
    OrderListID, StationID, TileIndex, VehicleID,
};
use transport_world::map::MapSize;

const A: CompanyID = CompanyID(0);
const B: CompanyID = CompanyID(1);
const START: Money = Money(100_000);

/// Two companies; B owns order list 0 and vehicle 0 (a ship at (30, 2)).
/// Stations 0 at (2, 2) and 1 at (30, 2) belong to B.
fn setup() -> Simulator {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    for name in ["A", "B"] {
        run(
            &mut sim,
            Command::CreateCompany { name: name.into(), money: START, color: 0 },
        );
    }
    for x in [2, 30] {
        run(
            &mut sim,
            Command::BuildStation {
                company_id: B,
                name: "Dock".into(),
                tiles: vec![TileIndex::new(x, 2)],
            },
        );
    }
    run(&mut sim, Command::CreateOrderList {});
    run(&mut sim, buy_ship(B, OrderListID(0)));
    sim
}

fn run(sim: &mut Simulator, command: Command) {
    let result = sim.process_command(command);
    assert!(result.is_success(), "setup failed: {result:?}");
}

fn buy_ship(company_id: CompanyID, order_list_id: OrderListID) -> Command {
    Command::PurchaseVehicle {
        company_id,
        engine_id: EngineID(1),
        kind: VehicleKind::Ship,
        position: TileIndex::new(30, 2),
        order_list_id,
    }
}

/// Runs `commands` in one kernel tick, all submitted as company `who`.
fn submit_as(sim: Simulator, who: CompanyID, commands: Vec<Command>) -> Microkernel {
    let queue = Arc::new(CommandQueue::new());
    let mut kernel = Microkernel::new(MapSize::new(32, 32));
    kernel.world = sim.world;
    kernel.register_driver(ApiSubsystemDriver::new(
        Arc::clone(&queue),
        Arc::new(EventRingBuffer::new(64)),
    ));
    for (sequence, command) in commands.into_iter().enumerate() {
        queue.submit(sequence as u64, who, command, CapabilityToken::Company(who));
    }
    kernel.tick().unwrap();
    kernel
}

#[test]
fn a_company_token_cannot_spend_another_companys_money() {
    let sim = setup();
    let before = sim.world.clone();
    let kernel = submit_as(
        sim,
        A,
        vec![Command::BuildStation {
            company_id: B,
            name: "Forged".into(),
            tiles: vec![TileIndex::new(9, 9)],
        }],
    );
    assert_eq!(kernel.world.companies, before.companies);
    assert_eq!(kernel.world.stations, before.stations);
}

#[test]
fn a_company_token_cannot_sell_another_companys_vehicle() {
    let kernel = submit_as(
        setup(),
        A,
        vec![Command::SellVehicle { company_id: B, vehicle_id: VehicleID(0) }],
    );
    assert!(kernel.world.vehicles.contains_key(&VehicleID(0)));
}

#[test]
fn a_company_token_cannot_edit_orders_used_by_another_company() {
    let mut sim = setup();
    run(
        &mut sim,
        Command::AddOrderToList { order_list_id: OrderListID(0), order: OrderType::WaitTime(5) },
    );
    let kernel = submit_as(
        sim,
        A,
        vec![
            Command::AddOrderToList {
                order_list_id: OrderListID(0),
                order: OrderType::WaitTime(9),
            },
            Command::DeleteOrderFromList {
                order_list_id: OrderListID(0),
                order_index: OrderIndex(0),
            },
        ],
    );
    assert_eq!(kernel.world.order_lists[&OrderListID(0)], vec![OrderType::WaitTime(5)]);
}

/// Sharing a rival's list would make it jointly used and lock its owner out.
#[test]
fn a_company_token_cannot_attach_a_vehicle_to_another_companys_orders() {
    let kernel = submit_as(setup(), A, vec![buy_ship(A, OrderListID(0))]);
    assert_eq!(kernel.world.vehicles.len(), 1);
    assert_eq!(kernel.world.companies[&A].money, START);
}

#[test]
fn a_company_token_cannot_load_another_companys_vehicle() {
    let mut sim = setup();
    let dock = sim.world.stations.get_mut(&StationID(1)).unwrap();
    dock.add_waiting_cargo(CargoType(1), CargoAmount(10));
    let kernel = submit_as(
        sim,
        A,
        vec![Command::LoadCargo {
            vehicle_id: VehicleID(0),
            station_id: StationID(1),
            cargo_type: CargoType(1),
            amount: CargoAmount(10),
        }],
    );
    assert!(kernel.world.vehicles[&VehicleID(0)].cargo.is_empty());
}

#[test]
fn a_company_can_still_edit_its_own_orders_and_load_its_own_vehicle() {
    let mut sim = setup();
    let dock = sim.world.stations.get_mut(&StationID(1)).unwrap();
    dock.add_waiting_cargo(CargoType(1), CargoAmount(10));
    let kernel = submit_as(
        sim,
        B,
        vec![
            Command::AddOrderToList {
                order_list_id: OrderListID(0),
                order: OrderType::WaitTime(9),
            },
            Command::LoadCargo {
                vehicle_id: VehicleID(0),
                station_id: StationID(1),
                cargo_type: CargoType(1),
                amount: CargoAmount(10),
            },
        ],
    );
    assert_eq!(kernel.world.order_lists[&OrderListID(0)].len(), 1);
    assert_eq!(
        kernel.world.vehicles[&VehicleID(0)].cargo,
        vec![(CargoType(1), CargoAmount(10))]
    );
}

#[test]
fn cargo_cannot_be_loaded_from_a_station_the_vehicle_is_not_at() {
    let mut sim = setup();
    let far_dock = sim.world.stations.get_mut(&StationID(0)).unwrap();
    far_dock.add_waiting_cargo(CargoType(1), CargoAmount(5_000));
    let money = sim.world.companies[&B].money;
    let cargo = |station_id, load| {
        let (vehicle_id, cargo_type, amount) = (VehicleID(0), CargoType(1), CargoAmount(5_000));
        if load {
            Command::LoadCargo { vehicle_id, station_id, cargo_type, amount }
        } else {
            Command::UnloadCargo { vehicle_id, station_id, cargo_type, amount }
        }
    };
    let kernel = submit_as(sim, B, vec![cargo(StationID(0), true), cargo(StationID(1), false)]);
    assert_eq!(kernel.world.companies[&B].money, money);
}

#[test]
fn an_airport_cannot_be_built_over_another_companys_station() {
    let mut sim = setup();
    for y in 0..32 {
        for x in 0..32 {
            let tile = sim.world.map.get_mut(TileIndex::new(x, y)).unwrap();
            if tile.base.kind != TileKind::Station {
                tile.base.kind = TileKind::Grass;
            }
        }
    }
    let kernel = submit_as(
        sim,
        A,
        vec![Command::BuildAirport {
            company_id: A,
            top_left: TileIndex::new(2, 2),
            airport_type: AirportType::SmallAirfield,
        }],
    );
    assert!(kernel.world.airports.is_empty());
    assert_eq!(kernel.world.companies[&A].money, START);
}

#[test]
fn an_airport_built_through_the_api_belongs_to_its_builder() {
    let mut sim = setup();
    for tile_y in 10..20 {
        for tile_x in 10..20 {
            let tile = sim.world.map.get_mut(TileIndex::new(tile_x, tile_y)).unwrap();
            tile.base.kind = TileKind::Grass;
        }
    }
    let kernel = submit_as(
        sim,
        A,
        vec![Command::BuildAirport {
            company_id: A,
            top_left: TileIndex::new(10, 10),
            airport_type: AirportType::SmallAirfield,
        }],
    );
    let airport = kernel.world.airports.values().next().expect("airport must be built");
    assert_eq!(kernel.world.stations[&airport.station_id].company_id, Some(A));
}

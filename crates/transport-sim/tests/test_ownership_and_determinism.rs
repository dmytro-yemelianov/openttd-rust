//! Regression tests: companies cannot remove, overwrite or misprice what is
//! not theirs, and identical inputs always produce identical worlds.

use transport_sim::{Command, CommandResult, Simulator};
use transport_types::enum_::{IndustryType, OrderType, TileKind, VehicleKind};
use transport_types::{
    AircraftType, AirportID, AirportType, BridgeType, CargoAmount, CargoType, CompanyID, EngineID,
    IndustryID, Money, OrderListID, RailType, RoadBits, RoadStopType, RoadType, SignalType,
    StationID, TileIndex, Track, TransportMode, VehicleID,
};
use transport_world::map::MapSize;
use transport_world::train::TrainWagonDef;

const A: CompanyID = CompanyID(0);
const B: CompanyID = CompanyID(1);

fn at(x: u16, y: u16) -> TileIndex {
    TileIndex::new(x, y)
}

/// Two rich companies on level grass.
fn setup() -> Simulator {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    for y in 0..32 {
        for x in 0..32 {
            let tile = sim.world.map.get_mut(at(x, y)).unwrap();
            tile.base.kind = TileKind::Grass;
            tile.base.height = 1;
        }
    }
    for name in ["A", "B"] {
        ok(
            &mut sim,
            Command::CreateCompany { name: name.into(), money: Money(1_000_000), color: 0 },
        );
    }
    sim
}

fn ok(sim: &mut Simulator, command: Command) {
    let result = sim.process_command(command);
    assert!(result.is_success(), "setup failed: {result:?}");
}

/// Asserts `command` fails and leaves the world exactly as it was.
fn rejected(sim: &mut Simulator, command: Command) {
    let before = sim.world.clone();
    let result = sim.process_command(command.clone());
    assert!(matches!(result, CommandResult::Failure(_)), "{command:?} gave {result:?}");
    assert!(sim.world == before, "{command:?} failed but changed the world");
}

fn rail(company_id: CompanyID, tile: TileIndex) -> Command {
    Command::BuildRail { company_id, tile, track: Track::X, rail_type: RailType::Normal }
}

fn road(company_id: CompanyID, tile: TileIndex) -> Command {
    Command::BuildRoad {
        company_id,
        tile,
        road_bits: RoadBits::X,
        road_type: RoadType::Standard,
    }
}

fn station(company_id: CompanyID, tile: TileIndex) -> Command {
    Command::BuildStation { company_id, name: "S".into(), tiles: vec![tile] }
}

fn bridge(company_id: CompanyID, y: u16) -> Command {
    Command::BuildBridge {
        company_id,
        start_tile: at(5, y),
        end_tile: at(9, y),
        transport_mode: TransportMode::Rail,
        bridge_type: BridgeType::Wooden,
    }
}

fn tunnel(company_id: CompanyID, y: u16) -> Command {
    Command::BuildTunnel {
        company_id,
        start_tile: at(5, y),
        end_tile: Some(at(9, y)),
        transport_mode: TransportMode::Rail,
    }
}

fn airport(company_id: CompanyID, tile: TileIndex) -> Command {
    Command::BuildAirport {
        company_id,
        top_left: tile,
        airport_type: AirportType::SmallAirfield,
    }
}

#[test]
fn only_the_owner_can_remove_infrastructure() {
    let mut sim = setup();
    ok(&mut sim, rail(B, at(1, 1)));
    ok(&mut sim, road(B, at(2, 1)));
    ok(&mut sim, bridge(B, 4));
    ok(&mut sim, tunnel(B, 6));
    ok(&mut sim, airport(B, at(20, 20)));

    let removals = |company_id| {
        vec![
            Command::RemoveRail { company_id, tile: at(1, 1), track: Track::X },
            Command::RemoveRoad { company_id, tile: at(2, 1), road_bits: RoadBits::X },
            Command::RemoveBridge { company_id, tile: at(5, 4) },
            Command::RemoveTunnel { company_id, tile: at(5, 6) },
            Command::DemolishAirport { company_id, airport_id: AirportID(0) },
        ]
    };
    for command in removals(A) {
        rejected(&mut sim, command);
    }
    for command in removals(B) {
        ok(&mut sim, command);
    }
}

#[test]
fn building_never_overwrites_another_companys_property() {
    let mut sim = setup();
    ok(&mut sim, station(B, at(7, 10)));
    ok(&mut sim, rail(B, at(7, 12)));
    ok(&mut sim, airport(B, at(6, 14)));
    ok(&mut sim, road(B, at(7, 20)));
    ok(&mut sim, bridge(B, 24));

    for y in [10, 12, 14, 20] {
        rejected(&mut sim, tunnel(A, y));
        rejected(&mut sim, bridge(A, y));
    }
    rejected(&mut sim, station(A, at(7, 12)));
    rejected(&mut sim, station(A, at(7, 24)));
    rejected(
        &mut sim,
        Command::BuildRoadStop {
            company_id: A,
            tile: at(7, 20),
            stop_type: RoadStopType::BusStop,
        },
    );
    rejected(
        &mut sim,
        Command::BuildSignal {
            company_id: A,
            tile: at(7, 12),
            signal: SignalType::PathSignal,
            one_way: false,
        },
    );
    rejected(
        &mut sim,
        Command::PurchaseAircraft {
            company_id: A,
            airport_id: AirportID(0),
            aircraft_type: AircraftType::SmallPropeller,
        },
    );
}

fn with_train(owner: CompanyID) -> Simulator {
    let mut sim = setup();
    ok(&mut sim, Command::CreateOrderList {});
    ok(
        &mut sim,
        Command::PurchaseVehicle {
            company_id: owner,
            engine_id: EngineID(1),
            kind: VehicleKind::Train,
            position: at(1, 1),
            order_list_id: OrderListID(0),
        },
    );
    sim
}

#[test]
fn a_wagon_cannot_be_bought_at_a_price_the_buyer_invented() {
    let mut sim = with_train(A);
    for cost in [-1_000_000, 0, 1] {
        let wagon_def = TrainWagonDef { cost: Money(cost), ..TrainWagonDef::passenger_coach() };
        rejected(
            &mut sim,
            Command::AttachWagon { company_id: A, vehicle_id: VehicleID(0), wagon_def },
        );
    }
}

#[test]
fn a_wagon_cannot_be_attached_to_another_companys_train() {
    let mut sim = with_train(B);
    rejected(
        &mut sim,
        Command::AttachWagon {
            company_id: A,
            vehicle_id: VehicleID(0),
            wagon_def: TrainWagonDef::passenger_coach(),
        },
    );
}

fn load(amount: u32) -> Command {
    Command::LoadCargo {
        vehicle_id: VehicleID(0),
        station_id: StationID(0),
        cargo_type: CargoType(1),
        amount: CargoAmount(amount),
    }
}

#[test]
fn a_load_command_respects_vehicle_capacity() {
    let mut sim = with_train(A);
    ok(&mut sim, station(A, at(1, 1)));
    let dock = sim.world.stations.get_mut(&StationID(0)).unwrap();
    dock.add_waiting_cargo(CargoType(1), CargoAmount(5_000));
    ok(&mut sim, load(5_000));
    let loaded: u32 = sim.world.vehicles[&VehicleID(0)].cargo.iter().map(|(_, a)| a.0).sum();
    assert_eq!(loaded, 50);
    rejected(&mut sim, load(1));
}

/// Several cargoes compete for one hold, and an industry's remainder goes to
/// "the first" covering station: both used to follow `HashMap` order.
#[test]
fn identical_inputs_always_produce_an_identical_world() {
    let play = || {
        let mut sim = setup();
        for x in [2, 5, 20] {
            ok(&mut sim, station(A, at(x, 2)));
        }
        let mine = transport_world::industry::Industry::new(
            IndustryID(1),
            "Pit".into(),
            IndustryType::CoalMine,
            at(3, 3),
            (2, 2),
            None,
        );
        sim.world.add_industry(mine);
        ok(&mut sim, Command::CreateOrderList {});
        for station_id in [StationID(2), StationID(0)] {
            ok(
                &mut sim,
                Command::AddOrderToList {
                    order_list_id: OrderListID(0),
                    order: OrderType::GoToStation { station_id, conditions: None },
                },
            );
        }
        ok(
            &mut sim,
            Command::PurchaseVehicle {
                company_id: A,
                engine_id: EngineID(1),
                kind: VehicleKind::Ship,
                position: at(2, 2),
                order_list_id: OrderListID(0),
            },
        );
        let dock = sim.world.stations.get_mut(&StationID(0)).unwrap();
        for (cargo, amount) in [(0, 50), (1, 10), (4, 30)] {
            dock.add_waiting_cargo(CargoType(cargo), CargoAmount(amount));
        }
        for _ in 0..210 {
            sim.tick();
        }
        sim.world
    };
    let expected = play();
    for run in 0..20 {
        assert!(play() == expected, "run {run} diverged from the first run");
    }
}

#[test]
fn running_out_of_ids_costs_nothing() {
    let mut sim = with_train(A);
    let last = u32::MAX - 1;
    let dock = transport_world::Station::new(StationID(last), "Last".into(), vec![at(30, 30)]);
    sim.world.stations.insert(StationID(last), dock);
    rejected(&mut sim, station(A, at(3, 3)));

    let mut train = sim.world.vehicles[&VehicleID(0)].clone();
    train.id = VehicleID(last);
    sim.world.vehicles.insert(train.id, train);
    rejected(
        &mut sim,
        Command::PurchaseVehicle {
            company_id: A,
            engine_id: EngineID(1),
            kind: VehicleKind::Ship,
            position: at(1, 1),
            order_list_id: OrderListID(0),
        },
    );
}

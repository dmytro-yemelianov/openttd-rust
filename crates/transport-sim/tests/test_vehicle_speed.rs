//! Vehicles cross tiles as fast as in the real OpenTTD (`tests/oracle/road_run.tsv`), whichever engine ticks the world.

use transport_sim::drivers::MovementDriver;
use transport_sim::kernel::Microkernel;
use transport_sim::{Command, CommandResult, CommandSuccess, Simulator, World};
use transport_types::enum_::{OrderType, VehicleKind};
use transport_types::unit::Money;
use transport_types::road::{RoadBits, RoadType};
use transport_types::{CompanyID, EngineID, StationID, TileIndex, VehicleID};
use transport_world::map::MapSize;
use transport_world::{Company, Station};

const ROAD: u16 = 20;

/// Ticks spent on each tile, without the first and the last one.
fn tile_times(positions: impl Iterator<Item = i64>) -> Vec<u32> {
    let mut times: Vec<(i64, u32)> = Vec::new();
    for x in positions {
        match times.last_mut() {
            Some((tile, ticks)) if *tile == x => *ticks += 1,
            _ => times.push((x, 1)),
        }
    }
    times[1..times.len() - 1].iter().map(|t| t.1).collect()
}

fn in_openttd() -> Vec<u32> {
    let path = format!("{}/../../tests/oracle/road_run.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(path).unwrap();
    tile_times(text.lines().filter(|l| !l.starts_with('#')).map(|l| l.split(' ').nth(1).unwrap().parse().unwrap()))
}

fn success(result: CommandResult) -> CommandSuccess {
    match result {
        CommandResult::Success(s) => s,
        CommandResult::Failure(f) => panic!("{f:?}"),
    }
}

/// A bus at the start of a straight road with a stop at its end.
fn bus_on_a_road() -> (World, VehicleID) {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(company_id, Company::new(company_id, "Bus Co".into(), Money(100_000), 0));
    for x in 0..=ROAD {
        let tile = TileIndex::new(x, 5);
        success(sim.process_command(Command::BuildRoad { company_id, tile, road_bits: RoadBits(0b1010), road_type: RoadType::Standard }));
    }
    let mut stop = Station::new(StationID(1), "End".into(), vec![TileIndex::new(ROAD, 5)]);
    stop.company_id = Some(company_id);
    sim.world.stations.insert(StationID(1), stop);
    sim.world.rebuild_derived_indexes();
    let CommandSuccess::OrderListCreated(order_list_id) = success(sim.process_command(Command::CreateOrderList {})) else { panic!() };
    let order = OrderType::GoToStation { station_id: StationID(1), conditions: None };
    success(sim.process_command(Command::AddOrderToList { order_list_id, order }));
    let CommandSuccess::VehiclePurchased(bus) = success(sim.process_command(Command::PurchaseVehicle {
        company_id,
        engine_id: EngineID(101),
        kind: VehicleKind::RoadVehicle,
        position: TileIndex::new(0, 5),
        order_list_id,
    })) else { panic!() };
    (sim.world, bus)
}

fn check(positions: Vec<i64>) {
    let (ours, theirs) = (tile_times(positions.into_iter()), in_openttd());
    // The bus is at full speed from its fifth tile on. A tile takes 36 or 37 ticks, depending on the leftover progress.
    let mean = |t: &[u32]| f64::from(t[4..16].iter().sum::<u32>()) / 12.0;
    assert!((mean(&ours) - mean(&theirs)).abs() < 0.2, "ticks per tile: Rust {ours:?}, OpenTTD {theirs:?}");
}

#[test]
fn the_simulator_drives_a_bus_as_fast_as_openttd() {
    let (world, bus) = bus_on_a_road();
    let mut sim = Simulator::new(MapSize::new(32, 32));
    sim.world = world;
    check((0..900).map(|_| { sim.tick(); i64::from(sim.world.vehicles[&bus].position.x) }).collect());
}

#[test]
fn the_kernel_drives_a_bus_as_fast_as_openttd() {
    let (world, bus) = bus_on_a_road();
    let mut kernel = Microkernel::new(MapSize::new(32, 32));
    kernel.world = world;
    kernel.register_driver(MovementDriver::new());
    check((0..900).map(|_| { kernel.tick().unwrap(); i64::from(kernel.world.vehicles[&bus].position.x) }).collect());
}

/// `tests/oracle/air_run.tsv`: a Sampson U52 between two small airports. Tiles -7 to -56 are the straight flight.
#[test]
fn a_plane_flies_as_fast_as_openttd() {
    use transport_types::aviation::{AircraftType, AirportType};

    let mut sim = Simulator::new(MapSize::new(64, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(company_id, Company::new(company_id, "Air Co".into(), Money(100_000), 0));
    let mut airport = |x| {
        let command = Command::BuildAirport { company_id, top_left: TileIndex::new(x, 5), airport_type: AirportType::SmallAirfield };
        let CommandSuccess::AirportBuilt { airport_id, station_id } = success(sim.process_command(command)) else { panic!() };
        (airport_id, station_id)
    };
    let (airport_id, _) = airport(2);
    let (_, station_id) = airport(56);
    let CommandSuccess::AircraftPurchased(plane) =
        success(sim.process_command(Command::PurchaseAircraft { company_id, airport_id, aircraft_type: AircraftType::SmallPropeller }))
    else { panic!() };
    let order_list_id = sim.world.vehicles[&plane].orders;
    let order = OrderType::GoToStation { station_id, conditions: None };
    success(sim.process_command(Command::AddOrderToList { order_list_id, order }));

    let flight = |positions: Vec<i64>, tiles: std::ops::Range<i64>| {
        let ticks = positions.iter().filter(|x| tiles.contains(x)).count();
        ticks as f64 / (tiles.end - tiles.start) as f64
    };
    let ours = flight((0..2000).map(|_| { sim.tick(); i64::from(sim.world.vehicles[&plane].position.x) }).collect(), 15..50);
    let path = format!("{}/../../tests/oracle/air_run.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(path).unwrap();
    // The plane comes back later: take the way there only.
    let there = text.lines().filter(|l| !l.starts_with('#')).map(|l| l.split(' ').nth(1).unwrap().parse().unwrap()).take(1500).collect();
    let theirs = flight(there, -56..-6);
    assert!((ours - theirs).abs() < 0.2, "ticks per tile: Rust {ours}, OpenTTD {theirs}");
}

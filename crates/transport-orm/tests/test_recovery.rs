//! Regression tests: what is saved can be loaded, and a crash loses at most
//! the record being written.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::{Arc, Mutex};
use transport_api::{ApiSubsystemDriver, CommandQueue, EventRingBuffer};
use transport_orm::{
    load_simulator_snapshot, load_snapshot_envelope, replay_journal, save_simulator_snapshot,
    AsyncPersistenceDriver, JournalReader, JournalRecord, JournalWriter,
};
use transport_people::{Person, PeopleSimulator};
use transport_sim::kernel::{DriverError, KernelContext, Microkernel, Phase, SubsystemDriver};
use transport_sim::{
    Command, EconomyDriver, KernelIntent, LogisticsDriver, MovementDriver, Simulator,
    WaterPathSolver, World,
};
use transport_types::enum_::{OrderType, TileKind, VehicleKind};
use transport_types::{
    AirportType, CapabilityToken, CargoAmount, CargoType, CompanyID, EngineID, Money, OrderListID,
    PersonID, ServiceId, ServicePriority, StationID, TileIndex, VehicleID,
};
use transport_world::entities::Company;
use transport_world::map::MapSize;
use transport_world::train::TrainWagonDef;

const CO: CompanyID = CompanyID(0);

fn credit() -> Vec<KernelIntent> {
    vec![KernelIntent::CreditRevenue { company_id: CO, amount: Money(1) }]
}

fn append(path: &Path, ticks: std::ops::Range<u32>) {
    let mut writer = JournalWriter::open(path).unwrap();
    for tick in ticks {
        writer.append(tick, credit()).unwrap();
    }
}

fn read(path: &Path) -> Vec<JournalRecord> {
    JournalReader::open(path).unwrap().read_all_valid().unwrap()
}

fn chop(path: &Path, bytes: u64) {
    let file = std::fs::OpenOptions::new().write(true).open(path).unwrap();
    let len = file.metadata().unwrap().len();
    file.set_len(len - bytes).unwrap();
}

#[test]
fn a_game_with_an_airport_can_be_saved_and_loaded() {
    let mut sim = Simulator::new(MapSize::new(16, 16));
    for y in 0..16 {
        for x in 0..16 {
            sim.world.map.get_mut(TileIndex::new(x, y)).unwrap().base.kind = TileKind::Grass;
        }
    }
    for command in [
        Command::CreateCompany { name: "Air".into(), money: Money(1_000_000), color: 0 },
        Command::BuildAirport {
            company_id: CO,
            top_left: TileIndex::new(2, 2),
            airport_type: AirportType::SmallAirfield,
        },
    ] {
        assert!(sim.process_command(command).is_success());
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("save.json");
    save_simulator_snapshot(&sim, &PeopleSimulator::new(), &path).unwrap();
    let (loaded, _) = load_simulator_snapshot(&path).unwrap();
    assert!(loaded.world == sim.world);
}

#[test]
fn records_written_after_a_torn_record_are_recovered() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wal");
    append(&path, 0..3);
    chop(&path, 5);
    append(&path, 3..13);

    let records = read(&path);
    assert_eq!(records.len(), 12);
    let sequences: Vec<u64> = records.iter().map(|r| r.sequence_number).collect();
    assert_eq!(sequences, (0..12).collect::<Vec<_>>());
}

#[test]
fn bytes_dropped_when_repairing_a_journal_are_kept_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wal");
    append(&path, 0..2);
    let intact = std::fs::metadata(&path).unwrap().len();
    append(&path, 2..3);
    chop(&path, 5);
    let torn = std::fs::read(&path).unwrap()[intact as usize..].to_vec();
    append(&path, 3..4);
    assert_eq!(std::fs::read(dir.path().join("wal.corrupt")).unwrap(), torn);
}

/// A damaged length field must not be trusted as an allocation size.
#[test]
fn a_corrupt_length_field_ends_the_journal_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wal");
    append(&path, 0..2);
    let first_len = {
        let bytes = std::fs::read(&path).unwrap();
        24 + u32::from_le_bytes(bytes[16..20].try_into().unwrap()) as usize
    };
    let mut bytes = std::fs::read(&path).unwrap();
    bytes[first_len + 16..first_len + 20].copy_from_slice(&u32::MAX.to_le_bytes());
    std::fs::write(&path, bytes).unwrap();
    append(&path, 5..6);
    assert_eq!(read(&path).iter().map(|r| r.tick).collect::<Vec<_>>(), vec![0, 5]);
}

/// Kernel with the API, the economy, and persistence under `dir`.
fn kernel_in(dir: &Path) -> (Microkernel, Arc<CommandQueue>) {
    let queue = Arc::new(CommandQueue::new());
    let mut kernel = Microkernel::new(MapSize::new(16, 16));
    kernel.register_driver(ApiSubsystemDriver::new(
        Arc::clone(&queue),
        Arc::new(EventRingBuffer::new(64)),
    ));
    kernel.register_driver(EconomyDriver::new());
    kernel.register_driver(
        AsyncPersistenceDriver::new(dir.join("save.json")).with_journal(dir.join("wal")),
    );
    (kernel, queue)
}

fn persistence(kernel: &mut Microkernel) -> &mut AsyncPersistenceDriver {
    kernel
        .drivers
        .iter_mut()
        .find_map(|d| d.as_any_mut()?.downcast_mut())
        .unwrap()
}

fn found_company_with_ship(queue: &CommandQueue) {
    let commands = [
        Command::CreateCompany { name: "Co".into(), money: Money(50_000), color: 0 },
        Command::BuildStation {
            company_id: CO,
            name: "Dock".into(),
            tiles: vec![TileIndex::new(1, 1)],
        },
        Command::CreateOrderList {},
        Command::PurchaseVehicle {
            company_id: CO,
            engine_id: EngineID(1),
            kind: VehicleKind::Ship,
            position: TileIndex::new(1, 1),
            order_list_id: OrderListID(0),
        },
    ];
    for (sequence, command) in commands.into_iter().enumerate() {
        queue.submit(sequence as u64, CO, command, CapabilityToken::System);
    }
}

#[test]
fn replaying_the_journal_restores_worlds_built_by_commands() {
    let dir = tempfile::tempdir().unwrap();
    let (mut kernel, queue) = kernel_in(dir.path());
    found_company_with_ship(&queue);
    // A quiet tick leaves no record, so end on the tick that charges running costs.
    for _ in 0..transport_sim::TICKS_PER_MONTH {
        kernel.tick().unwrap();
    }
    persistence(&mut kernel).flush_sync();

    let replayed = replay_journal(World::new(MapSize::new(16, 16)), &read(&dir.path().join("wal")));
    assert!(replayed == kernel.world, "replayed world differs from the live one");
}

#[test]
fn replaying_onto_a_snapshot_does_not_apply_records_twice() {
    let dir = tempfile::tempdir().unwrap();
    let (mut kernel, queue) = kernel_in(dir.path());
    found_company_with_ship(&queue);
    for tick in 0..transport_sim::TICKS_PER_MONTH {
        if tick == 150 {
            let path = dir.path().join("save.json");
            persistence(&mut kernel).request_snapshot(path);
        }
        kernel.tick().unwrap();
    }
    persistence(&mut kernel).flush_sync();

    let snapshot = load_snapshot_envelope(dir.path().join("save.json")).unwrap();
    assert_eq!(snapshot.world.tick.0, 151, "a snapshot holds the state after its tick");
    let recovered = replay_journal(snapshot.world, &read(&dir.path().join("wal")));
    assert_eq!(recovered.companies, kernel.world.companies);
    assert_eq!(recovered.tick, kernel.world.tick);
}

#[test]
fn background_snapshots_include_people() {
    let dir = tempfile::tempdir().unwrap();
    let mut people = PeopleSimulator::new();
    people.people.insert(PersonID(7), Person::new(PersonID(7), "Olha".into()));
    let path = dir.path().join("save.json");
    let mut kernel = Microkernel::new(MapSize::new(8, 8));
    kernel.register_driver(
        AsyncPersistenceDriver::new(path.clone())
            .with_people(Arc::new(Mutex::new(people.clone()))),
    );
    persistence(&mut kernel).request_snapshot(path.clone());
    kernel.tick().unwrap();
    persistence(&mut kernel).flush_sync();
    assert_eq!(load_snapshot_envelope(&path).unwrap().people, people);
}

#[test]
fn a_failed_background_save_is_reported() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("save.json");
    let mut kernel = Microkernel::new(MapSize::new(8, 8));
    // Key and entity disagree, so snapshot validation must refuse this world.
    let company = Company::new(CompanyID(5), "Broken".into(), Money(1), 0);
    kernel.world.companies.insert(CO, company);
    kernel.register_driver(AsyncPersistenceDriver::new(path.clone()));
    persistence(&mut kernel).request_snapshot(path.clone());
    kernel.tick().unwrap();
    let driver = persistence(&mut kernel);
    driver.flush_sync();
    let error = driver.last_error().expect("the failure must be visible");
    assert!(error.contains("Company ID mismatch"), "{error}");
    assert!(!path.exists());
}

const DOCK: TileIndex = TileIndex { x: 1, y: 1 };
const PIER: TileIndex = TileIndex { x: 3, y: 1 };

/// A ship and a two-wagon train hauling between two stations stocked with
/// cargo, with a wait in between.
fn world_with_traffic() -> World {
    let mut sim = Simulator::new(MapSize::new(16, 16));
    for y in 0..16 {
        for x in 0..16 {
            sim.world.map.get_mut(TileIndex::new(x, y)).unwrap().base.kind = TileKind::Water;
        }
    }
    let vehicle = |kind, engine| Command::PurchaseVehicle {
        company_id: CO,
        engine_id: EngineID(engine),
        kind,
        position: DOCK,
        order_list_id: OrderListID(0),
    };
    let station = |name: &str, tiles| Command::BuildStation {
        company_id: CO,
        name: name.into(),
        tiles,
    };
    let order = |order| Command::AddOrderToList { order_list_id: OrderListID(0), order };
    let go = |id| OrderType::GoToStation { station_id: StationID(id), conditions: None };
    let wagon = |wagon_def| Command::AttachWagon {
        company_id: CO,
        vehicle_id: VehicleID(1),
        wagon_def,
    };
    for command in [
        Command::CreateCompany { name: "Co".into(), money: Money(500_000), color: 0 },
        station("Dock", vec![DOCK]),
        station("Pier", vec![PIER, TileIndex::new(3, 2)]),
        Command::CreateOrderList {},
        order(go(1)),
        order(OrderType::WaitTime(3)),
        order(go(0)),
        vehicle(VehicleKind::Ship, 1),
        vehicle(VehicleKind::Train, 1),
        wagon(TrainWagonDef::passenger_coach()),
        wagon(TrainWagonDef::coal_hopper()),
    ] {
        let result = sim.process_command(command.clone());
        assert!(result.is_success(), "{command:?}: {result:?}");
    }
    for station in sim.world.stations.values_mut() {
        let coal = station.goods.iter_mut().find(|g| g.cargo_type == CargoType(1));
        coal.expect("stations list every cargo").amount = CargoAmount(130);
    }
    sim.world
}

fn traffic_kernel(world: World, dir: &Path) -> Microkernel {
    let mut kernel = Microkernel::new(MapSize::new(16, 16));
    kernel.world = world;
    kernel.register_driver(WaterPathSolver::new());
    kernel.register_driver(MovementDriver::new());
    kernel.register_driver(LogisticsDriver::new());
    kernel.register_driver(EconomyDriver::new());
    kernel.register_driver(
        AsyncPersistenceDriver::new(dir.join("save.json")).with_journal(dir.join("wal")),
    );
    kernel
}

fn assert_same_world(replayed: &World, live: &World, tick: u32) {
    assert_eq!(replayed.tick, live.tick);
    assert_eq!(replayed.vehicles, live.vehicles, "vehicles differ after tick {tick}");
    assert_eq!(replayed.train_consists, live.train_consists, "trains differ after tick {tick}");
    assert_eq!(replayed.stations, live.stations, "stations differ after tick {tick}");
    assert!(replayed == live, "worlds differ after tick {tick}");
}

/// A crash can happen after any tick, so every one of them must be recoverable.
#[test]
fn replay_restores_order_progress_and_automatic_cargo_after_every_tick() {
    let dir = tempfile::tempdir().unwrap();
    let mut kernel = traffic_kernel(world_with_traffic(), dir.path());
    let start = kernel.world.clone();
    let live = run_and_check_every_tick(&mut kernel, dir.path(), 400);
    assert_ne!(start.stations, kernel.world.stations, "the scenario must move cargo");
    assert!(live.iter().any(|w| !w.vehicles[&VehicleID(0)].cargo.is_empty()));
    let speeds: BTreeSet<u16> = live.iter().map(|w| w.train_consists[&VehicleID(1)].speed_kmh).collect();
    assert!(speeds.len() > 10, "the train must speed up and stop: {speeds:?}");
}

/// Run `ticks` ticks, then replay them one record at a time and compare the
/// replayed world with the live one after each. Returns the live worlds.
fn run_and_check_every_tick(kernel: &mut Microkernel, dir: &Path, ticks: u32) -> Vec<World> {
    let mut replayed = kernel.world.clone();
    let mut live = Vec::new();
    for _ in 0..ticks {
        kernel.tick().unwrap();
        live.push(kernel.world.clone());
    }
    persistence(kernel).flush_sync();

    let records = read(&dir.join("wal"));
    for (tick, live) in live.iter().enumerate() {
        let record = records.iter().find(|r| r.tick == tick as u32);
        let record = record.unwrap_or_else(|| panic!("tick {tick} was not journaled"));
        replayed = replay_journal(replayed, std::slice::from_ref(record));
        assert_same_world(&replayed, live, tick as u32);
    }
    live
}

#[test]
fn replay_continues_a_trip_from_a_snapshot_taken_midway() {
    let dir = tempfile::tempdir().unwrap();
    let mut kernel = traffic_kernel(world_with_traffic(), dir.path());
    for tick in 0..60 {
        if tick == 5 {
            persistence(&mut kernel).request_snapshot(dir.path().join("save.json"));
        }
        kernel.tick().unwrap();
    }
    persistence(&mut kernel).flush_sync();

    let snapshot = load_snapshot_envelope(dir.path().join("save.json")).unwrap();
    assert_eq!(snapshot.world.tick.0, 6);
    let recovered = replay_journal(snapshot.world, &read(&dir.path().join("wal")));
    assert_same_world(&recovered, &kernel.world, 60);
}

/// Without `MovementDriver` a planned waypoint stays on the vehicle.
#[test]
fn replay_restores_waypoints_chosen_by_the_solver() {
    let dir = tempfile::tempdir().unwrap();
    let mut kernel = Microkernel::new(MapSize::new(16, 16));
    kernel.world = world_with_traffic();
    kernel.register_driver(WaterPathSolver::new());
    kernel.register_driver(
        AsyncPersistenceDriver::new(dir.path().join("save.json"))
            .with_journal(dir.path().join("wal")),
    );
    run_and_check_every_tick(&mut kernel, dir.path(), 1);
    assert!(kernel.world.vehicles[&VehicleID(0)].next_waypoint.is_some());
}

/// Stages a kernel cargo transfer before `LogisticsDriver` touches the same
/// vehicle. Live, it is committed after everything drivers did directly.
struct TransferStager;

impl SubsystemDriver for TransferStager {
    fn id(&self) -> ServiceId {
        ServiceId::Ai
    }
    fn priority(&self) -> ServicePriority {
        ServicePriority::CRITICAL
    }
    fn execute_phase(&mut self, phase: Phase, ctx: &mut KernelContext) -> Result<(), DriverError> {
        if phase == Phase::Drivers {
            ctx.stage_intent(
                CapabilityToken::System,
                KernelIntent::TransferCargo {
                    vehicle_id: VehicleID(0),
                    station_id: StationID(1),
                    cargo_type: CargoType(1),
                    amount: CargoAmount(1),
                    is_load: true,
                },
            );
        }
        Ok(())
    }
}

#[test]
fn replay_commits_staged_intents_after_direct_changes_like_the_kernel_does() {
    let dir = tempfile::tempdir().unwrap();
    let mut kernel = traffic_kernel(world_with_traffic(), dir.path());
    kernel.register_driver(TransferStager);
    let live = run_and_check_every_tick(&mut kernel, dir.path(), 250);
    // One unit above what LogisticsDriver loads: both acted in the same tick.
    let hold = |w: &World| w.vehicles[&VehicleID(0)].cargo.iter().map(|(_, a)| a.0).sum::<u32>();
    assert!(live.iter().any(|w| hold(w) == 51));
}

/// Tick `ticks` times, letting each tick's disk work finish.
fn tick_and_flush(kernel: &mut Microkernel, ticks: u32) {
    for _ in 0..ticks {
        kernel.tick().unwrap();
        persistence(kernel).flush_sync();
    }
}

/// Traffic saved every 10 ticks, run past the snapshots of ticks 10..=50.
fn kernel_saving_every_10_ticks(dir: &Path) -> Microkernel {
    let mut kernel = Microkernel::new(MapSize::new(16, 16));
    kernel.world = world_with_traffic();
    kernel.register_driver(WaterPathSolver::new());
    kernel.register_driver(MovementDriver::new());
    kernel.register_driver(LogisticsDriver::new());
    kernel.register_driver(
        AsyncPersistenceDriver::new(dir.join("save.json"))
            .with_journal(dir.join("wal"))
            .with_snapshot_interval(10),
    );
    tick_and_flush(&mut kernel, 55);
    kernel
}

fn journaled_ticks(dir: &Path) -> Vec<u32> {
    read(&dir.join("wal")).iter().map(|r| r.tick).collect()
}

#[test]
fn the_journal_keeps_only_what_the_last_two_snapshots_need() {
    let dir = tempfile::tempdir().unwrap();
    let kernel = kernel_saving_every_10_ticks(dir.path());
    let save = dir.path().join("save.json");

    // The snapshot of tick 40 holds the state at tick 41.
    assert_eq!(journaled_ticks(dir.path()), (41..55).collect::<Vec<_>>());
    let records = read(&dir.path().join("wal"));
    let latest = load_snapshot_envelope(&save).unwrap().world;
    assert_eq!(latest.tick.0, 51);
    assert_same_world(&replay_journal(latest, &records), &kernel.world, 55);

    // A damaged snapshot falls back to the one before it.
    std::fs::write(&save, "damaged").unwrap();
    let previous = load_snapshot_envelope(&save).unwrap().world;
    assert_eq!(previous.tick.0, 41);
    assert_same_world(&replay_journal(previous, &records), &kernel.world, 55);
}

#[test]
fn a_copy_saved_elsewhere_does_not_trim_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let mut kernel = kernel_saving_every_10_ticks(dir.path());
    for name in ["copy1.json", "copy2.json"] {
        let copy = dir.path().join(name);
        persistence(&mut kernel).request_snapshot(copy.clone());
        tick_and_flush(&mut kernel, 1);
        assert!(copy.exists());
    }
    assert_eq!(journaled_ticks(dir.path()), (41..57).collect::<Vec<_>>());
}

#[test]
fn a_failed_snapshot_does_not_trim_the_journal() {
    let dir = tempfile::tempdir().unwrap();
    let mut kernel = kernel_saving_every_10_ticks(dir.path());
    // Key and entity disagree, so validation refuses the next snapshots.
    let company = Company::new(CompanyID(5), "Broken".into(), Money(1), 0);
    kernel.world.companies.insert(CompanyID(9), company);
    tick_and_flush(&mut kernel, 20);
    assert!(persistence(&mut kernel).last_error().is_some());
    assert_eq!(journaled_ticks(dir.path()), (41..75).collect::<Vec<_>>());
}

#[test]
fn a_trimmed_journal_can_be_reopened_and_extended() {
    let dir = tempfile::tempdir().unwrap();
    drop(kernel_saving_every_10_ticks(dir.path()));
    append(&dir.path().join("wal"), 55..57);
    assert_eq!(journaled_ticks(dir.path()), (41..57).collect::<Vec<_>>());
    let sequences: Vec<u64> =
        read(&dir.path().join("wal")).iter().map(|r| r.sequence_number).collect();
    assert!(sequences.windows(2).all(|w| w[1] == w[0] + 1), "{sequences:?}");
}

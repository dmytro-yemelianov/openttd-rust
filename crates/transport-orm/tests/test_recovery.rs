//! Regression tests: what is saved can be loaded, and a crash loses at most
//! the record being written.

use std::path::Path;
use std::sync::{Arc, Mutex};
use transport_api::{ApiSubsystemDriver, CommandQueue, EventRingBuffer};
use transport_orm::{
    load_simulator_snapshot, load_snapshot_envelope, replay_journal, save_simulator_snapshot,
    AsyncPersistenceDriver, JournalReader, JournalRecord, JournalWriter,
};
use transport_people::{Person, PeopleSimulator};
use transport_sim::kernel::Microkernel;
use transport_sim::{Command, EconomyDriver, KernelIntent, Simulator, World};
use transport_types::enum_::{TileKind, VehicleKind};
use transport_types::{
    AirportType, CapabilityToken, CompanyID, EngineID, Money, OrderListID, PersonID, TileIndex,
};
use transport_world::entities::Company;
use transport_world::map::MapSize;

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
    for _ in 0..100 {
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
    for tick in 0..200 {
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

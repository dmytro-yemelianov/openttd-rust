//! Task 6: infrastructure costs money to keep, whether or not any vehicle
//! ever visits it.
//!
//! `transport_economy::costs::infrastructure_maintenance` (Task 6) is the
//! pure rule. This pins it into both live tick paths via the shared
//! `crates/transport-sim/src/running_costs.rs` helper that `Simulator::tick()`
//! and the kernel's `EconomyDriver` both already call for running costs
//! (Task 4), so a company is billed per period for what it owns -- stations,
//! airports, bridges, tunnels, and rail/road tiles -- even with an empty
//! fleet.

use transport_sim::{Simulator, TICKS_PER_MONTH};
use transport_types::aviation::AirportType;
use transport_types::unit::Money;
use transport_types::{AirportID, CompanyID, StationID, TileIndex};
use transport_world::map::MapSize;
use transport_world::{Airport, Company, Station};

fn station_owned_by(id: StationID, company_id: CompanyID, tile: TileIndex) -> Station {
    let mut station = Station::new(id, format!("Depot {}", id.0), vec![tile]);
    station.company_id = Some(company_id);
    station
}

#[test]
fn stations_cost_money_to_keep_open_even_with_no_vehicles() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Estate Co".into(), Money(50_000), 0x00FF00),
    );
    sim.world.stations.insert(
        StationID(1),
        station_owned_by(StationID(1), company_id, TileIndex::new(4, 4)),
    );
    sim.world.stations.insert(
        StationID(2),
        station_owned_by(StationID(2), company_id, TileIndex::new(9, 9)),
    );
    sim.world.rebuild_derived_indexes();

    let before = sim.world.companies[&company_id].money;
    for _ in 0..(TICKS_PER_MONTH * 2) {
        sim.tick();
    }
    let after = sim.world.companies[&company_id].money;

    assert!(
        after < before,
        "two stations over two periods must cost maintenance: {before:?} -> {after:?}"
    );
    assert!(sim.world.vehicles.is_empty(), "this test charges no running costs");
}

#[test]
fn an_unowned_station_costs_its_owner_nothing() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Estate Co".into(), Money(50_000), 0x00FF00),
    );
    // company_id stays None: an unowned station bills nobody.
    sim.world.stations.insert(
        StationID(1),
        Station::new(StationID(1), "Public Halt".into(), vec![TileIndex::new(4, 4)]),
    );
    sim.world.rebuild_derived_indexes();

    let before = sim.world.companies[&company_id].money;
    for _ in 0..(TICKS_PER_MONTH * 2) {
        sim.tick();
    }
    assert_eq!(sim.world.companies[&company_id].money, before);
}

/// The airport constant (`MAINTENANCE_PER_AIRPORT`) is the priciest, and the
/// least-tested, of the six: unlike stations and rail/road tiles, no existing
/// scenario owns one across a period boundary with a money assertion. This
/// pins the amount exactly, with a hardcoded literal rather than a call back
/// into `infrastructure_maintenance` -- a test that recomputed the formula
/// inside itself could not catch a wrong airport count (e.g. double-counting,
/// or counting every airport regardless of owner) or a wrong ownership
/// filter, since the bug and the check would share the same arithmetic.
///
/// Scenario: one company, one owned airport, nothing else at all -- no
/// stations, no vehicles -- ticked across exactly two period boundaries.
///
/// `MAINTENANCE_PER_AIRPORT` is currently `30` (see
/// `transport_economy::tuning`). Hand computation:
/// ```text
/// periods elapsed  = 2
/// airports owned    = 1
/// cost per period   = 1 * MAINTENANCE_PER_AIRPORT = 1 * 30 = 30
/// total maintenance = 2 * 30 = 60
/// ```
#[test]
fn an_owned_airport_costs_exactly_its_hand_computed_maintenance_over_two_periods() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Skyport Holdings".into(), Money(10_000), 0x00FF00),
    );
    sim.world.airports.insert(
        AirportID(1),
        Airport::new(
            AirportID(1),
            StationID(1), // No corresponding entry in `world.stations` -- deliberately: this
            // test isolates airport maintenance from station maintenance, so the
            // `station_id` field is never looked up by anything maintenance cares about.
            Some(company_id),
            AirportType::Heliport,
            TileIndex::new(4, 4),
        ),
    );
    sim.world.rebuild_derived_indexes();

    assert!(sim.world.stations.is_empty(), "sanity check: no stations in this scenario");
    assert!(sim.world.vehicles.is_empty(), "sanity check: no vehicles in this scenario");

    let before = sim.world.companies[&company_id].money;
    for _ in 0..(TICKS_PER_MONTH * 2) {
        sim.tick();
    }
    let after = sim.world.companies[&company_id].money;

    assert_eq!(
        after,
        Money(before.0 - 60),
        "one owned airport over two periods must cost exactly Money(60) \
         (2 periods * MAINTENANCE_PER_AIRPORT(30)): {before:?} -> {after:?}"
    );
}

/// Mirrors `an_unowned_station_costs_its_owner_nothing`: an airport with
/// `company_id: None` must bill nobody. Nothing currently rules out an
/// unowned airport charging some arbitrary company, so this pins it down.
#[test]
fn an_unowned_airport_costs_its_owner_nothing() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Skyport Holdings".into(), Money(10_000), 0x00FF00),
    );
    // company_id stays None: an unowned airport bills nobody.
    sim.world.airports.insert(
        AirportID(1),
        Airport::new(
            AirportID(1),
            StationID(1),
            None,
            AirportType::Heliport,
            TileIndex::new(4, 4),
        ),
    );
    sim.world.rebuild_derived_indexes();

    let before = sim.world.companies[&company_id].money;
    for _ in 0..(TICKS_PER_MONTH * 2) {
        sim.tick();
    }
    assert_eq!(sim.world.companies[&company_id].money, before);
}

/// Both live tick paths (`Simulator::tick()` and the kernel's
/// `EconomyDriver`) must charge an identical fleet-and-network an identical
/// TOTAL maintenance over an identical span -- the same "single shared
/// helper" discipline Task 4 established for running costs. Mirrors
/// `test_running_costs.rs::both_tick_paths_charge_the_same_total_running_cost_over_identical_spans`.
#[test]
fn both_tick_paths_charge_the_same_total_maintenance_over_identical_spans() {
    use transport_sim::drivers::EconomyDriver;
    use transport_sim::kernel::Microkernel;
    use transport_sim::World;

    fn install_two_owned_stations(world: &mut World, company_id: CompanyID) {
        world.companies.insert(
            company_id,
            Company::new(company_id, "Parity Estate Co".into(), Money(50_000), 0x00FF00),
        );
        world.stations.insert(
            StationID(1),
            station_owned_by(StationID(1), company_id, TileIndex::new(4, 4)),
        );
        world.stations.insert(
            StationID(2),
            station_owned_by(StationID(2), company_id, TileIndex::new(9, 9)),
        );
        world.rebuild_derived_indexes();
    }

    let company_id = CompanyID(1);

    let mut sim = Simulator::new(MapSize::new(16, 16));
    install_two_owned_stations(&mut sim.world, company_id);
    let sim_before = sim.world.companies[&company_id].money;
    for _ in 0..(TICKS_PER_MONTH * 2) {
        sim.tick();
    }
    let sim_after = sim.world.companies[&company_id].money;

    let mut kernel = Microkernel::new(MapSize::new(16, 16));
    install_two_owned_stations(&mut kernel.world, company_id);
    kernel.register_driver(EconomyDriver::new());
    let kernel_before = kernel.world.companies[&company_id].money;
    for _ in 0..(TICKS_PER_MONTH * 2) {
        kernel.tick().expect("microkernel tick failed");
    }
    let kernel_after = kernel.world.companies[&company_id].money;

    assert_eq!(sim_before, kernel_before, "sanity check: identical starting balance");
    assert_eq!(
        sim_after, kernel_after,
        "both live tick paths must charge identical total maintenance over an \
         identical span: Simulator {sim_before:?} -> {sim_after:?}, Microkernel \
         {kernel_before:?} -> {kernel_after:?}"
    );
    assert!(
        sim_after < sim_before,
        "sanity check: maintenance must actually have been charged"
    );
}

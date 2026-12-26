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
    sim.world.infrastructure_maintenance = true;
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
    sim.world.infrastructure_maintenance = true;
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

/// Pins the amount with a literal: a test that recomputed the formula could
/// not catch a wrong airport count or a wrong ownership filter.
///
/// One company, one heliport, no stations, no vehicles, two months. Upkeep of
/// a heliport: 5000 * 4 / 8 = 2500 a month (`tests/oracle/build_prices.tsv`).
#[test]
fn an_owned_airport_costs_exactly_its_hand_computed_maintenance_over_two_periods() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    sim.world.infrastructure_maintenance = true;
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
        Money(before.0 - 5_000),
        "one owned airport over two periods must cost exactly Money(5000) \
         (2 periods * 2500): {before:?} -> {after:?}"
    );
}

/// Mirrors `an_unowned_station_costs_its_owner_nothing`: an airport with
/// `company_id: None` must bill nobody. Nothing currently rules out an
/// unowned airport charging some arbitrary company, so this pins it down.
#[test]
fn an_unowned_airport_costs_its_owner_nothing() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    sim.world.infrastructure_maintenance = true;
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
    sim.world.infrastructure_maintenance = true;
    install_two_owned_stations(&mut sim.world, company_id);
    let sim_before = sim.world.companies[&company_id].money;
    for _ in 0..(TICKS_PER_MONTH * 2) {
        sim.tick();
    }
    let sim_after = sim.world.companies[&company_id].money;

    let mut kernel = Microkernel::new(MapSize::new(16, 16));
    kernel.world.infrastructure_maintenance = true;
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

/// The amounts are hand-computed from OpenTTD's rule, `price * pieces * (1 + rounded root of all pieces)`, scaled.
#[test]
fn upkeep_counts_the_pieces_that_openttd_counts() {
    use transport_sim::running_costs::periodic_infrastructure_maintenance;
    use transport_types::unit::Ticks;
    use transport_types::{BridgeType, RailType, RoadBits, RoadType, SignalType, Track, TransportMode};

    let company_id = CompanyID(1);
    let bill = |build: &dyn Fn(&mut Simulator)| {
        let mut sim = Simulator::new(MapSize::new(64, 16));
        sim.world.infrastructure_maintenance = true;
        sim.world.companies.insert(company_id, Company::new(company_id, "Pieces".into(), Money(50_000), 0));
        build(&mut sim);
        let bills = periodic_infrastructure_maintenance(&sim.world, Ticks(TICKS_PER_MONTH));
        bills.iter().map(|(_, amount)| amount.0).sum::<i64>()
    };
    let rail = |sim: &mut Simulator, x: u16, track| {
        sim.world.map.build_rail(TileIndex::new(x, 3), track, RailType::Normal, Some(company_id)).unwrap();
    };

    // 50 pieces: 10 * 8 * 50 * (1 + 7) / 2^11
    assert_eq!(bill(&|sim| (0..50).for_each(|x| rail(sim, x, Track::X))), 15);
    // 13 crossings of two tracks count four each, 52 pieces: 10 * 8 * 52 * (1 + 7) / 2^11
    let crossings = |sim: &mut Simulator| (0..13).for_each(|x| [Track::X, Track::Y].map(|t| rail(sim, x, t)).iter().for_each(drop));
    assert_eq!(bill(&crossings), 16);
    // 25 pairs of parallel tracks are just 50 pieces
    let pairs = |sim: &mut Simulator| (0..25).for_each(|x| [Track::Upper, Track::Lower].map(|t| rail(sim, x, t)).iter().for_each(drop));
    assert_eq!(bill(&pairs), 15);
    // 6 signals that show both ways are 12: 10 * 15 * 12 * (1 + 3) / 2^8, and nothing for 6 rails: 10 * 8 * 6 * 3 / 2^11
    let signals = |one_way: bool| {
        move |sim: &mut Simulator| {
            for x in 0..6 {
                rail(sim, x, Track::X);
                sim.world.map.build_signal(TileIndex::new(x, 3), SignalType::PathSignal, one_way).unwrap();
            }
        }
    };
    assert_eq!(bill(&signals(false)), 28);
    // 6 of them one-way: 10 * 15 * 6 * (1 + 2) / 2^8
    assert_eq!(bill(&signals(true)), 10);
    // 40 road tiles are 80 pieces: 10 * 16 * 80 * (1 + 9) / 2^12
    let roads = |sim: &mut Simulator| {
        for x in 0..40 {
            sim.world.map.build_road(TileIndex::new(x, 3), RoadBits::X, RoadType::Standard, Some(company_id)).unwrap();
        }
    };
    assert_eq!(bill(&roads), 31);
    // A road bridge of 5 tiles counts 5 * 2 * 4 = 40: 10 * 16 * 40 * (1 + 6) / 2^12
    let bridge = |sim: &mut Simulator| {
        let result = transport_world::bridge_tunnel::BridgeSpan::new(
            transport_types::BridgeID(1),
            company_id,
            TransportMode::Road,
            BridgeType::Wooden,
            TileIndex::new(2, 3),
            TileIndex::new(6, 3),
            2,
        );
        sim.world.bridges.insert(transport_types::BridgeID(1), result.unwrap());
    };
    assert_eq!(bill(&bridge), 10);
    // A station of 5 tiles: 100 * 5 * (1 + 2) / 2^7
    let station = |sim: &mut Simulator| {
        let mut station = station_owned_by(StationID(1), company_id, TileIndex::new(4, 4));
        station.tiles = (0..5).map(|x| TileIndex::new(x, 9)).collect();
        sim.world.stations.insert(StationID(1), station);
    };
    assert_eq!(bill(&station), 11);
}

/// Built by command, an airport comes with a station of 12 tiles. OpenTTD bills the airport alone.
#[test]
fn the_station_of_an_airport_is_not_billed_twice() {
    use transport_sim::running_costs::periodic_infrastructure_maintenance;
    use transport_types::unit::Ticks;

    let mut sim = Simulator::new(MapSize::new(32, 32));
    sim.world.infrastructure_maintenance = true;
    let company_id = CompanyID(1);
    sim.world.companies.insert(company_id, Company::new(company_id, "Air".into(), Money(50_000), 0));
    let result = sim.process_command(transport_sim::Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(4, 4),
        airport_type: AirportType::SmallAirfield,
    });
    assert!(result.is_success(), "{result:?}");
    assert_eq!(sim.world.companies[&company_id].money, Money(50_000 - 7_200));
    let bills = periodic_infrastructure_maintenance(&sim.world, Ticks(TICKS_PER_MONTH));
    assert_eq!(bills, [(company_id, Money(4_375))]);
}

/// OpenTTD: `economy.infrastructure_maintenance` is off unless the player turns it on.
#[test]
fn a_new_game_charges_no_upkeep() {
    use transport_sim::running_costs::periodic_infrastructure_maintenance;
    use transport_types::unit::Ticks;

    let mut sim = Simulator::new(MapSize::new(16, 16));
    let company_id = CompanyID(1);
    sim.world.companies.insert(company_id, Company::new(company_id, "Free".into(), Money(50_000), 0));
    let mut station = station_owned_by(StationID(1), company_id, TileIndex::new(4, 4));
    station.tiles = (0..5).map(|x| TileIndex::new(x, 9)).collect();
    sim.world.stations.insert(StationID(1), station);
    assert_eq!(periodic_infrastructure_maintenance(&sim.world, Ticks(TICKS_PER_MONTH)), []);
}

//! `BuildBridge`, `BuildTunnel` and `BuildAirport` used to build for free.
//! Each now charges `transport_economy::costs::construction_cost` after all
//! placement validation and before any mutation, exactly like `BuildRail`
//! already did -- so a command that fails for insufficient funds must leave
//! the world completely untouched (no bridge/tunnel/airport, no tiles
//! altered, no id consumed).

use transport_economy::costs::{construction_cost, ConstructionKind};
use transport_sim::{Command, CommandFailure, CommandResult, CommandSuccess, Simulator};
use transport_types::aviation::AirportType;
use transport_types::enum_::TileKind;
use transport_types::unit::Money;
use transport_types::{BridgeType, CompanyID, TileIndex, TransportMode};
use transport_world::map::MapSize;
use transport_world::Company;

fn sim_with_company(starting_money: Money) -> (Simulator, CompanyID) {
    let mut sim = Simulator::new(MapSize::new(64, 64));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Builder Co".into(), starting_money, 0x00FF00),
    );
    (sim, company_id)
}

/// Carves the same water-gap terrain `test_bridges_and_tunnels.rs` uses for
/// its steel girder bridge: land at height 1 on (9,10) and (14,10), water at
/// height 0 from (11,10) to (12,10), ramp heads at (10,10) and (13,10).
fn carve_bridge_terrain(sim: &mut Simulator) {
    for x in 9..=14 {
        let t = sim.world.map.get_mut(TileIndex::new(x, 10)).unwrap();
        if x == 11 || x == 12 {
            t.base.kind = TileKind::Water;
            t.base.height = 0;
        } else {
            t.base.kind = TileKind::Clear;
            t.base.height = 1;
        }
    }
}

/// Carves the same mountain-ridge terrain `test_bridges_and_tunnels.rs` uses
/// for its tunnel: portals at (11,15)/(14,15), peaks in between.
fn carve_tunnel_terrain(sim: &mut Simulator) {
    for x in 10..=15 {
        let t = sim.world.map.get_mut(TileIndex::new(x, 15)).unwrap();
        t.base.kind = TileKind::Clear;
        t.base.height = match x {
            12 => 5,
            13 => 6,
            _ => 2,
        };
    }
}

#[test]
fn building_a_bridge_debits_its_construction_cost() {
    let (mut sim, company_id) = sim_with_company(Money(500_000));
    carve_bridge_terrain(&mut sim);
    let before = sim.world.companies[&company_id].money;

    let result = sim.process_command(Command::BuildBridge {
        company_id,
        start_tile: TileIndex::new(10, 10),
        end_tile: TileIndex::new(13, 10),
        transport_mode: TransportMode::Rail,
        bridge_type: BridgeType::SteelGirder,
    });
    let bridge_id = match result {
        CommandResult::Success(CommandSuccess::BridgeBuilt { bridge_id, length }) => {
            assert_eq!(length, 3, "sanity: span length between (10,10) and (13,10)");
            bridge_id
        }
        other => panic!("Expected BridgeBuilt, got {other:?}"),
    };
    assert!(sim.world.bridges.contains_key(&bridge_id));

    // The span covers 4 tiles (10, 11, 12, 13 inclusive) -- the same
    // `all_tiles().len()` the handler charges for.
    let expected = construction_cost(ConstructionKind::Bridge {
        length: 4,
        bridge_type: BridgeType::SteelGirder,
        mode: TransportMode::Rail,
    });
    assert_eq!(
        sim.world.companies[&company_id].money,
        before.saturating_sub(expected)
    );
}

#[test]
fn a_broke_company_cannot_build_a_bridge_and_nothing_changes() {
    let (mut sim, company_id) = sim_with_company(Money(1));
    carve_bridge_terrain(&mut sim);
    let bridges_before = sim.world.bridges.len();
    let tile_kind_before = sim.world.map.get(TileIndex::new(10, 10)).unwrap().base.kind;

    let result = sim.process_command(Command::BuildBridge {
        company_id,
        start_tile: TileIndex::new(10, 10),
        end_tile: TileIndex::new(13, 10),
        transport_mode: TransportMode::Rail,
        bridge_type: BridgeType::SteelGirder,
    });

    assert!(matches!(
        result,
        CommandResult::Failure(CommandFailure::InsufficientFunds { .. })
    ));
    assert_eq!(sim.world.companies[&company_id].money, Money(1));
    assert_eq!(sim.world.bridges.len(), bridges_before);
    assert!(sim.world.tile_to_bridge.is_empty());
    assert_eq!(
        sim.world.map.get(TileIndex::new(10, 10)).unwrap().base.kind,
        tile_kind_before,
        "ramp tile must be untouched on a failed build"
    );
}

#[test]
fn building_a_tunnel_debits_its_construction_cost() {
    let (mut sim, company_id) = sim_with_company(Money(500_000));
    carve_tunnel_terrain(&mut sim);
    let before = sim.world.companies[&company_id].money;

    let result = sim.process_command(Command::BuildTunnel {
        company_id,
        start_tile: TileIndex::new(11, 15),
        end_tile: Some(TileIndex::new(14, 15)),
        transport_mode: TransportMode::Rail,
    });
    let tunnel_id = match result {
        CommandResult::Success(CommandSuccess::TunnelBuilt { tunnel_id, length }) => {
            assert_eq!(length, 3, "sanity: bore length between (11,15) and (14,15)");
            tunnel_id
        }
        other => panic!("Expected TunnelBuilt, got {other:?}"),
    };
    assert!(sim.world.tunnels.contains_key(&tunnel_id));

    // The bore covers 4 tiles (11, 12, 13, 14 inclusive) -- the same
    // `all_tiles().len()` the handler charges for.
    let expected = construction_cost(ConstructionKind::Tunnel { length: 4, mode: TransportMode::Rail });
    assert_eq!(
        sim.world.companies[&company_id].money,
        before.saturating_sub(expected)
    );
}

#[test]
fn a_broke_company_cannot_build_a_tunnel_and_nothing_changes() {
    let (mut sim, company_id) = sim_with_company(Money(1));
    carve_tunnel_terrain(&mut sim);
    let tunnels_before = sim.world.tunnels.len();
    let tile_kind_before = sim.world.map.get(TileIndex::new(11, 15)).unwrap().base.kind;

    let result = sim.process_command(Command::BuildTunnel {
        company_id,
        start_tile: TileIndex::new(11, 15),
        end_tile: Some(TileIndex::new(14, 15)),
        transport_mode: TransportMode::Rail,
    });

    assert!(matches!(
        result,
        CommandResult::Failure(CommandFailure::InsufficientFunds { .. })
    ));
    assert_eq!(sim.world.companies[&company_id].money, Money(1));
    assert_eq!(sim.world.tunnels.len(), tunnels_before);
    assert!(sim.world.tile_to_tunnel.is_empty());
    assert_eq!(
        sim.world.map.get(TileIndex::new(11, 15)).unwrap().base.kind,
        tile_kind_before,
        "portal tile must be untouched on a failed build"
    );
}

#[test]
fn building_an_airport_debits_its_construction_cost() {
    let (mut sim, company_id) = sim_with_company(Money(500_000));
    let before = sim.world.companies[&company_id].money;

    let result = sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(10, 10),
        airport_type: AirportType::SmallAirfield,
    });
    assert!(matches!(result, CommandResult::Success(_)), "got {result:?}");

    let expected = construction_cost(ConstructionKind::Airport {
        airport_type: AirportType::SmallAirfield,
    });
    assert_eq!(
        sim.world.companies[&company_id].money,
        before.saturating_sub(expected)
    );
}

#[test]
fn a_broke_company_cannot_build_an_airport_and_nothing_changes() {
    let (mut sim, company_id) = sim_with_company(Money(1));
    let airports_before = sim.world.airports.len();

    let result = sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(10, 10),
        airport_type: AirportType::MetropolitanAirport,
    });

    assert!(matches!(
        result,
        CommandResult::Failure(CommandFailure::InsufficientFunds { .. })
    ));
    assert_eq!(sim.world.companies[&company_id].money, Money(1));
    assert_eq!(sim.world.airports.len(), airports_before);
    assert!(sim.world.tile_to_airport.is_empty());
}

/// OpenTTD: 350 for a dock, 380 for a tile of a rail station and 100 for its track.
#[test]
fn a_station_tile_costs_a_dock_on_water_and_a_platform_on_land() {
    let (mut sim, company_id) = sim_with_company(Money(10_000));
    sim.world.map.get_mut(TileIndex::new(3, 3)).unwrap().base.kind = TileKind::Water;
    let mut station = |x| {
        let before = sim.world.companies[&company_id].money;
        let result = sim.process_command(Command::BuildStation {
            company_id,
            name: "Pier".into(),
            tiles: vec![TileIndex::new(x, 3)],
        });
        assert!(matches!(result, CommandResult::Success(_)), "{result:?}");
        before.0 - sim.world.companies[&company_id].money.0
    };
    assert_eq!(station(3), 350);
    assert_eq!(station(8), 480);
}

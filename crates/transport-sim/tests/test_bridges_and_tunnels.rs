use transport_sim::solvers::rail_path::{RailPathResult, RailPathSolver};
use transport_sim::solvers::road_path::{RoadPathResult, RoadPathSolver};
use transport_sim::{Command, CommandFailure, CommandResult, CommandSuccess, Simulator};
use transport_types::enum_::TileKind;
use transport_types::unit::Money;
use transport_types::{
    BridgeType, CompanyID, RailType, RoadBits, RoadType, TileIndex, Track, TrackBorder,
    TransportMode,
};
use transport_world::map::MapSize;
use transport_world::Company;

fn unwrap_success(result: CommandResult) -> CommandSuccess {
    match result {
        CommandResult::Success(s) => s,
        CommandResult::Failure(f) => panic!("Command unexpectedly failed: {f:?}"),
    }
}

fn unwrap_failure(result: CommandResult) -> CommandFailure {
    match result {
        CommandResult::Success(s) => panic!("Command unexpectedly succeeded: {s:?}"),
        CommandResult::Failure(f) => f,
    }
}

#[test]
fn test_rail_bridge_construction_and_pbs_navigation() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Trans-Strait Rail".into(), Money(100_000), 0x0000FF),
    );

    // Setup terrain:
    // (9, 10)  = Land (height 1)
    // (10, 10) = Ramp Head (height 1)
    // (11, 10) = Water (height 0)
    // (12, 10) = Water (height 0)
    // (13, 10) = Ramp Head (height 1)
    // (14, 10) = Land (height 1)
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

    // Connect approach tracks on land
    unwrap_success(sim.process_command(Command::BuildRail {
        company_id,
        tile: TileIndex::new(9, 10),
        track: Track::X,
        rail_type: RailType::Normal,
    }));
    unwrap_success(sim.process_command(Command::BuildRail {
        company_id,
        tile: TileIndex::new(14, 10),
        track: Track::X,
        rail_type: RailType::Normal,
    }));

    // Build Steel Girder Bridge from (10, 10) to (13, 10)
    let res = unwrap_success(sim.process_command(Command::BuildBridge {
        company_id,
        start_tile: TileIndex::new(10, 10),
        end_tile: TileIndex::new(13, 10),
        transport_mode: TransportMode::Rail,
        bridge_type: BridgeType::SteelGirder,
    }));

    let bridge_id = match res {
        CommandSuccess::BridgeBuilt { bridge_id, length } => {
            assert_eq!(length, 3);
            bridge_id
        }
        other => panic!("Expected BridgeBuilt, got {other:?}"),
    };

    // Verify indexing in World
    assert!(sim.world.bridges.contains_key(&bridge_id));
    for x in 10..=13 {
        assert_eq!(
            sim.world.tile_to_bridge.get(&TileIndex::new(x, 10)),
            Some(&bridge_id)
        );
    }

    // Verify PBS / Rail solver navigates across the bridge
    for x in 10..=13 {
        let rinfo = sim.world.map.get_rail_info(TileIndex::new(x, 10));
        assert!(rinfo.is_some());
        assert!(rinfo.unwrap().tracks.contains(Track::X));
    }

    let solver = RailPathSolver::default();
    let path_res = solver.find_path(
        &sim.world.map,
        TileIndex::new(9, 10),
        Track::X,
        TrackBorder::SouthEast,
        TileIndex::new(14, 10),
    );

    match path_res {
        RailPathResult::Found(path) => {
            assert_eq!(path.len(), 6);
            for (idx, node) in path.iter().enumerate() {
                assert_eq!(node.tile, TileIndex::new((idx + 9) as u16, 10));
                assert_eq!(node.track, Track::X);
            }
        }
        other => panic!("Expected rail path across bridge, got {other:?}"),
    }

    // Verify speed limit
    assert_eq!(BridgeType::SteelGirder.max_speed_kmh(), 112);
}

#[test]
fn test_road_bridge_construction_and_road_pathfinding() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Valley Highway Co".into(), Money(100_000), 0xFF8800),
    );

    // Setup valley along Y axis at x = 5:
    // (5, 4) = Land height 2
    // (5, 5) = Ramp start height 2
    // (5, 6) = Valley floor height 1
    // (5, 7) = Valley floor height 1
    // (5, 8) = Ramp end height 2
    // (5, 9) = Land height 2
    for y in 4..=9 {
        let t = sim.world.map.get_mut(TileIndex::new(5, y)).unwrap();
        t.base.kind = TileKind::Clear;
        t.base.height = if y == 6 || y == 7 { 1 } else { 2 };
    }

    // Connect approach road segments
    unwrap_success(sim.process_command(Command::BuildRoad {
        company_id,
        tile: TileIndex::new(5, 4),
        road_bits: RoadBits::Y,
        road_type: RoadType::Standard,
    }));
    unwrap_success(sim.process_command(Command::BuildRoad {
        company_id,
        tile: TileIndex::new(5, 9),
        road_bits: RoadBits::Y,
        road_type: RoadType::Standard,
    }));

    // Build Wooden Trestle Road Bridge from (5, 5) to (5, 8)
    let res = unwrap_success(sim.process_command(Command::BuildBridge {
        company_id,
        start_tile: TileIndex::new(5, 5),
        end_tile: TileIndex::new(5, 8),
        transport_mode: TransportMode::Road,
        bridge_type: BridgeType::Wooden,
    }));

    match res {
        CommandSuccess::BridgeBuilt { length, .. } => assert_eq!(length, 3),
        other => panic!("Expected BridgeBuilt, got {other:?}"),
    }

    // Verify road info synthesis across bridge
    for y in 5..=8 {
        let rinfo = sim.world.map.get_road_info(TileIndex::new(5, y));
        assert!(rinfo.is_some());
        assert_eq!(rinfo.unwrap().road_bits, RoadBits::Y);
    }

    // Verify RoadPathSolver navigates across bridge
    let solver = RoadPathSolver::default();
    let path_res = solver.find_path(
        &sim.world.map,
        TileIndex::new(5, 4),
        TileIndex::new(5, 9),
    );

    match path_res {
        RoadPathResult::Found(path) => {
            assert_eq!(path.len(), 6);
            for (idx, node) in path.iter().enumerate() {
                assert_eq!(*node, TileIndex::new(5, (idx + 4) as u16));
            }
        }
        other => panic!("Expected road path across bridge, got {other:?}"),
    }
}

#[test]
fn test_subterranean_tunnel_construction_and_navigation() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Alpine Boring Corp".into(), Money(100_000), 0x9900FF),
    );

    // Setup mountain ridge along X axis at y = 15:
    // (10, 15) = Plains height 2
    // (11, 15) = Entrance Portal height 2
    // (12, 15) = Mountain Peak height 5
    // (13, 15) = Mountain Peak height 6
    // (14, 15) = Exit Portal height 2
    // (15, 15) = Plains height 2
    for x in 10..=15 {
        let t = sim.world.map.get_mut(TileIndex::new(x, 15)).unwrap();
        t.base.kind = TileKind::Clear;
        t.base.height = match x {
            12 => 5,
            13 => 6,
            _ => 2,
        };
    }

    // Approach track
    unwrap_success(sim.process_command(Command::BuildRail {
        company_id,
        tile: TileIndex::new(10, 15),
        track: Track::X,
        rail_type: RailType::Normal,
    }));
    unwrap_success(sim.process_command(Command::BuildRail {
        company_id,
        tile: TileIndex::new(15, 15),
        track: Track::X,
        rail_type: RailType::Normal,
    }));

    // Build Tunnel from (11, 15) to (14, 15)
    let res = unwrap_success(sim.process_command(Command::BuildTunnel {
        company_id,
        start_tile: TileIndex::new(11, 15),
        end_tile: Some(TileIndex::new(14, 15)),
        transport_mode: TransportMode::Rail,
    }));

    let tunnel_id = match res {
        CommandSuccess::TunnelBuilt { tunnel_id, length } => {
            assert_eq!(length, 3);
            tunnel_id
        }
        other => panic!("Expected TunnelBuilt, got {other:?}"),
    };

    assert!(sim.world.tunnels.contains_key(&tunnel_id));
    for x in 11..=14 {
        assert_eq!(
            sim.world.tile_to_tunnel.get(&TileIndex::new(x, 15)),
            Some(&tunnel_id)
        );
    }

    // Path solver navigates straight through the mountain bore
    let solver = RailPathSolver::default();
    let path_res = solver.find_path(
        &sim.world.map,
        TileIndex::new(10, 15),
        Track::X,
        TrackBorder::SouthEast,
        TileIndex::new(15, 15),
    );

    match path_res {
        RailPathResult::Found(path) => {
            assert_eq!(path.len(), 6);
            for (idx, node) in path.iter().enumerate() {
                assert_eq!(node.tile, TileIndex::new((idx + 10) as u16, 15));
                assert_eq!(node.track, Track::X);
            }
        }
        other => panic!("Expected path through tunnel, got {other:?}"),
    }
}

#[test]
fn test_bridge_demolition_and_occupancy_safeguards() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Demo Ltd".into(), Money(50_000), 0x00FFFF),
    );

    for x in 10..=14 {
        let t = sim.world.map.get_mut(TileIndex::new(x, 10)).unwrap();
        t.base.kind = TileKind::Clear;
        t.base.height = 1;
    }

    let res = unwrap_success(sim.process_command(Command::BuildBridge {
        company_id,
        start_tile: TileIndex::new(10, 10),
        end_tile: TileIndex::new(12, 10),
        transport_mode: TransportMode::Rail,
        bridge_type: BridgeType::Wooden,
    }));

    let bridge_id = match res {
        CommandSuccess::BridgeBuilt { bridge_id, .. } => bridge_id,
        other => panic!("Expected BridgeBuilt, got {other:?}"),
    };

    // Purchase vehicle and put it on the bridge at (11, 10)
    let order_list_res = unwrap_success(sim.process_command(Command::CreateOrderList {}));
    let order_list_id = match order_list_res {
        CommandSuccess::OrderListCreated(id) => id,
        other => panic!("Expected OrderListCreated, got {other:?}"),
    };

    let veh_res = unwrap_success(sim.process_command(Command::PurchaseVehicle {
        company_id,
        engine_id: transport_types::EngineID(1),
        kind: transport_types::enum_::VehicleKind::Train,
        position: TileIndex::new(11, 10),
        order_list_id,
    }));
    let vehicle_id = match veh_res {
        CommandSuccess::VehiclePurchased(id) => id,
        other => panic!("Expected VehiclePurchased, got {other:?}"),
    };

    // Attempt demolition while vehicle is on the bridge -> TileOccupied
    let fail = unwrap_failure(sim.process_command(Command::RemoveBridge {
        company_id,
        tile: TileIndex::new(10, 10),
    }));
    assert_eq!(fail, CommandFailure::TileOccupied(TileIndex::new(11, 10)));

    // Move vehicle off the bridge to (20, 20)
    sim.world.vehicles.get_mut(&vehicle_id).unwrap().position = TileIndex::new(20, 20);

    // Now demolition succeeds
    let demo_res = unwrap_success(sim.process_command(Command::RemoveBridge {
        company_id,
        tile: TileIndex::new(10, 10),
    }));
    assert_eq!(demo_res, CommandSuccess::BridgeRemoved { bridge_id });

    // Verify bridge removed from world
    assert!(!sim.world.bridges.contains_key(&bridge_id));
    for x in 10..=12 {
        assert!(!sim.world.tile_to_bridge.contains_key(&TileIndex::new(x, 10)));
        assert_eq!(
            sim.world.map.get(TileIndex::new(x, 10)).unwrap().base.kind,
            TileKind::Clear
        );
    }
}

#[test]
fn test_bridge_and_tunnel_validation_constraints() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Validation Co".into(), Money(50_000), 0xFF0000),
    );

    // 1. Non-collinear diagonal endpoints
    let fail = unwrap_failure(sim.process_command(Command::BuildBridge {
        company_id,
        start_tile: TileIndex::new(5, 5),
        end_tile: TileIndex::new(8, 8),
        transport_mode: TransportMode::Rail,
        bridge_type: BridgeType::Wooden,
    }));
    match fail {
        CommandFailure::InvalidPlacement(msg) => {
            assert!(msg.contains("collinear"));
        }
        other => panic!("Expected InvalidPlacement, got {other:?}"),
    }

    // 2. Mismatched elevations
    sim.world.map.get_mut(TileIndex::new(5, 5)).unwrap().base.height = 1;
    sim.world.map.get_mut(TileIndex::new(9, 5)).unwrap().base.height = 3;
    let fail = unwrap_failure(sim.process_command(Command::BuildBridge {
        company_id,
        start_tile: TileIndex::new(5, 5),
        end_tile: TileIndex::new(9, 5),
        transport_mode: TransportMode::Rail,
        bridge_type: BridgeType::Wooden,
    }));
    match fail {
        CommandFailure::InvalidPlacement(msg) => {
            assert!(msg.contains("elevations must match"));
        }
        other => panic!("Expected InvalidPlacement, got {other:?}"),
    }

    // 3. Terrain higher than bridge deck
    sim.world.map.get_mut(TileIndex::new(9, 5)).unwrap().base.height = 1;
    sim.world.map.get_mut(TileIndex::new(7, 5)).unwrap().base.height = 4; // Spire in the middle
    let fail = unwrap_failure(sim.process_command(Command::BuildBridge {
        company_id,
        start_tile: TileIndex::new(5, 5),
        end_tile: TileIndex::new(9, 5),
        transport_mode: TransportMode::Rail,
        bridge_type: BridgeType::Wooden,
    }));
    match fail {
        CommandFailure::InvalidPlacement(msg) => {
            assert!(msg.contains("Terrain height exceeds bridge deck elevation"));
        }
        other => panic!("Expected InvalidPlacement, got {other:?}"),
    }
}

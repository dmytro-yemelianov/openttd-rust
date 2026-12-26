use transport_sim::solvers::{PbsReservationResult, RailNode, RailPathResult, RailPathSolver};
use transport_types::enum_::SignalType;
use transport_types::{CompanyID, RailType, SignalState, TileIndex, Track, TrackBorder};
use transport_world::{Map, MapSize};

#[test]
fn test_straight_rail_pathfinding() {
    let mut map = Map::new(MapSize::new(10, 10));
    let company = CompanyID(1);

    // Build straight track along X-axis from x=1 to x=5 at y=2
    for x in 1..=5 {
        map.build_rail(TileIndex::new(x, 2), Track::X, RailType::Normal, Some(company))
            .unwrap();
    }

    let solver = RailPathSolver::default();
    let res = solver.find_path(
        &map,
        TileIndex::new(1, 2),
        Track::X,
        TrackBorder::SouthEast,
        TileIndex::new(5, 2),
    );

    match res {
        RailPathResult::Found(path) => {
            assert_eq!(path.len(), 5);
            for (idx, node) in path.iter().enumerate() {
                assert_eq!(node.tile, TileIndex::new((idx + 1) as u16, 2));
                assert_eq!(node.track, Track::X);
            }
        }
        other => panic!("Expected PathResult::Found, got {other:?}"),
    }
}

#[test]
fn test_junction_curve_pathfinding() {
    let mut map = Map::new(MapSize::new(10, 10));
    let company = CompanyID(1);

    // Track 1: (1, 2) [Track X] -> exits SouthEast to (2, 2)
    map.build_rail(TileIndex::new(1, 2), Track::X, RailType::Normal, Some(company)).unwrap();
    // Track 2: (2, 2) [Track Lower] -> connects SouthWest (from 1,2) to SouthEast (to 3,2) or Left curve:
    // Notice:
    // (1, 2) exits SouthEast into (2, 2) NorthWest border.
    // At (2, 2), Track::Left connects NorthWest to SouthWest (delta (0, 1) -> (2, 3)).
    map.build_rail(TileIndex::new(2, 2), Track::Left, RailType::Normal, Some(company)).unwrap();
    // At (2, 3), enters NorthEast border. Track::Y connects NorthEast to SouthWest.
    map.build_rail(TileIndex::new(2, 3), Track::Y, RailType::Normal, Some(company)).unwrap();

    let solver = RailPathSolver::default();
    let res = solver.find_path(
        &map,
        TileIndex::new(1, 2),
        Track::X,
        TrackBorder::SouthEast,
        TileIndex::new(2, 3),
    );

    match res {
        RailPathResult::Found(path) => {
            assert_eq!(path.len(), 3);
            assert_eq!(path[0], RailNode::new(TileIndex::new(1, 2), Track::X));
            assert_eq!(path[1], RailNode::new(TileIndex::new(2, 2), Track::Left));
            assert_eq!(path[2], RailNode::new(TileIndex::new(2, 3), Track::Y));
        }
        other => panic!("Expected curved PathResult::Found, got {other:?}"),
    }
}

#[test]
fn test_pbs_concurrent_non_conflicting_reservations() {
    let mut map = Map::new(MapSize::new(10, 10));
    let company = CompanyID(1);

    // Build flat crossing at (5, 5) with both Track X and Track Y
    map.build_rail(TileIndex::new(4, 5), Track::X, RailType::Normal, Some(company)).unwrap();
    map.build_rail(TileIndex::new(5, 5), Track::X, RailType::Normal, Some(company)).unwrap();
    map.build_rail(TileIndex::new(6, 5), Track::X, RailType::Normal, Some(company)).unwrap();

    map.build_rail(TileIndex::new(5, 4), Track::Y, RailType::Normal, Some(company)).unwrap();
    map.build_rail(TileIndex::new(5, 5), Track::Y, RailType::Normal, Some(company)).unwrap();
    map.build_rail(TileIndex::new(5, 6), Track::Y, RailType::Normal, Some(company)).unwrap();

    // Place PathSignals at approach tiles
    map.build_signal(TileIndex::new(4, 5), SignalType::PathSignal, false).unwrap();
    map.build_signal(TileIndex::new(5, 4), SignalType::PathSignal, false).unwrap();

    let solver = RailPathSolver::default();

    // Train 1 approaches crossing along Track X towards (6, 5)
    let res1 = solver.try_reserve_pbs_route(
        &mut map,
        TileIndex::new(4, 5),
        Track::X,
        TrackBorder::SouthEast,
        TileIndex::new(6, 5),
    );
    assert!(matches!(res1, PbsReservationResult::Reserved(_)));

    // Train 2 approaches crossing along Track Y towards (5, 6)
    // Because crossing tracks are independent under PBS, Train 2 ALSO succeeds concurrently!
    let res2 = solver.try_reserve_pbs_route(
        &mut map,
        TileIndex::new(5, 4),
        Track::Y,
        TrackBorder::SouthWest,
        TileIndex::new(5, 6),
    );
    assert!(matches!(res2, PbsReservationResult::Reserved(_)));

    // Verify both tracks are reserved on (5, 5)
    assert!(map.is_track_reserved(TileIndex::new(5, 5), Track::X));
    assert!(map.is_track_reserved(TileIndex::new(5, 5), Track::Y));
}

#[test]
fn test_pbs_conflicting_reservation_blocks_safely() {
    let mut map = Map::new(MapSize::new(10, 10));
    let company = CompanyID(1);

    // Single-track shared bridge/corridor between (3, 5) and (6, 5)
    for x in 3..=6 {
        map.build_rail(TileIndex::new(x, 5), Track::X, RailType::Normal, Some(company)).unwrap();
    }

    // Path signal on entrance (3, 5)
    map.build_signal(TileIndex::new(3, 5), SignalType::PathSignal, false).unwrap();

    let solver = RailPathSolver::default();

    // Train 1 reserves corridor
    let res1 = solver.try_reserve_pbs_route(
        &mut map,
        TileIndex::new(3, 5),
        Track::X,
        TrackBorder::SouthEast,
        TileIndex::new(6, 5),
    );
    assert!(matches!(res1, PbsReservationResult::Reserved(_)));
    assert_eq!(map.get_rail_info(TileIndex::new(3, 5)).unwrap().signal_state, SignalState::Green);

    // Train 2 attempts to reserve same corridor
    let res2 = solver.try_reserve_pbs_route(
        &mut map,
        TileIndex::new(3, 5),
        Track::X,
        TrackBorder::SouthEast,
        TileIndex::new(6, 5),
    );
    match res2 {
        PbsReservationResult::Blocked { blocking_node } => {
            assert_eq!(blocking_node.track, Track::X);
        }
        other => panic!("Expected Blocked reservation, got {other:?}"),
    }

    // Train 1 finishes and clears all segments
    for x in 3..=6 {
        RailPathSolver::release_segment(&mut map, RailNode::new(TileIndex::new(x, 5), Track::X));
    }

    // Now Train 2 retry succeeds
    let res3 = solver.try_reserve_pbs_route(
        &mut map,
        TileIndex::new(3, 5),
        Track::X,
        TrackBorder::SouthEast,
        TileIndex::new(6, 5),
    );
    assert!(matches!(res3, PbsReservationResult::Reserved(_)));
}

use transport_types::{
    CompanyID, RailType, SignalState, SignalType, TileIndex, Track, TrackBits,
};
use transport_world::{Map, MapSize, RailTileInfo};

#[test]
fn test_track_border_connections_and_symmetry() {
    // Verify all 6 tracks connect distinct pairs of borders
    for track in Track::ALL {
        let (border_a, border_b) = track.exits();
        assert_ne!(border_a, border_b, "Track exits must connect different borders");

        // Bidirectional traversal
        assert_eq!(track.exit_from(border_a), Some(border_b));
        assert_eq!(track.exit_from(border_b), Some(border_a));

        // Neighbor delta reciprocity
        let delta_a = border_a.neighbor_delta();
        let opp_a = border_a.opposite();
        let delta_opp_a = opp_a.neighbor_delta();
        assert_eq!(delta_a.0, -delta_opp_a.0);
        assert_eq!(delta_a.1, -delta_opp_a.1);
    }
}

#[test]
fn test_rail_tile_encoding_decoding_roundtrip() {
    let original = RailTileInfo {
        tracks: TrackBits::new(TrackBits::X.0 | TrackBits::UPPER.0),
        rail_type: RailType::Electrified,
        reserved_tracks: TrackBits::X,
        signal: SignalType::PathSignal,
        signal_state: SignalState::Green,
        signal_one_way: true,
    };

    let encoded = original.encode();
    let decoded = RailTileInfo::decode(encoded);

    assert_eq!(decoded.tracks, original.tracks);
    assert_eq!(decoded.rail_type, original.rail_type);
    assert_eq!(decoded.reserved_tracks, original.reserved_tracks);
    assert_eq!(decoded.signal, original.signal);
    assert_eq!(decoded.signal_state, original.signal_state);
    assert_eq!(decoded.signal_one_way, original.signal_one_way);
}

#[test]
fn test_map_rail_construction_and_removal() {
    let mut map = Map::new(MapSize::new(10, 10));
    let tile = TileIndex::new(3, 4);
    let company_a = CompanyID(1);
    let company_b = CompanyID(2);

    // 1. Build initial track X
    let res = map.build_rail(tile, Track::X, RailType::Normal, Some(company_a));
    assert!(res.is_ok());

    let info = map.get_rail_info(tile).expect("Tile must be Rail");
    assert_eq!(info.tracks, TrackBits::X);
    assert_eq!(info.rail_type, RailType::Normal);

    // 2. Company B cannot build on Company A's tile
    let res_b = map.build_rail(tile, Track::Y, RailType::Normal, Some(company_b));
    assert!(res_b.is_err(), "Other company cannot build on owned tile");

    // 3. Company A adds crossing track Y
    let res_a2 = map.build_rail(tile, Track::Y, RailType::Normal, Some(company_a));
    assert!(res_a2.is_ok());

    let tracks = map.get_rail_tracks(tile).unwrap();
    assert_eq!(tracks, TrackBits::CROSSING);
    assert!(tracks.contains(Track::X));
    assert!(tracks.contains(Track::Y));

    // 4. Remove Track X: Track Y remains
    assert!(map.remove_rail(tile, Track::X).is_ok());
    let tracks = map.get_rail_tracks(tile).unwrap();
    assert_eq!(tracks, TrackBits::Y);

    // 5. Remove Track Y: Tile converts back to Clear
    assert!(map.remove_rail(tile, Track::Y).is_ok());
    assert!(map.get_rail_tracks(tile).is_none());
    assert!(map.get(tile).unwrap().base.kind == transport_types::enum_::TileKind::Clear);
}

#[test]
fn test_pbs_track_reservations_and_signals() {
    let mut map = Map::new(MapSize::new(10, 10));
    let tile = TileIndex::new(5, 5);
    let company = CompanyID(1);

    // Build crossing (Track X and Track Y)
    map.build_rail(tile, Track::X, RailType::Normal, Some(company)).unwrap();
    map.build_rail(tile, Track::Y, RailType::Normal, Some(company)).unwrap();

    // Place PathSignal
    map.build_signal(tile, SignalType::PathSignal, false).unwrap();
    let info = map.get_rail_info(tile).unwrap();
    assert_eq!(info.signal, SignalType::PathSignal);
    assert_eq!(info.signal_state, SignalState::Red);

    // Train A reserves Track X
    assert!(!map.is_track_reserved(tile, Track::X));
    assert!(map.reserve_track(tile, Track::X));
    assert!(map.is_track_reserved(tile, Track::X));

    // Duplicate reservation on Track X fails
    assert!(!map.reserve_track(tile, Track::X));

    // Non-conflicting Track Y reservation succeeds (crossing tracks can be reserved independently!)
    assert!(map.reserve_track(tile, Track::Y));
    assert!(map.is_track_reserved(tile, Track::Y));

    // Train A clears Track X
    map.free_track(tile, Track::X);
    assert!(!map.is_track_reserved(tile, Track::X));
    assert!(map.is_track_reserved(tile, Track::Y));

    // Train B clears Track Y
    map.free_track(tile, Track::Y);
    assert!(!map.is_track_reserved(tile, Track::Y));
}

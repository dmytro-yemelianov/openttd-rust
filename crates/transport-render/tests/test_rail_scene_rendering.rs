use transport_render::backend::{Color, SpriteId};
use transport_render::camera::Camera;
use transport_render::interpolator::FrameInterpolator;
use transport_render::scene::SceneBuilder;
use transport_render::software::SoftwareFramebuffer;
use transport_types::{
    CompanyID, EngineID, OrderListID, RailType, SignalType, TileIndex, TileKind, Track,
    TrackBits, VehicleID, VehicleKind,
};
use transport_world::map::{MapSize, RailTileInfo};
use transport_world::train::{TrainConsist, TrainEngineDef, TrainWagon, TrainWagonDef};
use transport_world::Vehicle;

#[test]
fn test_rail_scene_rendering_tracks_signals_and_consists() {
    let mut world = transport_sim::World::new(MapSize::new(20, 20));
    let company_id = CompanyID(1);

    // 1. Build a rail tile with Track X and a Path Signal
    let rail_tile = TileIndex::new(5, 5);
    if let Some(t) = world.map.get_mut(rail_tile) {
        t.base.kind = TileKind::Rail;
        let info = RailTileInfo {
            tracks: TrackBits::X,
            rail_type: RailType::Normal,
            reserved_tracks: TrackBits::new(0),
            signal: SignalType::PathSignal,
            signal_state: transport_types::SignalState::Green,
            signal_one_way: false,
        };
        t.extension.data = info.encode();
    }

    // 2. Set up a train consist: lead locomotive at (5, 5) and trailing wagon at (5, 4)
    let vid = VehicleID(10);
    let mut vehicle = Vehicle::new(
        vid,
        company_id,
        EngineID(1),
        VehicleKind::Train,
        rail_tile,
        OrderListID(1),
    );
    vehicle.state = transport_types::VehicleState::Traveling;
    world.vehicles.insert(vid, vehicle);

    let mut consist = TrainConsist::new(vid, TrainEngineDef::default_steam(), rail_tile, Track::X);
    let wagon_pos = TileIndex::new(5, 4);
    consist.wagons.push(TrainWagon::new(
        TrainWagonDef::passenger_coach(),
        wagon_pos,
        Track::X,
    ));
    world.train_consists.insert(vid, consist);

    // 3. Build scene
    let camera = Camera::new(400.0, 300.0, transport_render::ProjectionMode::Isometric);
    let interpolator = FrameInterpolator::new();
    let mut scene = SceneBuilder::new();
    scene.build(&world, &interpolator, &camera, 1.0);

    // 4. Verify items
    let has_rail_track = scene.items.iter().any(|item| match item.sprite {
        SpriteId::RailTrack(bits) => bits == TrackBits::X,
        _ => false,
    });
    assert!(has_rail_track, "Expected RailTrack sprite in scene graph");

    let has_rail_signal = scene.items.iter().any(|item| match item.sprite {
        SpriteId::RailSignal(sig, state) => {
            sig == SignalType::PathSignal && state == transport_types::SignalState::Green
        }
        _ => false,
    });
    assert!(has_rail_signal, "Expected RailSignal sprite in scene graph");

    let train_vehicle_sprites: Vec<_> = scene
        .items
        .iter()
        .filter(|item| matches!(item.sprite, SpriteId::Vehicle(VehicleKind::Train, _)))
        .collect();
    assert_eq!(
        train_vehicle_sprites.len(),
        2,
        "Expected 2 train sprites: 1 locomotive + 1 wagon"
    );

    // 5. Render to software framebuffer
    let mut fb = SoftwareFramebuffer::new(400, 300);
    scene.render(&mut fb, &camera, Color::rgba(20, 30, 40, 255));
    assert_eq!(fb.pixels.len(), 400 * 300);
}

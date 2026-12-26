use transport_render::backend::{Color, Heading8, NullBackend, RenderBackend, ScreenRect, SpriteId, Vec2};
use transport_render::camera::{Camera, ProjectionMode};
use transport_render::depth::{
    calculate_isometric_depth, sort_render_items, RenderItem, RenderLayer,
};
use transport_render::interpolator::FrameInterpolator;
use transport_render::scene::SceneBuilder;
use transport_sim::World;
use transport_types::enum_::{TileKind, VehicleKind, VehicleState};
use transport_types::{
    BuildingID, CompanyID, EngineID, Money, OrderListID, StationID, TileIndex, TownID, VehicleID,
};
use transport_world::definitions::Station;
use transport_world::entities::{Company, Vehicle};
use transport_world::map::MapSize;
use transport_world::town::{Building, BuildingKind, Town};

#[test]
fn test_null_backend_recording() {
    let mut backend = NullBackend::new();
    backend.begin_frame(800, 600, Color::BLACK);
    backend.draw_rect(ScreenRect::new(10.0, 10.0, 100.0, 50.0), Color::RED, true);
    backend.draw_sprite(
        Vec2::new(150.0, 150.0),
        SpriteId::Terrain(TileKind::Grass),
        100.0,
        Color::WHITE,
    );
    backend.draw_text(Vec2::new(20.0, 20.0), "Hello Simulation", 16.0, Color::GREEN);
    backend.end_frame();

    assert_eq!(backend.frame_count, 1);
    assert_eq!(backend.sprite_count(), 1);
    assert_eq!(backend.commands.len(), 5);
}

#[test]
fn test_camera_coordinate_roundtrip() {
    let mut camera = Camera::new(1000.0, 800.0, ProjectionMode::Isometric);
    camera.offset = Vec2::new(50.0, 30.0);
    camera.set_zoom(1.0);

    let test_tiles = [
        TileIndex::new(5, 5),
        TileIndex::new(12, 8),
        TileIndex::new(20, 15),
        TileIndex::new(0, 0),
    ];

    for &tile in &test_tiles {
        let screen_pos = camera.world_to_screen(tile, (8, 8), 0);
        let recovered = camera.screen_to_world(screen_pos);
        assert_eq!(
            recovered,
            Some(tile),
            "Isometric world->screen->world roundtrip must recover original tile"
        );
    }

    // Orthographic projection roundtrip
    camera.projection = ProjectionMode::Orthographic;
    for &tile in &test_tiles {
        let screen_pos = camera.world_to_screen(tile, (8, 8), 0);
        let recovered = camera.screen_to_world(screen_pos);
        assert_eq!(
            recovered,
            Some(tile),
            "Orthographic world->screen->world roundtrip must recover original tile"
        );
    }
}

#[test]
fn test_camera_frustum_culling_bounds() {
    let camera = Camera::new(600.0, 400.0, ProjectionMode::Isometric);
    let (min_t, max_t) = camera.visible_tile_bounds(200, 200);

    // Visible box must be a small bounded sub-window, not the whole 200x200 map
    let visible_area = (max_t.x - min_t.x) as u32 * (max_t.y - min_t.y) as u32;
    assert!(
        visible_area < 200 * 200,
        "Frustum culling must strictly bound visible tiles to viewport size"
    );
    assert!(max_t.x < 200 && max_t.y < 200);
}

#[test]
fn test_sub_tick_frame_interpolation() {
    let mut interpolator = FrameInterpolator::new();
    let camera = Camera::new(800.0, 600.0, ProjectionMode::Isometric);
    let vid = VehicleID(42);

    let pos1 = TileIndex::new(4, 4);
    let pos2 = TileIndex::new(8, 8);

    interpolator.update_vehicle(vid, pos1, (8, 8));
    interpolator.update_vehicle(vid, pos2, (8, 8));

    // Alpha 0.0 -> at pos1
    let (screen_0, heading_0) = interpolator
        .interpolate_vehicle(vid, 0.0, &camera, 0)
        .unwrap();
    let expected_0 = camera.world_to_screen(pos1, (8, 8), 0);
    assert_eq!(screen_0, expected_0);
    assert_eq!(heading_0, Heading8::SouthEast);

    // Alpha 1.0 -> at pos2
    let (screen_1, _) = interpolator
        .interpolate_vehicle(vid, 1.0, &camera, 0)
        .unwrap();
    let expected_1 = camera.world_to_screen(pos2, (8, 8), 0);
    assert_eq!(screen_1, expected_1);

    // Alpha 0.5 -> exactly at midpoint
    let (screen_half, _) = interpolator
        .interpolate_vehicle(vid, 0.5, &camera, 0)
        .unwrap();
    let expected_half = Vec2::new(
        (expected_0.x + expected_1.x) / 2.0,
        (expected_0.y + expected_1.y) / 2.0,
    );
    assert!((screen_half.x - expected_half.x).abs() < 0.01);
    assert!((screen_half.y - expected_half.y).abs() < 0.01);
}

#[test]
fn test_isometric_depth_sorting_invariants() {
    let mut items = vec![
        RenderItem::new(
            Vec2::ZERO,
            SpriteId::Building(BuildingKind::Commercial),
            calculate_isometric_depth(10, 10, 0, RenderLayer::Building),
            Color::WHITE,
        ),
        RenderItem::new(
            Vec2::ZERO,
            SpriteId::Terrain(TileKind::Grass),
            calculate_isometric_depth(2, 2, 0, RenderLayer::Ground),
            Color::WHITE,
        ),
        RenderItem::new(
            Vec2::ZERO,
            SpriteId::Vehicle(VehicleKind::Ship, Heading8::North),
            calculate_isometric_depth(5, 5, 0, RenderLayer::Vehicle),
            Color::WHITE,
        ),
    ];

    sort_render_items(&mut items);

    // Background tile (2, 2) must be first, followed by (5, 5), followed by (10, 10)
    assert_eq!(items[0].sprite, SpriteId::Terrain(TileKind::Grass));
    assert!(matches!(items[1].sprite, SpriteId::Vehicle(..)));
    assert_eq!(
        items[2].sprite,
        SpriteId::Building(BuildingKind::Commercial)
    );
}

#[test]
fn test_end_to_end_scene_builder_render() {
    let mut world = World::new(MapSize::new(30, 30));
    let company_id = CompanyID(1);
    world.companies.insert(
        company_id,
        Company::new(company_id, "Visual Ferry".into(), Money(5000), 0xFF0000),
    );

    let dock_tile = TileIndex::new(5, 5);
    let st_id = StationID(10);
    world.stations.insert(
        st_id,
        Station::new(st_id, "South Pier".into(), vec![dock_tile]),
    );
    world.tile_to_station.insert(dock_tile, st_id);

    let town_id = TownID(1);
    let mut town = Town::new(town_id, "Pier City".into(), dock_tile);
    town.building_ids.push(BuildingID(1));
    world.towns.insert(town_id, town);
    world.buildings.insert(
        BuildingID(1),
        Building::new(
            BuildingID(1),
            town_id,
            TileIndex::new(6, 5),
            BuildingKind::Commercial,
            30,
        ),
    );

    let ship_id = VehicleID(1);
    let mut ship = Vehicle::new(
        ship_id,
        company_id,
        EngineID(1),
        VehicleKind::Ship,
        dock_tile,
        OrderListID(1),
    );
    ship.state = VehicleState::Traveling;
    world.vehicles.insert(ship_id, ship);

    let camera = Camera::new(800.0, 600.0, ProjectionMode::Isometric);
    let interpolator = FrameInterpolator::new();
    let mut builder = SceneBuilder::new();

    builder.build(&world, &interpolator, &camera, 0.5);

    assert!(
        !builder.items.is_empty(),
        "Scene graph must contain visible items"
    );

    let mut backend = NullBackend::new();
    builder.render(&mut backend, &camera, Color::BLACK);

    assert_eq!(backend.frame_count, 1);
    assert!(backend.sprite_count() >= builder.items.len());
}

#[test]
fn test_software_framebuffer_ppm_and_bmp() {
    use transport_render::SoftwareFramebuffer;

    let mut fb = SoftwareFramebuffer::new(64, 48);
    assert_eq!(fb.pixels.len(), 64 * 48);

    // Draw background and diamond
    fb.begin_frame(64, 48, Color::BLUE);
    fb.draw_isometric_diamond(32, 24, 16, 8, Color::GREEN);

    let ppm = fb.to_ppm();
    assert!(ppm.starts_with(b"P6\n64 48\n255\n"));
    assert_eq!(ppm.len(), "P6\n64 48\n255\n".len() + 64 * 48 * 3);

    let bmp = fb.to_bmp();
    assert!(bmp.starts_with(b"BM"));
    assert_eq!(bmp.len(), 54 + (64 * 3) * 48);
}

#[test]
fn test_sprite_atlas_load_curated_and_fallback() {
    use std::path::Path;
    use transport_render::atlas::SpriteAtlas;

    // Test fallback atlas creation
    let fallback = SpriteAtlas::with_builtin_fallback();
    assert!(fallback.get(&SpriteId::Terrain(TileKind::Grass)).is_some());
    assert!(fallback.get(&SpriteId::Terrain(TileKind::Water)).is_some());
    assert!(fallback
        .get(&SpriteId::Vehicle(VehicleKind::Ship, Heading8::North))
        .is_some());

    // Test loading curated assets from disk
    let curated_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sprites/curated");
    if curated_path.exists() {
        let mut atlas = transport_render::SpriteAtlas::new();
        let loaded = atlas
            .load_curated_assets(&curated_path)
            .expect("Loading curated assets must succeed");
        assert!(loaded >= 6, "Must load at least 6 curated sprites");

        let grass_bmp = atlas
            .get(&SpriteId::Terrain(TileKind::Grass))
            .expect("Grass sprite must be present");
        assert_eq!(grass_bmp.width, 64);
        assert_eq!(grass_bmp.height, 32);
        assert_eq!(grass_bmp.origin_x, 32);
        assert_eq!(grass_bmp.origin_y, 16);
    }
}

#[test]
fn test_software_framebuffer_sprite_rendering() {
    use std::path::Path;
    use transport_render::SoftwareFramebuffer;

    let mut fb = SoftwareFramebuffer::new(128, 128);
    let curated_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sprites/curated");
    if curated_path.exists() {
        let _ = fb.atlas.load_curated_assets(&curated_path);
    }

    fb.begin_frame(128, 128, Color::BLACK);
    // Draw grass sprite at center
    fb.draw_sprite(
        Vec2::new(64.0, 64.0),
        SpriteId::Terrain(TileKind::Grass),
        0.0,
        Color::WHITE,
    );
    // Draw ship sprite
    fb.draw_sprite(
        Vec2::new(64.0, 50.0),
        SpriteId::Vehicle(VehicleKind::Ship, Heading8::East),
        10.0,
        Color::WHITE,
    );
    fb.end_frame();

    // Check that non-background pixels were drawn
    let non_black_count = fb.pixels.iter().filter(|&&p| p != 0xFF000000).count();
    assert!(
        non_black_count > 100,
        "Framebuffer should contain rendered sprite pixels, got {non_black_count}"
    );

    let bmp = fb.to_bmp();
    assert!(bmp.len() > 54);
}

#[test]
fn test_export_rendered_scene_image() {
    use std::fs;
    use std::path::Path;
    use transport_render::SoftwareFramebuffer;

    let width = 640;
    let height = 480;
    let mut fb = SoftwareFramebuffer::new(width, height);
    let curated_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sprites/curated");
    if curated_path.exists() {
        let _ = fb.atlas.load_curated_assets(&curated_path);
    }

    fb.begin_frame(width, height, Color::rgb(15, 20, 28));

    let center_x = 320.0;
    let center_y = 100.0;

    // Painter's sorting: sum = tx + ty
    for sum in 0..=18 {
        for tx in 0..=9 {
            let ty = sum - tx;
            if !(0..=9).contains(&ty) {
                continue;
            }

            let sx = (tx as f32 - ty as f32) * 32.0 + center_x;
            let sy = (tx as f32 + ty as f32) * 16.0 + center_y;

            let is_water = tx < 4 && ty < 4;
            let is_dock = (tx == 4 && ty == 2) || (tx == 2 && ty == 4);

            if is_water {
                fb.draw_sprite(
                    Vec2::new(sx, sy),
                    SpriteId::Terrain(TileKind::Water),
                    0.0,
                    Color::WHITE,
                );
            } else if is_dock {
                fb.draw_sprite(
                    Vec2::new(sx, sy),
                    SpriteId::Terrain(TileKind::Station),
                    0.0,
                    Color::WHITE,
                );
            } else {
                fb.draw_sprite(
                    Vec2::new(sx, sy),
                    SpriteId::Terrain(TileKind::Grass),
                    0.0,
                    Color::WHITE,
                );

                // Add town buildings
                if (tx == 6 && ty == 5) || (tx == 7 && ty == 6) {
                    fb.draw_sprite(
                        Vec2::new(sx, sy),
                        SpriteId::Building(BuildingKind::Residential),
                        10.0,
                        Color::WHITE,
                    );
                } else if tx == 7 && ty == 5 {
                    fb.draw_sprite(
                        Vec2::new(sx, sy),
                        SpriteId::Building(BuildingKind::Commercial),
                        10.0,
                        Color::WHITE,
                    );
                } else if (tx + ty * 3) % 4 == 0 {
                    // Trees scattered across the grass
                    fb.draw_sprite(
                        Vec2::new(sx, sy),
                        SpriteId::Terrain(TileKind::Trees),
                        5.0,
                        Color::WHITE,
                    );
                }
            }

            // Ferry sailing across the water
            if tx == 2 && ty == 2 {
                fb.draw_sprite(
                    Vec2::new(sx, sy),
                    SpriteId::Vehicle(VehicleKind::Ship, Heading8::East),
                    20.0,
                    Color::WHITE,
                );
            }
        }
    }

    fb.end_frame();

    let bmp = fb.to_bmp();
    let out_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let _ = fs::create_dir_all(&out_dir);
    let out_path = out_dir.join("rendered_scene.bmp");
    fs::write(&out_path, &bmp).expect("Failed to write rendered_scene.bmp");
    assert!(out_path.exists());
}

#[test]
fn building_sprites_include_their_walls_down_to_the_ground() {
    use std::path::Path;
    use transport_world::town::BuildingKind;

    let mut atlas = transport_render::SpriteAtlas::new();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sprites/curated");
    atlas.load_curated_assets(&dir).unwrap();
    for kind in [BuildingKind::Residential, BuildingKind::Commercial] {
        let sprite = atlas.get(&SpriteId::Building(kind)).unwrap();
        let lowest = sprite.pixels.iter().rposition(|p| p >> 24 != 0).unwrap() as i32
            / sprite.width as i32;
        // The tile's front corner is 16 pixels below its centre.
        let below_centre = lowest - sprite.origin_y;
        assert!((4..=16).contains(&below_centre), "{kind:?} ends at {below_centre}");
    }
}

/// The browser is served its own copy of the curated sprites.
#[test]
fn web_sprites_match_the_curated_ones() {
    use std::path::Path;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (name, _) in transport_render::atlas::CURATED_SPRITES {
        let curated = std::fs::read(root.join("assets/sprites/curated").join(name)).unwrap();
        let web = std::fs::read(root.join("web/assets/sprites").join(name)).unwrap();
        assert!(curated == web, "{name} differs");
    }
}

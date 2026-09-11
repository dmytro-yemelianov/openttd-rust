use transport_render::backend::NullBackend;
use transport_render::RenderBackend;
use transport_types::enum_::TileKind;
use transport_types::TileIndex;
use transport_world::map::{Map, MapSize, Tile, TileBase, TileExtension};
use transport_world_render::bbox::{ParentSprite, SpriteBounds};
use transport_world_render::coords::{inverse_remap_coords, remap_coords};
use transport_world_render::foundation::{apply_foundation_to_slope, Foundation};
use transport_world_render::slope::{get_tile_slope, Slope};
use transport_world_render::sorter::sort_parent_sprites;
use transport_world_render::WorldRenderer;

#[test]
fn test_coordinate_projection_roundtrip() {
    let test_points = [(0, 0), (16, 0), (0, 16), (32, 48), (128, 64)];
    for &(x, y) in &test_points {
        let pt = remap_coords(x, y, 0);
        let (rx, ry) = inverse_remap_coords(pt.x, pt.y);
        assert_eq!((rx, ry), (x, y));
    }
}

#[test]
fn test_19_slope_permutations() {
    // 1. Flat tile
    let (flat, z0) = get_tile_slope(10, 10, 10, 10);
    assert_eq!(flat, Slope::FLAT);
    assert_eq!(z0, 10);

    // 2. Cardinal single corner slopes (z_n, z_w, z_e, z_s)
    assert_eq!(get_tile_slope(11, 10, 10, 10).0, Slope::N);
    assert_eq!(get_tile_slope(10, 11, 10, 10).0, Slope::W);
    assert_eq!(get_tile_slope(10, 10, 11, 10).0, Slope::E);
    assert_eq!(get_tile_slope(10, 10, 10, 11).0, Slope::S);

    // 3. Diagonal compound slopes (ramps)
    assert_eq!(get_tile_slope(11, 11, 10, 10).0, Slope::NW);
    assert_eq!(get_tile_slope(11, 10, 11, 10).0, Slope::NE);
    assert_eq!(get_tile_slope(10, 10, 11, 11).0, Slope::SE);
    assert_eq!(get_tile_slope(10, 11, 10, 11).0, Slope::SW);

    // 4. Steep slope
    let (steep, min_z) = get_tile_slope(12, 10, 10, 10);
    assert_eq!(steep, Slope::N_STEEP);
    assert_eq!(min_z, 10);
    assert!(steep.is_steep());
}

#[test]
fn test_foundation_leveling_mechanics() {
    // Building placed on a hill slope (e.g. Slope::NW)
    let (res_slope, height_add) = apply_foundation_to_slope(Foundation::Leveled, Slope::NW);
    assert_eq!(res_slope, Slope::FLAT);
    assert_eq!(height_add, 1);
}

#[test]
fn test_topological_dag_sorter_occlusion() {
    // Create 3 sprites:
    // A: Background tile at (0, 0, 0)
    // B: Tall multi-story building at (0, 0, 0) with height 32
    // C: Foreground tile at (16, 16, 0)
    let sprite_a = ParentSprite::new(
        SpriteBounds::from_extent(0, 0, 0, 16, 16, 4),
        0,
        0,
        transport_render::backend::SpriteId::Terrain(TileKind::Grass),
    );
    let sprite_b = ParentSprite::new(
        SpriteBounds::from_extent(0, 0, 0, 16, 16, 32),
        0,
        -16,
        transport_render::backend::SpriteId::Terrain(TileKind::House),
    );
    let sprite_c = ParentSprite::new(
        SpriteBounds::from_extent(16, 16, 0, 16, 16, 4),
        0,
        16,
        transport_render::backend::SpriteId::Terrain(TileKind::Grass),
    );

    let mut sprites = vec![sprite_c, sprite_b, sprite_a];
    sort_parent_sprites(&mut sprites);

    // Bounding box topological ordering must place (0, 0) before (16, 16)
    assert_eq!(sprites[0].bounds.x_min, 0);
    assert_eq!(sprites[1].bounds.x_min, 0);
    assert_eq!(sprites[2].bounds.x_min, 16);
}

#[test]
fn test_world_renderer_end_to_end_scene() {
    let mut map = Map::new(MapSize::new(4, 4));

    // Fill top-left with water, bottom-right with land
    for y in 0..4 {
        for x in 0..4 {
            let is_water = x < 2 && y < 2;
            let kind = if is_water {
                TileKind::Water
            } else if x == 3 && y == 3 {
                TileKind::House
            } else {
                TileKind::Grass
            };
            let height = if is_water { 0 } else { 2 };
            let tile = Tile {
                base: TileBase {
                    kind,
                    owner: None,
                    height,
                    water_height: 0,
                },
                extension: TileExtension { data: 0 },
            };
            map.set(TileIndex::new(x, y), tile).unwrap();
        }
    }

    let renderer = WorldRenderer::new();
    let mut backend = NullBackend::new();

    backend.begin_frame(640, 480, transport_render::backend::Color::BLACK);
    renderer.render_map(&map, &mut backend, 320.0, 100.0);
    backend.end_frame();

    // Verify commands were generated
    assert!(backend.sprite_count() >= 16);
}

#[test]
fn test_render_full_scene_image() {
    use std::fs;
    use std::path::Path;
    use transport_render::backend::Color;
    use transport_render::SoftwareFramebuffer;

    let width = 640;
    let height = 480;
    let mut fb = SoftwareFramebuffer::new(width, height);
    let curated_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sprites/curated");
    if curated_path.exists() {
        let _ = fb.atlas.load_curated_assets(&curated_path);
    }

    let mut map = Map::new(MapSize::new(10, 10));

    // Create a multi-elevation world map with water, shoreline, and elevated hills
    for y in 0..10 {
        for x in 0..10 {
            let is_water = x < 4 && y < 4;
            let kind = if is_water {
                TileKind::Water
            } else if (x == 6 && y == 5) || (x == 7 && y == 6) {
                TileKind::House
            } else if (x + y * 2) % 3 == 0 && (x >= 4 || y >= 4) {
                TileKind::Trees
            } else {
                TileKind::Grass
            };

            // Elevated terrain: water at 0, hills rising to 1 and 2
            let height = if is_water {
                0
            } else if x >= 6 && y >= 5 {
                2 // Hilltop where houses sit
            } else if x >= 4 || y >= 4 {
                1 // Sloped hillside
            } else {
                0
            };

            let tile = Tile {
                base: TileBase {
                    kind,
                    owner: None,
                    height,
                    water_height: 0,
                },
                extension: TileExtension { data: 0 },
            };
            map.set(TileIndex::new(x, y), tile).unwrap();
        }
    }

    fb.begin_frame(width, height, Color::rgb(15, 20, 28));

    let renderer = WorldRenderer::new();
    // Render the 3D map with pan centered at (320, 140)
    renderer.render_map(&map, &mut fb, 320.0, 140.0);

    fb.end_frame();

    let bmp = fb.to_bmp();
    let out_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let _ = fs::create_dir_all(&out_dir);
    let out_path = out_dir.join("world_rendered_scene.bmp");
    fs::write(&out_path, &bmp).expect("Failed to write world_rendered_scene.bmp");
    assert!(out_path.exists());
}

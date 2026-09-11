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

    // 2. Cardinal single corner slopes
    assert_eq!(get_tile_slope(11, 10, 10, 10).0, Slope::N);
    assert_eq!(get_tile_slope(10, 11, 10, 10).0, Slope::E);
    assert_eq!(get_tile_slope(10, 10, 11, 10).0, Slope::S);
    assert_eq!(get_tile_slope(10, 10, 10, 11).0, Slope::W);

    // 3. Diagonal compound slopes (ramps)
    assert_eq!(get_tile_slope(11, 10, 10, 11).0, Slope::NW);
    assert_eq!(get_tile_slope(11, 11, 10, 10).0, Slope::NE);
    assert_eq!(get_tile_slope(10, 11, 11, 10).0, Slope::SE);
    assert_eq!(get_tile_slope(10, 10, 11, 11).0, Slope::SW);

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

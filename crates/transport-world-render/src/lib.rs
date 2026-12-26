pub mod bbox;
pub mod coords;
pub mod foundation;
pub mod slope;
pub mod sorter;
pub mod tiles;

pub use bbox::{ChildSprite, ParentSprite, SpriteBounds};
pub use coords::{inverse_remap_coords, remap_coords, remap_coords_viewport, Coord3D, Point};
pub use foundation::{apply_foundation_to_slope, Foundation};
pub use slope::{get_tile_slope, Corner, Slope};
pub use sorter::sort_parent_sprites;

use transport_render::backend::{Color, RenderBackend, Vec2};
use transport_types::enum_::TileKind;
use transport_types::TileIndex;
use transport_world::map::Map;
use transport_world::town::BuildingKind;

/// High-Level World Renderer.
///
/// Implements the upstream OpenTTD viewport rendering architecture:
/// 1. Contextual tile dispatch with slope and neighbor awareness
/// 2. 3D isometric bounding box collection
/// 3. Topological DAG sprite sorting (`ViewportSortParentSprites`)
/// 4. Agnostic backend emission
#[derive(Debug, Clone, Default)]
pub struct WorldRenderer {}

impl WorldRenderer {
    pub fn new() -> Self {
        Self {}
    }

    /// Collect, topologically sort, and dispatch draw commands for a rectangular map region.
    pub fn render_map<B: RenderBackend>(
        &self,
        map: &Map,
        backend: &mut B,
        pan_x: f32,
        pan_y: f32,
    ) {
        let mut sprites = Vec::with_capacity((map.size().width as usize) * (map.size().height as usize) * 2);

        // 1. Dispatch tile drawers for each tile on the map
        for y in 0..map.size().height {
            for x in 0..map.size().width {
                let tile = TileIndex::new(x, y);
                let tile_rec = match map.get(tile) {
                    Some(t) => t,
                    None => continue,
                };

                match tile_rec.base.kind {
                    TileKind::Water => {
                        tiles::draw_tile_water(tile, map, &mut sprites);
                    }
                    TileKind::House => {
                        tiles::draw_tile_town(tile, BuildingKind::Residential, map, &mut sprites);
                    }
                    TileKind::Rail => {
                        tiles::draw_tile_rail(tile, map, &mut sprites);
                    }
                    TileKind::Road => {
                        tiles::draw_tile_road(tile, map, &mut sprites);
                    }
                    TileKind::Industry => {
                        tiles::draw_tile_industry(tile, map, &mut sprites);
                    }
                    TileKind::TunnelBridge => {
                        tiles::draw_tile_bridge_tunnel(tile, map, &mut sprites);
                    }
                    TileKind::Airport => {
                        tiles::draw_tile_airport(tile, map, &mut sprites);
                    }
                    _ => {
                        tiles::draw_tile_terrain(tile, map, &mut sprites);
                    }
                }
            }
        }

        // 2. Sort using OpenTTD's 3D topological sorter
        sort_parent_sprites(&mut sprites);

        // 3. Emit draw calls to backend
        for parent in &sprites {
            let px = parent.screen_x as f32 + pan_x;
            let py = parent.screen_y as f32 + pan_y;

            backend.draw_sprite(Vec2::new(px, py), parent.sprite_id, 0.0, Color::WHITE);

            for child in &parent.children {
                backend.draw_sprite(
                    Vec2::new(px + child.offset_x as f32, py + child.offset_y as f32),
                    child.sprite_id,
                    0.0,
                    Color::WHITE,
                );
            }
        }
    }
}

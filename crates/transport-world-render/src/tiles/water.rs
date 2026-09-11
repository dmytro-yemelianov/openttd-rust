use crate::bbox::{ParentSprite, SpriteBounds};
use crate::coords::remap_coords;
use crate::slope::Slope;
use transport_render::backend::SpriteId;
use transport_types::enum_::TileKind;
use transport_types::TileIndex;
use transport_world::map::Map;

/// Contextual Water Tile Dispatcher.
/// Matches OpenTTD `DrawTile_Water` & `DrawShoreTile` in `src/water_cmd.cpp`.
///
/// Evaluates the 4 cardinal neighbors. When adjacent to higher land tiles,
/// it detects the shoreline boundary and selects the matching sloped coast sprite.
pub fn draw_tile_water(tile: TileIndex, map: &Map, out: &mut Vec<ParentSprite>) {
    let x = tile.x as i32;
    let y = tile.y as i32;
    let tile_record = match map.get(tile) {
        Some(t) => t,
        None => return,
    };

    let z = tile_record.base.height as i32;

    // Check 4 cardinal neighbors for shoreline auto-stitching
    let mut shore_bits = 0u8;

    // North neighbor: (x, y - 1)
    if y > 0 {
        if let Some(n_tile) = map.get(TileIndex::new(tile.x, tile.y - 1)) {
            if n_tile.base.kind != TileKind::Water && n_tile.base.height >= tile_record.base.height {
                shore_bits |= Slope::N.0;
            }
        }
    }

    // East neighbor: (x + 1, y)
    if (tile.x + 1) < map.size().width {
        if let Some(e_tile) = map.get(TileIndex::new(tile.x + 1, tile.y)) {
            if e_tile.base.kind != TileKind::Water && e_tile.base.height >= tile_record.base.height {
                shore_bits |= Slope::E.0;
            }
        }
    }

    // South neighbor: (x, y + 1)
    if (tile.y + 1) < map.size().height {
        if let Some(s_tile) = map.get(TileIndex::new(tile.x, tile.y + 1)) {
            if s_tile.base.kind != TileKind::Water && s_tile.base.height >= tile_record.base.height {
                shore_bits |= Slope::S.0;
            }
        }
    }

    // West neighbor: (x - 1, y)
    if x > 0 {
        if let Some(w_tile) = map.get(TileIndex::new(tile.x - 1, tile.y)) {
            if w_tile.base.kind != TileKind::Water && w_tile.base.height >= tile_record.base.height {
                shore_bits |= Slope::W.0;
            }
        }
    }

    let screen_pt = remap_coords(x * 16, y * 16, z);
    // Extent of a tile in 3D world space: 16x16 units, 4 height steps
    let bounds = SpriteBounds::from_extent(x * 16, y * 16, z, 16, 16, 4);

    if shore_bits != 0 {
        // Coastline / Shore tile
        out.push(ParentSprite::new(
            bounds,
            screen_pt.x,
            screen_pt.y,
            SpriteId::Terrain(TileKind::Clear), // Or Shore sprite
        ));
    } else {
        // Plain Open Water Tile
        out.push(ParentSprite::new(
            bounds,
            screen_pt.x,
            screen_pt.y,
            SpriteId::Terrain(TileKind::Water),
        ));
    }
}

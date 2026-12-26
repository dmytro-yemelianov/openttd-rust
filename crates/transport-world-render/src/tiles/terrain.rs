use crate::bbox::{ParentSprite, SpriteBounds};
use crate::coords::remap_coords;
use crate::slope::get_tile_slope;
use transport_render::backend::SpriteId;
use transport_types::enum_::TileKind;
use transport_types::TileIndex;
use transport_world::map::Map;

/// Contextual Terrain Tile Dispatcher.
/// Matches OpenTTD `DrawTile_Clear` and `DrawTile_Trees` in `src/landscape.cpp`.
pub fn draw_tile_terrain(tile: TileIndex, map: &Map, out: &mut Vec<ParentSprite>) {
    let x = tile.x as i32;
    let y = tile.y as i32;
    let tile_record = match map.get(tile) {
        Some(t) => t,
        None => return,
    };

    let z_n = tile_record.base.height;
    // Query adjacent tiles for corner elevations matching OpenTTD GetTileSlopeZ:
    // West corner is at (x + 1, y)
    let z_w = map
        .get(TileIndex::new((tile.x + 1).min(map.size().width - 1), tile.y))
        .map(|t| t.base.height)
        .unwrap_or(z_n);
    // East corner is at (x, y + 1)
    let z_e = map
        .get(TileIndex::new(tile.x, (tile.y + 1).min(map.size().height - 1)))
        .map(|t| t.base.height)
        .unwrap_or(z_n);
    // South corner is at (x + 1, y + 1)
    let z_s = map
        .get(TileIndex::new(
            (tile.x + 1).min(map.size().width - 1),
            (tile.y + 1).min(map.size().height - 1),
        ))
        .map(|t| t.base.height)
        .unwrap_or(z_n);

    let (slope, min_z) = get_tile_slope(z_n, z_w, z_e, z_s);
    let center_x = x * 16 + 8;
    let center_y = y * 16 + 8;
    let center_z = min_z as i32 * 8;
    let screen_pt = remap_coords(center_x, center_y, center_z);
    let ground_bounds = SpriteBounds::from_extent(x * 16, y * 16, center_z, 16, 16, 4);

    let slope_offset = slope.sprite_offset();

    // 1. Emit Ground Sprite (matching OpenTTD SlopeToSpriteOffset)
    out.push(ParentSprite::new(
        ground_bounds,
        screen_pt.x,
        screen_pt.y,
        SpriteId::SlopeGrass(slope_offset as u8),
    ));

    // 2. If tile has trees, emit vertical tree sprite
    if tile_record.base.kind == TileKind::Trees {
        let tree_bounds = SpriteBounds::from_extent(x * 16 + 4, y * 16 + 4, center_z, 8, 8, 16);
        out.push(ParentSprite::new(
            tree_bounds,
            screen_pt.x,
            screen_pt.y,
            SpriteId::Terrain(TileKind::Trees),
        ));
    }
}

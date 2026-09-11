use crate::bbox::{ParentSprite, SpriteBounds};
use crate::coords::remap_coords;
use crate::slope::{get_tile_slope, Slope};
use transport_render::backend::SpriteId;
use transport_types::enum_::TileKind;
use transport_types::TileIndex;
use transport_world::map::Map;

/// Contextual Water Tile Dispatcher.
/// Matches OpenTTD `DrawTile_Water` & `DrawShoreTile` in `src/water_cmd.cpp`.
///
/// Evaluates corner elevations to determine slope. Flat water tiles emit
/// the water diamond, while sloped coastal tiles emit the corresponding
/// shore sprite matching OpenTTD `SPR_SHORE_BASE + tileh_to_shoresprite[tileh]`.
pub fn draw_tile_water(tile: TileIndex, map: &Map, out: &mut Vec<ParentSprite>) {
    let x = tile.x as i32;
    let y = tile.y as i32;
    let tile_record = match map.get(tile) {
        Some(t) => t,
        None => return,
    };

    let z_n = tile_record.base.height;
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
    let bounds = SpriteBounds::from_extent(x * 16, y * 16, center_z, 16, 16, 4);

    if slope.is_flat() {
        out.push(ParentSprite::new(
            bounds,
            screen_pt.x,
            screen_pt.y,
            SpriteId::Terrain(TileKind::Water),
        ));
    } else {
        // Map slope to shore sprite matching OpenTTD `SPR_SHORE_BASE + tileh_to_shoresprite`
        let sprite_id = match slope {
            Slope::E => SpriteId::SlopeShore(0),
            Slope::W => SpriteId::SlopeShore(1),
            Slope::S => SpriteId::SlopeShore(2),
            Slope::N => SpriteId::SlopeShore(3),
            Slope::SE => SpriteId::SlopeShore(4),
            Slope::NE => SpriteId::SlopeShore(5),
            Slope::SW => SpriteId::SlopeShore(6),
            Slope::NW => SpriteId::SlopeShore(7),
            _ => SpriteId::SlopeGrass(slope.sprite_offset() as u8),
        };

        out.push(ParentSprite::new(
            bounds,
            screen_pt.x,
            screen_pt.y,
            sprite_id,
        ));
    }
}

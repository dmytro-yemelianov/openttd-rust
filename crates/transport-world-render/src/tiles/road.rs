use crate::bbox::{ChildSprite, ParentSprite, SpriteBounds};
use crate::coords::remap_coords;
use crate::slope::get_tile_slope;
use transport_render::backend::SpriteId;
use transport_types::road::{RoadStopType, RoadTileInfo};
use transport_types::TileIndex;
use transport_world::map::Map;

/// Contextual Road Tile Dispatcher.
/// Matches OpenTTD road tile drawing pipeline with surface asphalt overlays and stop bays.
pub fn draw_tile_road(tile: TileIndex, map: &Map, out: &mut Vec<ParentSprite>) {
    let x = tile.x as i32;
    let y = tile.y as i32;
    let tile_record = match map.get(tile) {
        Some(t) => t,
        None => return,
    };

    let info = RoadTileInfo::decode(tile_record.extension.data);
    let z_n = tile_record.base.height;
    let z_w = map
        .get(TileIndex::new((tile.x + 1).min(map.size().width - 1), tile.y))
        .map(|t| t.base.height)
        .unwrap_or(z_n);
    let z_e = map
        .get(TileIndex::new(tile.x, (tile.y + 1).min(map.size().height - 1)))
        .map(|t| t.base.height)
        .unwrap_or(z_n);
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

    // 1. Base terrain ground sprite
    let mut parent = ParentSprite::new(
        ground_bounds,
        screen_pt.x,
        screen_pt.y,
        SpriteId::SlopeGrass(slope_offset as u8),
    );

    // 2. Child road asphalt and markings overlay
    if !info.road_bits.is_empty() {
        parent.children.push(ChildSprite::new(
            0,
            0,
            SpriteId::Road(info.road_bits),
        ));
    }

    // 3. Child road stop indicator overlay (if bus stop or truck bay present)
    if info.stop_type != RoadStopType::None {
        parent.children.push(ChildSprite::new(
            0,
            -2,
            SpriteId::RoadStop(info.stop_type),
        ));
    }

    out.push(parent);
}

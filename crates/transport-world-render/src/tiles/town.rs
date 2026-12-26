use crate::bbox::{ParentSprite, SpriteBounds};
use crate::coords::remap_coords;
use crate::foundation::{apply_foundation_to_slope, Foundation};
use crate::slope::get_tile_slope;
use transport_render::backend::SpriteId;
use transport_types::TileIndex;
use transport_world::map::Map;
use transport_world::town::BuildingKind;

/// Contextual Town Tile Dispatcher.
/// Matches OpenTTD `DrawTile_Town` in `src/town_cmd.cpp`.
///
/// If built on a slope, emits a leveling foundation sprite first,
/// then raises the building structure to sit level at the elevated plane.
pub fn draw_tile_town(
    tile: TileIndex,
    building_kind: BuildingKind,
    map: &Map,
    out: &mut Vec<ParentSprite>,
) {
    let x = tile.x as i32;
    let y = tile.y as i32;
    let tile_record = match map.get(tile) {
        Some(t) => t,
        None => return,
    };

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
    let base_z = min_z as i32 * 8;

    let slope_offset = slope.sprite_offset();

    // 1. Always emit the ground sprite beneath the building
    let ground_bounds = SpriteBounds::from_extent(x * 16, y * 16, base_z, 16, 16, 4);
    let screen_pt = remap_coords(center_x, center_y, base_z);
    out.push(ParentSprite::new(
        ground_bounds,
        screen_pt.x,
        screen_pt.y,
        SpriteId::SlopeGrass(slope_offset as u8),
    ));

    // 2. If on a slope, calculate foundation height leveling
    let (_final_slope, height_offset) = if !slope.is_flat() {
        apply_foundation_to_slope(Foundation::Leveled, slope)
    } else {
        (slope, 0)
    };

    // 2. Emit the Building Structure on top of the foundation
    let building_z = base_z + (height_offset as i32) * 8;
    let building_screen_pt = remap_coords(center_x, center_y, building_z);

    // 3D vertical height of building (dz = 32 units)
    let building_bounds = SpriteBounds::from_extent(x * 16, y * 16, building_z, 16, 16, 32);
    out.push(ParentSprite::new(
        building_bounds,
        building_screen_pt.x,
        building_screen_pt.y,
        SpriteId::Building(building_kind),
    ));
}

use crate::bbox::{ChildSprite, ParentSprite, SpriteBounds};
use crate::coords::remap_coords;
use crate::slope::get_tile_slope;
use transport_render::backend::SpriteId;
use transport_types::{
    BridgePiece, TileIndex, TunnelBridgePiece, TunnelBridgeTileInfo, TunnelPortal,
};
use transport_world::map::Map;

/// Contextual Bridge and Tunnel Tile Dispatcher.
/// Dispatches 3D isometric bounding boxes and layered sprites for elevated spans and tunnels.
pub fn draw_tile_bridge_tunnel(tile: TileIndex, map: &Map, out: &mut Vec<ParentSprite>) {
    let x = tile.x as i32;
    let y = tile.y as i32;
    let tile_record = match map.get(tile) {
        Some(t) => t,
        None => return,
    };

    let info = TunnelBridgeTileInfo::decode(tile_record.extension.data);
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

    let slope_offset = slope.sprite_offset();

    let ground_sprite = if z_n == 0 {
        SpriteId::WaterSurface
    } else {
        SpriteId::SlopeGrass(slope_offset as u8)
    };

    if !info.is_tunnel {
        // Elevated Bridge structure
        match info.piece {
            TunnelBridgePiece::Bridge(BridgePiece::Middle) => {
                // 1. Base terrain/water ground sprite
                let ground_bounds = SpriteBounds::from_extent(x * 16, y * 16, center_z, 16, 16, 4);
                let ground_parent =
                    ParentSprite::new(ground_bounds, screen_pt.x, screen_pt.y, ground_sprite);
                out.push(ground_parent);

                // 2. Elevated bridge deck parent sprite with 3D bounding box at elevation deck_z
                let deck_z = info.height as i32 * 8;
                let deck_pt = remap_coords(center_x, center_y, deck_z);
                let deck_bounds = SpriteBounds::from_extent(x * 16, y * 16, deck_z, 16, 16, 8);
                let deck_parent = ParentSprite::new(
                    deck_bounds,
                    deck_pt.x,
                    deck_pt.y,
                    SpriteId::BridgeMiddle(info.transport_mode, info.axis, info.bridge_type),
                );
                out.push(deck_parent);
            }
            TunnelBridgePiece::Bridge(BridgePiece::RampStart) => {
                let ramp_bounds =
                    SpriteBounds::from_extent(x * 16, y * 16, center_z, 16, 16, 12);
                let ramp_parent = ParentSprite::new(
                    ramp_bounds,
                    screen_pt.x,
                    screen_pt.y,
                    SpriteId::BridgeRamp(info.transport_mode, info.axis, true),
                );
                out.push(ramp_parent);
            }
            TunnelBridgePiece::Bridge(BridgePiece::RampEnd) => {
                let ramp_bounds =
                    SpriteBounds::from_extent(x * 16, y * 16, center_z, 16, 16, 12);
                let ramp_parent = ParentSprite::new(
                    ramp_bounds,
                    screen_pt.x,
                    screen_pt.y,
                    SpriteId::BridgeRamp(info.transport_mode, info.axis, false),
                );
                out.push(ramp_parent);
            }
            _ => {}
        }
    } else {
        // Subterranean Tunnel structure
        match info.piece {
            TunnelBridgePiece::Tunnel(TunnelPortal::Entrance) => {
                let portal_bounds =
                    SpriteBounds::from_extent(x * 16, y * 16, center_z, 16, 16, 16);
                let mut parent =
                    ParentSprite::new(portal_bounds, screen_pt.x, screen_pt.y, ground_sprite);
                parent.children.push(ChildSprite::new(
                    0,
                    0,
                    SpriteId::TunnelPortal(info.transport_mode, info.axis, true),
                ));
                out.push(parent);
            }
            TunnelBridgePiece::Tunnel(TunnelPortal::Exit) => {
                let portal_bounds =
                    SpriteBounds::from_extent(x * 16, y * 16, center_z, 16, 16, 16);
                let mut parent =
                    ParentSprite::new(portal_bounds, screen_pt.x, screen_pt.y, ground_sprite);
                parent.children.push(ChildSprite::new(
                    0,
                    0,
                    SpriteId::TunnelPortal(info.transport_mode, info.axis, false),
                ));
                out.push(parent);
            }
            _ => {
                // Intermediate subterranean tile: render surface mountain slope
                let ground_bounds = SpriteBounds::from_extent(x * 16, y * 16, center_z, 16, 16, 4);
                let parent =
                    ParentSprite::new(ground_bounds, screen_pt.x, screen_pt.y, ground_sprite);
                out.push(parent);
            }
        }
    }
}

use serde::{Deserialize, Serialize};
use transport_types::TileIndex;

use crate::backend::Vec2;

/// Geometric projection mode.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProjectionMode {
    /// Classical 2:1 dimetric isometric projection (OpenTTD / OpenRCT2 standard).
    Isometric,
    /// Top-down 2D orthographic projection.
    Orthographic,
}

/// 2D/Isometric camera managing viewport scrolling, zoom levels, and frustum culling.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Camera {
    pub projection: ProjectionMode,
    pub offset: Vec2,
    pub zoom: f32,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub tile_width: f32,
    pub tile_height: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self::new(800.0, 600.0, ProjectionMode::Isometric)
    }
}

impl Camera {
    pub fn new(viewport_width: f32, viewport_height: f32, projection: ProjectionMode) -> Self {
        Self {
            projection,
            offset: Vec2::ZERO,
            zoom: 1.0,
            viewport_width,
            viewport_height,
            tile_width: 64.0,
            tile_height: 32.0,
        }
    }

    /// Set camera zoom level clamped to safe visible bounds (0.25x to 4.0x).
    pub fn set_zoom(&mut self, zoom: f32) {
        self.zoom = zoom.clamp(0.25, 4.0);
    }

    /// Pan camera offset by screen delta.
    pub fn pan(&mut self, delta: Vec2) {
        self.offset.x += delta.x;
        self.offset.y += delta.y;
    }

    /// Transform a world tile coordinate, sub-tile offset, and terrain elevation into 2D screen coordinates.
    pub fn world_to_screen(&self, tile: TileIndex, sub_tile: (u8, u8), elevation: i16) -> Vec2 {
        let fx = tile.x as f32 + (sub_tile.0 as f32 / 16.0);
        let fy = tile.y as f32 + (sub_tile.1 as f32 / 16.0);
        let felev = elevation as f32;

        match self.projection {
            ProjectionMode::Isometric => {
                let half_w = (self.tile_width * self.zoom) / 2.0;
                let half_h = (self.tile_height * self.zoom) / 2.0;
                let elev_scale = 8.0 * self.zoom;

                let sx = (fy - fx) * half_w + self.offset.x + (self.viewport_width / 2.0);
                let sy = (fx + fy) * half_h - (felev * elev_scale) + self.offset.y;

                Vec2::new(sx, sy)
            }
            ProjectionMode::Orthographic => {
                let cell_w = self.tile_width * self.zoom;
                let cell_h = self.tile_height * self.zoom;

                let sx = fx * cell_w + self.offset.x;
                let sy = fy * cell_h + self.offset.y;

                Vec2::new(sx, sy)
            }
        }
    }

    /// Inverse projection: transform screen coordinates back into the ground-plane world TileIndex.
    pub fn screen_to_world(&self, screen: Vec2) -> Option<TileIndex> {
        match self.projection {
            ProjectionMode::Isometric => {
                let half_w = (self.tile_width * self.zoom) / 2.0;
                let half_h = (self.tile_height * self.zoom) / 2.0;

                if half_w <= 0.0 || half_h <= 0.0 {
                    return None;
                }

                let adj_x = screen.x - self.offset.x - (self.viewport_width / 2.0);
                let adj_y = screen.y - self.offset.y;

                let fx = (adj_y / half_h - adj_x / half_w) / 2.0;
                let fy = (adj_y / half_h + adj_x / half_w) / 2.0;

                if fx >= 0.0 && fy >= 0.0 && fx < u16::MAX as f32 && fy < u16::MAX as f32 {
                    Some(TileIndex::new(fx.floor() as u16, fy.floor() as u16))
                } else {
                    None
                }
            }
            ProjectionMode::Orthographic => {
                let cell_w = self.tile_width * self.zoom;
                let cell_h = self.tile_height * self.zoom;

                if cell_w <= 0.0 || cell_h <= 0.0 {
                    return None;
                }

                let fx = (screen.x - self.offset.x) / cell_w;
                let fy = (screen.y - self.offset.y) / cell_h;

                if fx >= 0.0 && fy >= 0.0 && fx < u16::MAX as f32 && fy < u16::MAX as f32 {
                    Some(TileIndex::new(fx.floor() as u16, fy.floor() as u16))
                } else {
                    None
                }
            }
        }
    }

    /// Compute visible tile bounding box for frustum culling.
    ///
    /// Returns `(min_tile, max_tile)` clamped to the map dimensions.
    pub fn visible_tile_bounds(&self, map_width: u16, map_height: u16) -> (TileIndex, TileIndex) {
        if map_width == 0 || map_height == 0 {
            return (TileIndex::new(0, 0), TileIndex::new(0, 0));
        }

        match self.projection {
            ProjectionMode::Isometric => {
                let half_w = (self.tile_width * self.zoom) / 2.0;
                let half_h = (self.tile_height * self.zoom) / 2.0;
                if half_w <= 0.0 || half_h <= 0.0 {
                    return (
                        TileIndex::new(0, 0),
                        TileIndex::new(map_width.saturating_sub(1), map_height.saturating_sub(1)),
                    );
                }

                // In OpenTTD 2:1 isometric projection:
                // sx = (fy - fx) * half_w + offset.x + viewport_width / 2.0
                // sy = (fx + fy) * half_h - felev * elev_scale + offset.y
                // Let D = fy - fx, S = fx + fy.
                let d_min = (-self.viewport_width / 2.0 - self.offset.x) / half_w;
                let d_max = (self.viewport_width / 2.0 - self.offset.x) / half_w;

                // Max possible elevation offset is ~15 * 8.0 = 120px
                let s_min = (-self.offset.y) / half_h;
                let s_max = (self.viewport_height - self.offset.y + 128.0) / half_h;

                // fx = (S - D) / 2.0, fy = (S + D) / 2.0
                let min_fx = ((s_min - d_max) / 2.0).floor() - 2.0;
                let max_fx = ((s_max - d_min) / 2.0).ceil() + 2.0;
                let min_fy = ((s_min + d_min) / 2.0).floor() - 2.0;
                let max_fy = ((s_max + d_max) / 2.0).ceil() + 2.0;

                let p_min_x = (min_fx.max(0.0) as u16).min(map_width.saturating_sub(1));
                let p_max_x = (max_fx.max(0.0) as u16).min(map_width.saturating_sub(1));
                let p_min_y = (min_fy.max(0.0) as u16).min(map_height.saturating_sub(1));
                let p_max_y = (max_fy.max(0.0) as u16).min(map_height.saturating_sub(1));

                (
                    TileIndex::new(p_min_x, p_min_y),
                    TileIndex::new(p_max_x.max(p_min_x), p_max_y.max(p_min_y)),
                )
            }
            ProjectionMode::Orthographic => {
                let cell_w = self.tile_width * self.zoom;
                let cell_h = self.tile_height * self.zoom;
                if cell_w <= 0.0 || cell_h <= 0.0 {
                    return (
                        TileIndex::new(0, 0),
                        TileIndex::new(map_width.saturating_sub(1), map_height.saturating_sub(1)),
                    );
                }

                let min_fx = ((-self.offset.x) / cell_w).floor() - 2.0;
                let max_fx = ((self.viewport_width - self.offset.x) / cell_w).ceil() + 2.0;
                let min_fy = ((-self.offset.y) / cell_h).floor() - 2.0;
                let max_fy = ((self.viewport_height - self.offset.y) / cell_h).ceil() + 2.0;

                let p_min_x = (min_fx.max(0.0) as u16).min(map_width.saturating_sub(1));
                let p_max_x = (max_fx.max(0.0) as u16).min(map_width.saturating_sub(1));
                let p_min_y = (min_fy.max(0.0) as u16).min(map_height.saturating_sub(1));
                let p_max_y = (max_fy.max(0.0) as u16).min(map_height.saturating_sub(1));

                (
                    TileIndex::new(p_min_x, p_min_y),
                    TileIndex::new(p_max_x.max(p_min_x), p_max_y.max(p_min_y)),
                )
            }
        }
    }
}

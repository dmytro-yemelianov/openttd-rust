use transport_sim::World;
use transport_types::TileIndex;

use crate::backend::{Color, RenderBackend, SpriteId};
use crate::camera::Camera;
use crate::depth::{calculate_isometric_depth, sort_render_items, RenderItem, RenderLayer};
use crate::interpolator::FrameInterpolator;

/// Scene graph builder that culls, depth-sorts, and dispatches renderable items.
#[derive(Debug, Default, Clone)]
pub struct SceneBuilder {
    pub items: Vec<RenderItem>,
}

impl SceneBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build a culled and depth-sorted scene graph from current world state and sub-tick interpolator.
    pub fn build(
        &mut self,
        world: &World,
        interpolator: &FrameInterpolator,
        camera: &Camera,
        alpha: f32,
    ) {
        self.items.clear();

        let map_size = world.map.size();
        let (min_tile, max_tile) = camera.visible_tile_bounds(map_size.width, map_size.height);

        // 1. Cull and collect visible terrain tiles and stations
        for y in min_tile.y..=max_tile.y {
            for x in min_tile.x..=max_tile.x {
                let tile_idx = TileIndex::new(x, y);
                let tile = match world.map.get(tile_idx) {
                    Some(t) => t,
                    None => continue,
                };

                let z_n = tile.base.height;
                // West corner is at (x + 1, y)
                let z_w = world.map
                    .get(TileIndex::new((x + 1).min(map_size.width - 1), y))
                    .map(|t| t.base.height)
                    .unwrap_or(z_n);
                // East corner is at (x, y + 1)
                let z_e = world.map
                    .get(TileIndex::new(x, (y + 1).min(map_size.height - 1)))
                    .map(|t| t.base.height)
                    .unwrap_or(z_n);
                // South corner is at (x + 1, y + 1)
                let z_s = world.map
                    .get(TileIndex::new(
                        (x + 1).min(map_size.width - 1),
                        (y + 1).min(map_size.height - 1),
                    ))
                    .map(|t| t.base.height)
                    .unwrap_or(z_n);

                let min_z = z_n.min(z_w).min(z_e).min(z_s);
                let max_z = z_n.max(z_w).max(z_e).max(z_s);

                let mut bits = 0u8;
                if z_w > min_z { bits |= 1; }
                if z_s > min_z { bits |= 2; }
                if z_e > min_z { bits |= 4; }
                if z_n > min_z { bits |= 8; }
                if max_z - min_z > 1 { bits |= 16; }

                let screen_pos = camera.world_to_screen(tile_idx, (8, 8), min_z);
                let depth = calculate_isometric_depth(x, y, min_z, RenderLayer::Ground);

                let ground_sprite = if tile.base.kind == transport_types::enum_::TileKind::Water {
                    if bits == 0 {
                        SpriteId::Terrain(transport_types::enum_::TileKind::Water)
                    } else {
                        // Sloped shore sprite matching OpenTTD SPR_SHORE_BASE
                        match bits & 0x0F {
                            4 => SpriteId::SlopeShore(0), // E
                            1 => SpriteId::SlopeShore(1), // W
                            2 => SpriteId::SlopeShore(2), // S
                            8 => SpriteId::SlopeShore(3), // N
                            6 => SpriteId::SlopeShore(4), // SE
                            12 => SpriteId::SlopeShore(5), // NE
                            3 => SpriteId::SlopeShore(6), // SW
                            9 => SpriteId::SlopeShore(7), // NW
                            _ => {
                                const SLOPE_MAP: [u8; 31] = [
                                    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0,
                                    0, 0, 0, 0, 0, 0, 0, 16, 0, 0, 0, 17, 0, 15, 18,
                                ];
                                let idx = (bits & 0x1F) as usize;
                                let offset = if idx < SLOPE_MAP.len() { SLOPE_MAP[idx] } else { 0 };
                                SpriteId::SlopeGrass(offset)
                            }
                        }
                    }
                } else {
                    const SLOPE_MAP: [u8; 31] = [
                        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0,
                        0, 0, 0, 0, 0, 0, 0, 16, 0, 0, 0, 17, 0, 15, 18,
                    ];
                    let idx = (bits & 0x1F) as usize;
                    let offset = if idx < SLOPE_MAP.len() { SLOPE_MAP[idx] } else { 0 };
                    SpriteId::SlopeGrass(offset)
                };

                self.items.push(RenderItem::new(
                    screen_pos,
                    ground_sprite,
                    depth,
                    Color::WHITE,
                ));

                // If this tile has trees, draw tree sprite on top of grass base
                if tile.base.kind == transport_types::enum_::TileKind::Trees {
                    let tree_depth = calculate_isometric_depth(x, y, tile.base.height, RenderLayer::Infrastructure);
                    self.items.push(RenderItem::new(
                        screen_pos,
                        SpriteId::Terrain(transport_types::enum_::TileKind::Trees),
                        tree_depth,
                        Color::WHITE,
                    ));
                }

                // If this tile is an airport, draw airport element on top of grass base
                if tile.base.kind == transport_types::enum_::TileKind::Airport {
                    if let Some(info) = world.map.get_airport_info(tile_idx) {
                        let ap_depth = calculate_isometric_depth(x, y, tile.base.height, RenderLayer::Infrastructure);
                        self.items.push(RenderItem::new(
                            screen_pos,
                            SpriteId::AirportTile(info.airport_type, info.element),
                            ap_depth,
                            Color::WHITE,
                        ));
                    }
                }

                // Rail track and signal overlay if this tile is a rail tile
                if tile.base.kind == transport_types::enum_::TileKind::Rail {
                    if let Some(info) = world.map.get_rail_info(tile_idx) {
                        let track_depth = calculate_isometric_depth(
                            x,
                            y,
                            tile.base.height,
                            RenderLayer::Infrastructure,
                        );
                        self.items.push(RenderItem::new(
                            screen_pos,
                            SpriteId::RailTrack(info.tracks),
                            track_depth,
                            Color::WHITE,
                        ));

                        if info.signal != transport_types::SignalType::None {
                            let sig_depth = track_depth + 0.1;
                            self.items.push(RenderItem::new(
                                screen_pos,
                                SpriteId::RailSignal(info.signal, info.signal_state),
                                sig_depth,
                                Color::WHITE,
                            ));
                        }
                    }
                }

                if tile.base.kind == transport_types::enum_::TileKind::Road {
                    if let Some(info) = world.map.get_road_info(tile_idx) {
                        let road_depth = calculate_isometric_depth(
                            x,
                            y,
                            tile.base.height,
                            RenderLayer::Infrastructure,
                        );
                        self.items.push(RenderItem::new(
                            screen_pos,
                            SpriteId::Road(info.road_bits),
                            road_depth,
                            Color::WHITE,
                        ));

                        if info.stop_type != transport_types::RoadStopType::None {
                            let stop_depth = road_depth + 0.1;
                            self.items.push(RenderItem::new(
                                screen_pos,
                                SpriteId::RoadStop(info.stop_type),
                                stop_depth,
                                Color::WHITE,
                            ));
                        }
                    }
                }

                // Station overlay if this tile belongs to a station
                if let Some(&station_id) = world.tile_to_station.get(&tile_idx) {
                    let st_depth =
                        calculate_isometric_depth(x, y, tile.base.height, RenderLayer::Station);
                    self.items.push(RenderItem::new(
                        screen_pos,
                        SpriteId::Station(station_id),
                        st_depth,
                        Color::WHITE,
                    ));
                }
            }
        }

        // 2. Visible buildings
        for bldg in world.buildings.values() {
            if bldg.tile.x >= min_tile.x
                && bldg.tile.x <= max_tile.x
                && bldg.tile.y >= min_tile.y
                && bldg.tile.y <= max_tile.y
            {
                let elev = world
                    .map
                    .get(bldg.tile)
                    .map(|t| t.base.height)
                    .unwrap_or(0);
                let screen_pos = camera.world_to_screen(bldg.tile, (8, 8), elev);
                let depth =
                    calculate_isometric_depth(bldg.tile.x, bldg.tile.y, elev, RenderLayer::Building);

                self.items.push(RenderItem::new(
                    screen_pos,
                    SpriteId::Building(bldg.kind),
                    depth,
                    Color::WHITE,
                ));
            }
        }

        // 3. Visible vehicles with sub-tick interpolated positions
        for (&vid, vehicle) in &world.vehicles {
            let ground_elev = world
                .map
                .get(vehicle.position)
                .map(|t| t.base.height)
                .unwrap_or(0);

            let elev = if vehicle.kind == transport_types::enum_::VehicleKind::Aircraft {
                let alt = world.aircraft.get(&vid).map(|a| a.altitude_z as i16).unwrap_or(0);
                ground_elev + alt
            } else {
                ground_elev
            };

            let (screen_pos, heading) = interpolator
                .interpolate_vehicle(vid, alpha, camera, elev)
                .unwrap_or_else(|| {
                    let pos = camera.world_to_screen(vehicle.position, (8, 8), elev);
                    (pos, crate::backend::Heading8::North)
                });

            let depth = calculate_isometric_depth(
                vehicle.position.x,
                vehicle.position.y,
                elev,
                RenderLayer::Vehicle,
            );

            let sprite_id = if let Some(ac) = world.aircraft.get(&vid) {
                SpriteId::Aircraft(ac.def.aircraft_type, heading)
            } else {
                SpriteId::Vehicle(vehicle.kind, heading)
            };

            self.items.push(RenderItem::new(
                screen_pos,
                sprite_id,
                depth,
                Color::WHITE,
            ));

            // Trailing wagons if this vehicle is a multi-unit train consist
            if let Some(consist) = world.train_consists.get(&vid) {
                for (w_idx, wagon) in consist.wagons.iter().enumerate() {
                    let w_elev = world
                        .map
                        .get(wagon.position)
                        .map(|t| t.base.height)
                        .unwrap_or(0);
                    let w_pos = camera.world_to_screen(wagon.position, (8, 8), w_elev);
                    let w_depth = calculate_isometric_depth(
                        wagon.position.x,
                        wagon.position.y,
                        w_elev,
                        RenderLayer::Vehicle,
                    ) - 0.01 * (w_idx as f32 + 1.0);

                    self.items.push(RenderItem::new(
                        w_pos,
                        SpriteId::Vehicle(transport_types::enum_::VehicleKind::Train, heading),
                        w_depth,
                        Color::rgba(200, 200, 210, 255),
                    ));
                }
            }
        }

        // 4. Stable sort all items back-to-front by depth (Painter's algorithm)
        sort_render_items(&mut self.items);
    }

    /// Dispatch the sorted scene graph to a pluggable render backend.
    pub fn render(&self, backend: &mut dyn RenderBackend, camera: &Camera, clear_color: Color) {
        backend.begin_frame(
            camera.viewport_width as u32,
            camera.viewport_height as u32,
            clear_color,
        );

        for item in &self.items {
            backend.draw_sprite(item.pos, item.sprite, item.depth, item.tint);
        }

        backend.end_frame();
    }
}

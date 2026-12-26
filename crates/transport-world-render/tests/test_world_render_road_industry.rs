use transport_render::backend::{Color, NullBackend, SpriteId};
use transport_render::software::SoftwareFramebuffer;
use transport_render::RenderBackend;
use transport_types::enum_::{IndustryType, TileKind};
use transport_types::road::{RoadBits, RoadStopType, RoadTileInfo, RoadType};
use transport_types::TileIndex;
use transport_world::industry::IndustryTileInfo;
use transport_world::map::{Map, MapSize, Tile, TileBase, TileExtension};
use transport_world_render::WorldRenderer;

#[test]
fn test_render_road_network_and_stops() {
    let mut map = Map::new(MapSize::new(16, 16));

    // 1. Setup grass tiles
    for y in 0..16 {
        for x in 0..16 {
            let tile = Tile {
                base: TileBase {
                    kind: TileKind::Grass,
                    owner: None,
                    height: 0,
                    water_height: 0,
                },
                extension: TileExtension { data: 0 },
            };
            map.set(TileIndex::new(x, y), tile).unwrap();
        }
    }

    // 2. Build Road tiles:
    // (4, 5): Bus Stop
    let bus_stop_info = RoadTileInfo {
        road_bits: RoadBits::X,
        road_type: RoadType::Standard,
        stop_type: RoadStopType::BusStop,
        station_id: Some(transport_types::StationID(1)),
    };
    map.set(
        TileIndex::new(4, 5),
        Tile {
            base: TileBase {
                kind: TileKind::Road,
                owner: None,
                height: 0,
                water_height: 0,
            },
            extension: TileExtension {
                data: bus_stop_info.encode(),
            },
        },
    )
    .unwrap();

    // (5, 5): Straight road X
    let road_x_info = RoadTileInfo {
        road_bits: RoadBits::X,
        road_type: RoadType::Standard,
        stop_type: RoadStopType::None,
        station_id: None,
    };
    map.set(
        TileIndex::new(5, 5),
        Tile {
            base: TileBase {
                kind: TileKind::Road,
                owner: None,
                height: 0,
                water_height: 0,
            },
            extension: TileExtension {
                data: road_x_info.encode(),
            },
        },
    )
    .unwrap();

    // (6, 5): Crossroads
    let crossroad_info = RoadTileInfo {
        road_bits: RoadBits::CROSSROADS,
        road_type: RoadType::Standard,
        stop_type: RoadStopType::None,
        station_id: None,
    };
    map.set(
        TileIndex::new(6, 5),
        Tile {
            base: TileBase {
                kind: TileKind::Road,
                owner: None,
                height: 0,
                water_height: 0,
            },
            extension: TileExtension {
                data: crossroad_info.encode(),
            },
        },
    )
    .unwrap();

    // (7, 5): Truck Bay
    let truck_bay_info = RoadTileInfo {
        road_bits: RoadBits::X,
        road_type: RoadType::Standard,
        stop_type: RoadStopType::TruckBay,
        station_id: Some(transport_types::StationID(2)),
    };
    map.set(
        TileIndex::new(7, 5),
        Tile {
            base: TileBase {
                kind: TileKind::Road,
                owner: None,
                height: 0,
                water_height: 0,
            },
            extension: TileExtension {
                data: truck_bay_info.encode(),
            },
        },
    )
    .unwrap();

    // Render map using NullBackend
    let renderer = WorldRenderer::new();
    let mut backend = NullBackend::new();
    renderer.render_map(&map, &mut backend, 0.0, 0.0);

    // Verify emitted sprites include Road and RoadStop variants
    let mut found_road_x = false;
    let mut found_crossroads = false;
    let mut found_bus_stop = false;
    let mut found_truck_bay = false;

    for cmd in &backend.commands {
        if let transport_render::backend::RenderCommand::DrawSprite { sprite, .. } = cmd {
            match sprite {
                SpriteId::Road(bits) if *bits == RoadBits::X => found_road_x = true,
                SpriteId::Road(bits) if *bits == RoadBits::CROSSROADS => found_crossroads = true,
                SpriteId::RoadStop(RoadStopType::BusStop) => found_bus_stop = true,
                SpriteId::RoadStop(RoadStopType::TruckBay) => found_truck_bay = true,
                _ => {}
            }
        }
    }

    assert!(found_road_x, "Must emit SpriteId::Road(RoadBits::X)");
    assert!(found_crossroads, "Must emit SpriteId::Road(RoadBits::CROSSROADS)");
    assert!(found_bus_stop, "Must emit SpriteId::RoadStop(BusStop)");
    assert!(found_truck_bay, "Must emit SpriteId::RoadStop(TruckBay)");
}

#[test]
fn test_render_industry_facilities() {
    let mut map = Map::new(MapSize::new(16, 16));

    // Setup base grass
    for y in 0..16 {
        for x in 0..16 {
            let tile = Tile {
                base: TileBase {
                    kind: TileKind::Grass,
                    owner: None,
                    height: 0,
                    water_height: 0,
                },
                extension: TileExtension { data: 0 },
            };
            map.set(TileIndex::new(x, y), tile).unwrap();
        }
    }

    // Place Coal Mine 2x2 footprint at (10..12, 10..12)
    for dx in 0..2 {
        for dy in 0..2 {
            let info = IndustryTileInfo::new(
                IndustryType::CoalMine,
                dx,
                dy,
                Some(transport_types::IndustryID(1)),
            );
            map.set(
                TileIndex::new(10 + dx as u16, 10 + dy as u16),
                Tile {
                    base: TileBase {
                        kind: TileKind::Industry,
                        owner: None,
                        height: 0,
                        water_height: 0,
                    },
                    extension: TileExtension {
                        data: info.encode(),
                    },
                },
            )
            .unwrap();
        }
    }

    // Place Power Plant 2x2 footprint at (10..12, 13..15)
    for dx in 0..2 {
        for dy in 0..2 {
            let info = IndustryTileInfo::new(
                IndustryType::PowerPlant,
                dx,
                dy,
                Some(transport_types::IndustryID(2)),
            );
            map.set(
                TileIndex::new(10 + dx as u16, 13 + dy as u16),
                Tile {
                    base: TileBase {
                        kind: TileKind::Industry,
                        owner: None,
                        height: 0,
                        water_height: 0,
                    },
                    extension: TileExtension {
                        data: info.encode(),
                    },
                },
            )
            .unwrap();
        }
    }

    // Render map using NullBackend
    let renderer = WorldRenderer::new();
    let mut backend = NullBackend::new();
    renderer.render_map(&map, &mut backend, 0.0, 0.0);

    let mut coal_mine_count = 0;
    let mut power_plant_count = 0;

    for cmd in &backend.commands {
        if let transport_render::backend::RenderCommand::DrawSprite { sprite, .. } = cmd {
            match sprite {
                SpriteId::Industry(IndustryType::CoalMine) => coal_mine_count += 1,
                SpriteId::Industry(IndustryType::PowerPlant) => power_plant_count += 1,
                _ => {}
            }
        }
    }

    assert_eq!(coal_mine_count, 4, "Must emit 4 CoalMine tiles for 2x2 footprint");
    assert_eq!(power_plant_count, 4, "Must emit 4 PowerPlant tiles for 2x2 footprint");
}

#[test]
fn test_render_software_framebuffer_scene() {
    let mut map = Map::new(MapSize::new(16, 16));

    // Fill with terrain, roads, and industries
    for y in 0..16 {
        for x in 0..16 {
            let tile = Tile {
                base: TileBase {
                    kind: TileKind::Grass,
                    owner: None,
                    height: if x >= 8 { 1 } else { 0 },
                    water_height: 0,
                },
                extension: TileExtension { data: 0 },
            };
            map.set(TileIndex::new(x, y), tile).unwrap();
        }
    }

    // Road at (4, 4)
    let road_info = RoadTileInfo {
        road_bits: RoadBits::CROSSROADS,
        road_type: RoadType::Standard,
        stop_type: RoadStopType::BusStop,
        station_id: Some(transport_types::StationID(1)),
    };
    map.set(
        TileIndex::new(4, 4),
        Tile {
            base: TileBase {
                kind: TileKind::Road,
                owner: None,
                height: 0,
                water_height: 0,
            },
            extension: TileExtension {
                data: road_info.encode(),
            },
        },
    )
    .unwrap();

    // Industry at (10, 10) on sloped hill
    let ind_info = IndustryTileInfo::new(
        IndustryType::Sawmill,
        0,
        0,
        Some(transport_types::IndustryID(3)),
    );
    map.set(
        TileIndex::new(10, 10),
        Tile {
            base: TileBase {
                kind: TileKind::Industry,
                owner: None,
                height: 1,
                water_height: 0,
            },
            extension: TileExtension {
                data: ind_info.encode(),
            },
        },
    )
    .unwrap();

    let mut fb = SoftwareFramebuffer::new(640, 480);
    fb.begin_frame(640, 480, Color::rgb(15, 20, 28));

    let renderer = WorldRenderer::new();
    renderer.render_map(&map, &mut fb, 320.0, 240.0);
    fb.end_frame();

    let bmp_bytes = fb.to_bmp();
    assert!(!bmp_bytes.is_empty());
    // BMP header signature "BM"
    assert_eq!(&bmp_bytes[0..2], b"BM");
}

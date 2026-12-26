use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::Path;

use transport_types::enum_::{TileKind, VehicleKind};
use transport_types::StationID;
use transport_world::town::BuildingKind;

use crate::backend::{Heading8, SpriteId};

/// Decoded in-memory RGBA bitmap with isometric anchoring origin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpriteBitmap {
    pub width: u32,
    pub height: u32,
    /// Offset from top-left of the bitmap to the anchor point on the ground plane.
    pub origin_x: i32,
    pub origin_y: i32,
    /// 0xAARRGGBB packed 32-bit pixel data.
    pub pixels: Vec<u32>,
}

impl SpriteBitmap {
    pub fn new(width: u32, height: u32, origin_x: i32, origin_y: i32, pixels: Vec<u32>) -> Self {
        assert_eq!(
            pixels.len(),
            (width * height) as usize,
            "Pixel count must match dimensions"
        );
        Self {
            width,
            height,
            origin_x,
            origin_y,
            pixels,
        }
    }

    /// Decode raw PNG bytes into a 32-bit RGBA `SpriteBitmap`.
    pub fn from_png_bytes(bytes: &[u8], origin: (i32, i32)) -> Result<Self, String> {
        let cursor = Cursor::new(bytes);
        let decoder = png::Decoder::new(cursor);
        let mut reader = decoder.read_info().map_err(|e| e.to_string())?;

        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;

        let width = info.width;
        let height = info.height;
        let mut pixels = Vec::with_capacity((width * height) as usize);

        match info.color_type {
            png::ColorType::Rgba => {
                for chunk in buf[..info.buffer_size()].chunks_exact(4) {
                    let r = chunk[0] as u32;
                    let g = chunk[1] as u32;
                    let b = chunk[2] as u32;
                    let a = chunk[3] as u32;
                    pixels.push((a << 24) | (r << 16) | (g << 8) | b);
                }
            }
            png::ColorType::Rgb => {
                for chunk in buf[..info.buffer_size()].chunks_exact(3) {
                    let r = chunk[0] as u32;
                    let g = chunk[1] as u32;
                    let b = chunk[2] as u32;
                    pixels.push((0xFF << 24) | (r << 16) | (g << 8) | b);
                }
            }
            _ => return Err(format!("Unsupported PNG color type: {:?}", info.color_type)),
        }

        Ok(Self::new(width, height, origin.0, origin.1, pixels))
    }
}

/// Curated sprites: path under the sprite directory, and the anchor point
/// (the tile's centre) in pixels from the bitmap's top-left.
pub const CURATED_SPRITES: [(&str, (i32, i32)); 35] = [
    ("tile_grass.png", (32, 16)),
    ("tile_water.png", (32, 16)),
    ("tile_shore.png", (32, 16)),
    // OpenGFX house template: 66x87, offset (-31, -56) from the tile's back
    // corner, which is 16 pixels above its centre.
    ("building_house.png", (31, 72)),
    ("building_office.png", (31, 72)),
    ("station_dock.png", (32, 16)),
    ("vehicle_ship.png", (32, 16)),
    ("tree.png", (24, 28)),
    ("slopes/slope_0.png", (32, 16)),
    ("slopes/slope_1.png", (32, 16)),
    ("slopes/slope_2.png", (32, 16)),
    ("slopes/slope_3.png", (32, 16)),
    ("slopes/slope_4.png", (32, 16)),
    ("slopes/slope_5.png", (32, 16)),
    ("slopes/slope_6.png", (32, 16)),
    ("slopes/slope_7.png", (32, 16)),
    ("slopes/slope_8.png", (32, 24)),
    ("slopes/slope_9.png", (32, 24)),
    ("slopes/slope_10.png", (32, 24)),
    ("slopes/slope_11.png", (32, 24)),
    ("slopes/slope_12.png", (32, 24)),
    ("slopes/slope_13.png", (32, 24)),
    ("slopes/slope_14.png", (32, 24)),
    ("slopes/slope_15.png", (32, 32)),
    ("slopes/slope_16.png", (32, 16)),
    ("slopes/slope_17.png", (32, 24)),
    ("slopes/slope_18.png", (32, 24)),
    ("shore/shore_0.png", (32, 16)),
    ("shore/shore_1.png", (32, 16)),
    ("shore/shore_2.png", (32, 16)),
    ("shore/shore_3.png", (32, 24)),
    ("shore/shore_4.png", (32, 16)),
    ("shore/shore_5.png", (32, 24)),
    ("shore/shore_6.png", (32, 16)),
    ("shore/shore_7.png", (32, 24)),
];

/// Everything a curated sprite is drawn for.
fn curated_sprite_ids(name: &str) -> Vec<SpriteId> {
    let numbered = |prefix: &str| -> Option<u8> {
        name.strip_prefix(prefix)?.strip_suffix(".png")?.parse().ok()
    };
    if let Some(i) = numbered("slopes/slope_") {
        return vec![SpriteId::SlopeGrass(i)];
    }
    if let Some(i) = numbered("shore/shore_") {
        return vec![SpriteId::SlopeShore(i)];
    }
    match name {
        "tile_grass.png" => vec![SpriteId::Terrain(TileKind::Grass)],
        "tile_water.png" => vec![SpriteId::Terrain(TileKind::Water), SpriteId::WaterSurface],
        "tile_shore.png" => vec![SpriteId::Terrain(TileKind::Clear)],
        "building_house.png" => vec![
            SpriteId::Building(BuildingKind::Residential),
            SpriteId::Terrain(TileKind::House),
        ],
        "building_office.png" => vec![
            SpriteId::Building(BuildingKind::Commercial),
            SpriteId::Building(BuildingKind::Industrial),
        ],
        "station_dock.png" => vec![
            SpriteId::Terrain(TileKind::Station),
            SpriteId::Station(StationID(1)),
        ],
        "vehicle_ship.png" => [
            Heading8::North,
            Heading8::NorthEast,
            Heading8::East,
            Heading8::SouthEast,
            Heading8::South,
            Heading8::SouthWest,
            Heading8::West,
            Heading8::NorthWest,
        ]
        .map(|heading| SpriteId::Vehicle(VehicleKind::Ship, heading))
        .to_vec(),
        "tree.png" => vec![SpriteId::Terrain(TileKind::Trees)],
        _ => Vec::new(),
    }
}

/// Central registry caching decoded open assets and procedural fallbacks.
#[derive(Debug, Clone, Default)]
pub struct SpriteAtlas {
    sprites: HashMap<SpriteId, SpriteBitmap>,
}

impl SpriteAtlas {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register or replace a sprite bitmap for a given ID.
    pub fn register(&mut self, id: SpriteId, bitmap: SpriteBitmap) {
        self.sprites.insert(id, bitmap);
    }

    /// Query a sprite by its identifier.
    pub fn get(&self, id: &SpriteId) -> Option<&SpriteBitmap> {
        self.sprites.get(id)
    }

    /// Construct an atlas pre-populated with procedural isometric fallbacks.
    pub fn with_builtin_fallback() -> Self {
        let mut atlas = Self::new();

        // 64x32 Grass Diamond fallback
        let grass = Self::create_diamond_bitmap(64, 32, (32, 16), 0xFF2E8B2E);
        atlas.register(SpriteId::Terrain(TileKind::Grass), grass.clone());

        // 64x32 Water Diamond fallback
        let water = Self::create_diamond_bitmap(64, 32, (32, 16), 0xFF1E6BA8);
        atlas.register(SpriteId::Terrain(TileKind::Water), water.clone());
        atlas.register(SpriteId::WaterSurface, water);

        // 64x32 Shore/Clear Diamond fallback
        let clear = Self::create_diamond_bitmap(64, 32, (32, 16), 0xFFE2C9A5);
        atlas.register(SpriteId::Terrain(TileKind::Clear), clear.clone());

        for i in 0..19 {
            atlas.register(SpriteId::SlopeGrass(i), grass.clone());
        }
        for i in 0..8 {
            atlas.register(SpriteId::SlopeShore(i), clear.clone());
        }

        // 64x64 House fallback
        let mut house_pixels = vec![0u32; 64 * 64];
        // Ground footprint
        for dy in -8i32..=8i32 {
            let hw: i32 = (24i32 * (8i32 - dy.abs())) / 8i32;
            for dx in -hw..=hw {
                let px = 32 + dx;
                let py = 48 + dy;
                if (0..64).contains(&px) && (0..64).contains(&py) {
                    house_pixels[(py * 64 + px) as usize] = 0xFFD4A373;
                }
            }
        }
        // Vertical building wall & roof
        for dy in 0i32..24i32 {
            for dx in -16i32..=16i32 {
                let px = 32 + dx;
                let py = 48 - dy;
                if (0..64).contains(&px) && (0..64).contains(&py) {
                    let col = if dy > 16 { 0xFFB22222 } else { 0xFFFAEDCD };
                    house_pixels[(py * 64 + px) as usize] = col;
                }
            }
        }
        let house_bitmap = SpriteBitmap::new(64, 64, 32, 48, house_pixels);
        atlas.register(
            SpriteId::Building(BuildingKind::Residential),
            house_bitmap.clone(),
        );
        atlas.register(SpriteId::Terrain(TileKind::House), house_bitmap);

        // 64x32 Dock fallback
        let dock = Self::create_diamond_bitmap(64, 32, (32, 16), 0xFFD97706);
        atlas.register(SpriteId::Terrain(TileKind::Station), dock.clone());
        atlas.register(SpriteId::Station(StationID(1)), dock);

        // 64x32 Ship fallback
        let mut ship_pixels = vec![0u32; 64 * 32];
        for dy in -4i32..=4i32 {
            let hw: i32 = (16i32 * (4i32 - dy.abs())) / 4i32;
            for dx in -hw..=hw {
                let px = 32 + dx;
                let py = 16 + dy;
                if (0..64).contains(&px) && (0..32).contains(&py) {
                    ship_pixels[(py * 64 + px) as usize] = 0xFFF1F5F9;
                }
            }
        }
        let ship_bitmap = SpriteBitmap::new(64, 32, 32, 16, ship_pixels);
        for heading in [
            Heading8::North,
            Heading8::NorthEast,
            Heading8::East,
            Heading8::SouthEast,
            Heading8::South,
            Heading8::SouthWest,
            Heading8::West,
            Heading8::NorthWest,
        ] {
            atlas.register(
                SpriteId::Vehicle(VehicleKind::Ship, heading),
                ship_bitmap.clone(),
            );
        }

        // Tree fallback
        let mut tree_pixels = vec![0u32; 48 * 48];
        for dy in -12i32..=12i32 {
            let hw: i32 = (12i32 * (12i32 - dy.abs())) / 12i32;
            for dx in -hw..=hw {
                let px = 24 + dx;
                let py = 24 + dy;
                if (0..48).contains(&px) && (0..48).contains(&py) {
                    tree_pixels[(py * 48 + px) as usize] = 0xFF15803D;
                }
            }
        }
        atlas.register(
            SpriteId::Terrain(TileKind::Trees),
            SpriteBitmap::new(48, 48, 24, 36, tree_pixels),
        );

        atlas
    }

    /// Load curated OpenGFX PNG assets from a directory if present on disk.
    pub fn load_curated_assets(&mut self, base_dir: &Path) -> Result<usize, String> {
        let mut loaded = 0;
        for (name, _) in CURATED_SPRITES {
            let path = base_dir.join(name);
            if path.exists() {
                let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                self.load_curated_sprite(name, &bytes)?;
                loaded += 1;
            }
        }
        Ok(loaded)
    }

    /// Register one curated sprite from its PNG bytes. `name` is its path in
    /// [`CURATED_SPRITES`]; the browser has no disk to load them from.
    pub fn load_curated_sprite(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let (_, origin) = CURATED_SPRITES
            .iter()
            .find(|(known, _)| *known == name)
            .ok_or_else(|| format!("unknown sprite: {name}"))?;
        let bitmap = SpriteBitmap::from_png_bytes(bytes, *origin)?;
        for id in curated_sprite_ids(name) {
            self.register(id, bitmap.clone());
        }
        Ok(())
    }

    fn create_diamond_bitmap(w: u32, h: u32, origin: (i32, i32), argb: u32) -> SpriteBitmap {
        let mut pixels = vec![0u32; (w * h) as usize];
        let half_w = (w / 2) as i32;
        let half_h = (h / 2) as i32;

        for dy in -half_h..=half_h {
            let width_at_y = (half_w * (half_h - dy.abs())) / half_h;
            for dx in -width_at_y..=width_at_y {
                let px = origin.0 + dx;
                let py = origin.1 + dy;
                if px >= 0 && px < w as i32 && py >= 0 && py < h as i32 {
                    pixels[(py as usize * w as usize) + px as usize] = argb;
                }
            }
        }

        SpriteBitmap::new(w, h, origin.0, origin.1, pixels)
    }
}

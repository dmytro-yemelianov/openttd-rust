use crate::atlas::SpriteAtlas;
use crate::backend::{Color, RenderBackend, ScreenRect, SpriteId, Vec2};

/// Pure in-memory software rasterizer implementing `RenderBackend`.
/// Allows headless rendering and snapshot generation directly to raw pixel buffers, PPM or BMP images.
#[derive(Debug, Clone)]
pub struct SoftwareFramebuffer {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u32>, // 0xAARRGGBB format
    pub atlas: SpriteAtlas,
}

impl SoftwareFramebuffer {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            pixels: vec![0xFF000000; (width * height) as usize],
            atlas: SpriteAtlas::with_builtin_fallback(),
        }
    }

    /// Set a pixel with bounds checking and alpha blending directly on a buffer.
    #[inline]
    pub fn blend_pixel(pixels: &mut [u32], width: u32, height: u32, x: i32, y: i32, color: Color) {
        if x < 0 || y < 0 || x >= width as i32 || y >= height as i32 {
            return;
        }
        let idx = (y as usize) * (width as usize) + (x as usize);
        if color.a == 255 {
            pixels[idx] = ((color.a as u32) << 24)
                | ((color.r as u32) << 16)
                | ((color.g as u32) << 8)
                | (color.b as u32);
        } else if color.a > 0 {
            // Alpha blend over existing pixel
            let prev = pixels[idx];
            let pr = (prev >> 16) & 0xFF;
            let pg = (prev >> 8) & 0xFF;
            let pb = prev & 0xFF;

            let alpha = color.a as u32;
            let inv_a = 255 - alpha;

            let r = (color.r as u32 * alpha + pr * inv_a) / 255;
            let g = (color.g as u32 * alpha + pg * inv_a) / 255;
            let b = (color.b as u32 * alpha + pb * inv_a) / 255;

            pixels[idx] = (0xFF << 24) | (r << 16) | (g << 8) | b;
        }
    }

    /// Set a pixel at (x, y) with bounds checking and alpha blending.
    #[inline]
    pub fn set_pixel(&mut self, x: i32, y: i32, color: Color) {
        Self::blend_pixel(&mut self.pixels, self.width, self.height, x, y, color);
    }

    /// Draw a filled 2:1 isometric diamond representing a terrain tile.
    pub fn draw_isometric_diamond(&mut self, center_x: i32, center_y: i32, half_w: i32, half_h: i32, color: Color) {
        for dy in -half_h..=half_h {
            let width_at_y = (half_w * (half_h - dy.abs())) / half_h;
            for dx in -width_at_y..=width_at_y {
                self.set_pixel(center_x + dx, center_y + dy, color);
            }
        }
    }

    /// Export the framebuffer as an uncompressed 24-bit BMP image file.
    pub fn to_bmp(&self) -> Vec<u8> {
        let row_padding = (4 - ((self.width * 3) % 4)) % 4;
        let image_size = (self.width * 3 + row_padding) * self.height;
        let file_size = 54 + image_size;

        let mut bmp = Vec::with_capacity(file_size as usize);

        // --- BMP Header (14 bytes) ---
        bmp.extend_from_slice(b"BM");
        bmp.extend_from_slice(&file_size.to_le_bytes());
        bmp.extend_from_slice(&[0, 0, 0, 0]); // Reserved
        bmp.extend_from_slice(&54u32.to_le_bytes()); // Pixel array offset

        // --- DIB Header: BITMAPINFOHEADER (40 bytes) ---
        bmp.extend_from_slice(&40u32.to_le_bytes()); // Header size
        bmp.extend_from_slice(&(self.width as i32).to_le_bytes());
        bmp.extend_from_slice(&(self.height as i32).to_le_bytes()); // Bottom-up
        bmp.extend_from_slice(&1u16.to_le_bytes()); // Color planes
        bmp.extend_from_slice(&24u16.to_le_bytes()); // 24-bit RGB
        bmp.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB (uncompressed)
        bmp.extend_from_slice(&image_size.to_le_bytes());
        bmp.extend_from_slice(&2835u32.to_le_bytes()); // 72 DPI X
        bmp.extend_from_slice(&2835u32.to_le_bytes()); // 72 DPI Y
        bmp.extend_from_slice(&0u32.to_le_bytes()); // Total colors
        bmp.extend_from_slice(&0u32.to_le_bytes()); // Important colors

        // --- Pixel Data (Bottom-to-Top in standard BMP) ---
        for y in (0..self.height).rev() {
            for x in 0..self.width {
                let pixel = self.pixels[(y * self.width + x) as usize];
                let b = (pixel & 0xFF) as u8;
                let g = ((pixel >> 8) & 0xFF) as u8;
                let r = ((pixel >> 16) & 0xFF) as u8;
                bmp.push(b);
                bmp.push(g);
                bmp.push(r);
            }
            bmp.resize(bmp.len() + row_padding as usize, 0);
        }

        bmp
    }

    /// Export the framebuffer as a binary Portable Pixmap (PPM P6) byte array.
    pub fn to_ppm(&self) -> Vec<u8> {
        let header = format!("P6\n{} {}\n255\n", self.width, self.height);
        let mut out = Vec::with_capacity(header.len() + (self.width * self.height * 3) as usize);
        out.extend_from_slice(header.as_bytes());

        for pixel in &self.pixels {
            let r = ((pixel >> 16) & 0xFF) as u8;
            let g = ((pixel >> 8) & 0xFF) as u8;
            let b = (pixel & 0xFF) as u8;
            out.push(r);
            out.push(g);
            out.push(b);
        }

        out
    }

    /// Export the framebuffer as an encoded PNG byte array.
    pub fn to_png(&self) -> Result<Vec<u8>, String> {
        let mut buf = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut buf, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().map_err(|e| e.to_string())?;

            let mut rgba = Vec::with_capacity((self.width * self.height * 4) as usize);
            for pixel in &self.pixels {
                let a = ((pixel >> 24) & 0xFF) as u8;
                let r = ((pixel >> 16) & 0xFF) as u8;
                let g = ((pixel >> 8) & 0xFF) as u8;
                let b = (pixel & 0xFF) as u8;
                rgba.push(r);
                rgba.push(g);
                rgba.push(b);
                rgba.push(a);
            }
            writer.write_image_data(&rgba).map_err(|e| e.to_string())?;
        }
        Ok(buf)
    }
}

impl RenderBackend for SoftwareFramebuffer {
    fn begin_frame(&mut self, width: u32, height: u32, clear_color: Color) {
        if self.width != width || self.height != height {
            self.width = width;
            self.height = height;
            self.pixels.resize((width * height) as usize, 0);
        }

        let clear_val = ((clear_color.a as u32) << 24)
            | ((clear_color.r as u32) << 16)
            | ((clear_color.g as u32) << 8)
            | (clear_color.b as u32);
        self.pixels.fill(clear_val);
    }

    fn draw_sprite(&mut self, pos: Vec2, sprite: SpriteId, _depth: f32, tint: Color) {
        // 1. Check if sprite exists in atlas
        if let Some(bitmap) = self.atlas.get(&sprite) {
            let start_x = pos.x as i32 - bitmap.origin_x;
            let start_y = pos.y as i32 - bitmap.origin_y;
            let w = self.width;
            let h = self.height;

            for sy in 0..bitmap.height as i32 {
                for sx in 0..bitmap.width as i32 {
                    let pixel = bitmap.pixels[(sy as usize * bitmap.width as usize) + sx as usize];
                    let a = ((pixel >> 24) & 0xFF) as u8;
                    if a > 0 {
                        let r = ((pixel >> 16) & 0xFF) as u8;
                        let g = ((pixel >> 8) & 0xFF) as u8;
                        let b = (pixel & 0xFF) as u8;
                        Self::blend_pixel(
                            &mut self.pixels,
                            w,
                            h,
                            start_x + sx,
                            start_y + sy,
                            Color::rgba(r, g, b, a),
                        );
                    }
                }
            }
            return;
        }

        // 2. Procedural fallback
        let cx = pos.x as i32;
        let cy = pos.y as i32;

        match sprite {
            SpriteId::Terrain(kind) => {
                let col = match kind {
                    transport_types::enum_::TileKind::Water => Color::rgba(40, 120, 220, 255),
                    transport_types::enum_::TileKind::Grass => Color::rgba(50, 180, 50, 255),
                    transport_types::enum_::TileKind::Clear => Color::rgba(160, 140, 90, 255),
                    transport_types::enum_::TileKind::House => Color::rgba(220, 180, 50, 255),
                    transport_types::enum_::TileKind::Station => Color::rgba(230, 120, 30, 255),
                    transport_types::enum_::TileKind::Trees => Color::rgba(20, 100, 30, 255),
                    _ => Color::rgba(128, 128, 128, 255),
                };
                self.draw_isometric_diamond(cx, cy, 16, 8, col);
            }
            SpriteId::SlopeGrass(_) => {
                self.draw_isometric_diamond(cx, cy, 16, 8, Color::rgba(50, 180, 50, 255));
            }
            SpriteId::SlopeShore(_) => {
                self.draw_isometric_diamond(cx, cy, 16, 8, Color::rgba(160, 140, 90, 255));
            }
            SpriteId::Building(_) => {
                self.draw_isometric_diamond(cx, cy, 12, 6, Color::rgba(200, 160, 80, 255));
                for dy in 0..12 {
                    self.set_pixel(cx - 10, cy - dy, Color::rgba(140, 100, 40, 255));
                    self.set_pixel(cx + 10, cy - dy, Color::rgba(180, 130, 60, 255));
                }
            }
            SpriteId::Vehicle(kind, _) => {
                match kind {
                    transport_types::enum_::VehicleKind::Train => {
                        let is_coach = tint.r != 255 || tint.g != 255 || tint.b != 255;
                        let body_col = if is_coach {
                            Color::rgba(40, 95, 175, 255) // British Rail / passenger blue
                        } else {
                            Color::rgba(215, 35, 30, 255) // Vibrant diesel red locomotive
                        };
                        let roof_col = Color::rgba(65, 70, 80, 255);
                        let window_col = Color::rgba(225, 240, 255, 255);
                        let wheel_col = Color::rgba(25, 25, 30, 255);

                        // Train car along 2:1 Track X diagonal (dx = -2, dy = 1)
                        for d in -8i32..=8i32 {
                            let tx = cx - d * 2;
                            let ty = cy + d;
                            // Wheels / bogies undercarriage
                            self.set_pixel(tx, ty - 1, wheel_col);
                            self.set_pixel(tx - 1, ty - 1, wheel_col);

                            // Body side
                            for h in 2..=5 {
                                self.set_pixel(tx, ty - h, body_col);
                                self.set_pixel(tx - 1, ty - h, body_col);
                            }
                            // Windows
                            if d.abs() < 7 && d % 2 == 0 {
                                self.set_pixel(tx, ty - 4, window_col);
                                self.set_pixel(tx - 1, ty - 4, window_col);
                            }
                            // Roof
                            self.set_pixel(tx + 1, ty - 6, roof_col);
                            self.set_pixel(tx, ty - 6, roof_col);
                            self.set_pixel(tx - 1, ty - 6, roof_col);
                        }

                        // Headlight on locomotive front (d = 8)
                        if !is_coach {
                            self.set_pixel(cx - 17, cy + 5, Color::rgba(255, 255, 180, 255));
                            self.set_pixel(cx - 18, cy + 6, Color::rgba(255, 255, 210, 220));
                            self.set_pixel(cx - 19, cy + 6, Color::rgba(255, 255, 230, 160));
                        }
                    }
                    transport_types::enum_::VehicleKind::RoadVehicle => {
                        // Transit bus along Road Y (dx = 2, dy = 1)
                        let bus_body = Color::rgba(245, 155, 20, 255); // Amber transit
                        let bus_roof = Color::rgba(240, 240, 245, 255);
                        let glass = Color::rgba(180, 225, 255, 255);
                        let tires = Color::rgba(20, 20, 25, 255);

                        for d in -6i32..=6i32 {
                            let bx = cx + d * 2;
                            let by = cy + d;
                            // Tires
                            if d == -4 || d == 4 {
                                self.set_pixel(bx - 1, by, tires);
                                self.set_pixel(bx + 1, by, tires);
                            }
                            // Body
                            for w in -1..=1 {
                                self.set_pixel(bx + w, by - 2, bus_body);
                                self.set_pixel(bx + w, by - 3, bus_body);
                                self.set_pixel(bx + w, by - 4, if d.abs() < 5 { glass } else { bus_body });
                                self.set_pixel(bx + w, by - 5, bus_roof);
                            }
                        }
                    }
                    transport_types::enum_::VehicleKind::Ship => {
                        let hull = Color::rgba(245, 245, 250, 255);
                        let deck = Color::rgba(50, 110, 180, 255);
                        let cabin = Color::rgba(230, 235, 240, 255);
                        for d in -8i32..=8i32 {
                            let width = (8 - d.abs()) / 2 + 1;
                            for w in -width..=width {
                                self.set_pixel(cx + w, cy + d / 2, hull);
                                self.set_pixel(cx + w, cy + d / 2 - 1, deck);
                            }
                        }
                        for dy in 2..=5 {
                            for dx in -2..=2 {
                                self.set_pixel(cx + dx, cy - dy, cabin);
                            }
                        }
                    }
                    _ => {
                        for dy in -3..=3 {
                            for dx in -3..=3 {
                                self.set_pixel(cx + dx, cy + dy, tint);
                            }
                        }
                    }
                }
            }
            SpriteId::RailTrack(bits) => {
                let sleeper_col = Color::rgba(65, 42, 25, 255);
                let rail_col = Color::rgba(225, 225, 235, 255);
                let rail_shadow = Color::rgba(45, 45, 50, 255);

                if bits.contains(transport_types::Track::X) {
                    // Track X along X-axis (dx = -2*d, dy = d)
                    // Ballast gravel strip
                    for d in -14..=14 {
                        let rx = cx - d * 2;
                        let ry = cy + d;
                        self.set_pixel(rx - 3, ry, Color::rgba(110, 105, 100, 180));
                        self.set_pixel(rx - 1, ry, Color::rgba(125, 120, 115, 220));
                        self.set_pixel(rx, ry, Color::rgba(130, 125, 120, 220));
                        self.set_pixel(rx + 1, ry, Color::rgba(125, 120, 115, 220));
                        self.set_pixel(rx + 3, ry, Color::rgba(110, 105, 100, 180));
                    }
                    // Wooden sleepers
                    for d in -12..=12 {
                        if d % 3 == 0 {
                            let sx = cx - d * 2;
                            let sy = cy + d;
                            self.set_pixel(sx - 3, sy - 1, sleeper_col);
                            self.set_pixel(sx - 2, sy - 1, sleeper_col);
                            self.set_pixel(sx - 1, sy, sleeper_col);
                            self.set_pixel(sx, sy, sleeper_col);
                            self.set_pixel(sx + 1, sy, sleeper_col);
                            self.set_pixel(sx + 2, sy + 1, sleeper_col);
                            self.set_pixel(sx + 3, sy + 1, sleeper_col);
                        }
                    }
                    // Two parallel steel rails
                    for d in -14..=14 {
                        let rx = cx - d * 2;
                        let ry = cy + d;
                        self.set_pixel(rx + 2, ry - 1, rail_col);
                        self.set_pixel(rx + 2, ry, rail_shadow);
                        self.set_pixel(rx - 2, ry + 1, rail_col);
                        self.set_pixel(rx - 2, ry + 2, rail_shadow);
                    }
                }
                if bits.contains(transport_types::Track::Y) {
                    // Track Y along Y-axis (dx = 2*d, dy = d)
                    // Ballast gravel strip
                    for d in -14..=14 {
                        let rx = cx + d * 2;
                        let ry = cy + d;
                        self.set_pixel(rx - 3, ry, Color::rgba(110, 105, 100, 180));
                        self.set_pixel(rx - 1, ry, Color::rgba(125, 120, 115, 220));
                        self.set_pixel(rx, ry, Color::rgba(130, 125, 120, 220));
                        self.set_pixel(rx + 1, ry, Color::rgba(125, 120, 115, 220));
                        self.set_pixel(rx + 3, ry, Color::rgba(110, 105, 100, 180));
                    }
                    // Wooden sleepers
                    for d in -12..=12 {
                        if d % 3 == 0 {
                            let sx = cx + d * 2;
                            let sy = cy + d;
                            self.set_pixel(sx - 3, sy + 1, sleeper_col);
                            self.set_pixel(sx - 2, sy + 1, sleeper_col);
                            self.set_pixel(sx - 1, sy, sleeper_col);
                            self.set_pixel(sx, sy, sleeper_col);
                            self.set_pixel(sx + 1, sy, sleeper_col);
                            self.set_pixel(sx + 2, sy - 1, sleeper_col);
                            self.set_pixel(sx + 3, sy - 1, sleeper_col);
                        }
                    }
                    // Two parallel steel rails
                    for d in -14..=14 {
                        let rx = cx + d * 2;
                        let ry = cy + d;
                        self.set_pixel(rx - 2, ry - 1, rail_col);
                        self.set_pixel(rx - 2, ry, rail_shadow);
                        self.set_pixel(rx + 2, ry + 1, rail_col);
                        self.set_pixel(rx + 2, ry + 2, rail_shadow);
                    }
                }
                if bits.contains(transport_types::Track::Upper) {
                    for d in -6i32..=6i32 {
                        let py = cy - 4 + (d.abs() / 2);
                        self.set_pixel(cx + d, py, rail_col);
                    }
                }
                if bits.contains(transport_types::Track::Lower) {
                    for d in -6i32..=6i32 {
                        let py = cy + 4 - (d.abs() / 2);
                        self.set_pixel(cx + d, py, rail_col);
                    }
                }
                if bits.contains(transport_types::Track::Left) {
                    for d in -4i32..=4i32 {
                        let px = cx - 8 + d.abs() * 2;
                        self.set_pixel(px, cy + d, rail_col);
                    }
                }
                if bits.contains(transport_types::Track::Right) {
                    for d in -4i32..=4i32 {
                        let px = cx + 8 - d.abs() * 2;
                        self.set_pixel(px, cy + d, rail_col);
                    }
                }
            }
            SpriteId::RailSignal(_, state) => {
                let sig_col = match state {
                    transport_types::SignalState::Green => Color::rgba(40, 240, 40, 255),
                    transport_types::SignalState::Red => Color::rgba(240, 40, 40, 255),
                };
                for dy in -5..=-2 {
                    self.set_pixel(cx, cy + dy, Color::rgba(50, 50, 50, 255));
                }
                self.set_pixel(cx, cy - 6, sig_col);
            }
            SpriteId::Road(bits) => {
                // Dark asphalt surface
                self.draw_isometric_diamond(cx, cy, 16, 8, Color::rgba(45, 45, 50, 255));
                // Center road markings: dashed lines
                if bits.contains_border(transport_types::RoadBorder::NorthWest)
                    || bits.contains_border(transport_types::RoadBorder::SouthEast)
                {
                    for d in -6..=6 {
                        if d % 3 != 0 {
                            self.set_pixel(cx + d * 2, cy + d, Color::rgba(240, 240, 240, 255));
                        }
                    }
                }
                if bits.contains_border(transport_types::RoadBorder::NorthEast)
                    || bits.contains_border(transport_types::RoadBorder::SouthWest)
                {
                    for d in -6..=6 {
                        if d % 3 != 0 {
                            self.set_pixel(cx - d * 2, cy + d, Color::rgba(240, 240, 240, 255));
                        }
                    }
                }
            }
            SpriteId::RoadStop(stop_type) => {
                let bay_col = match stop_type {
                    transport_types::RoadStopType::BusStop => Color::rgba(50, 150, 240, 255),
                    transport_types::RoadStopType::TruckBay => Color::rgba(240, 160, 40, 255),
                    _ => Color::rgba(180, 180, 180, 255),
                };
                for dy in -2..=2 {
                    for dx in -2..=2 {
                        self.set_pixel(cx + dx, cy + dy - 4, bay_col);
                    }
                }
            }
            SpriteId::Industry(ind_type) => {
                match ind_type {
                    transport_types::enum_::IndustryType::CoalMine => {
                        // Dark charcoal foundation + hoist tower frame
                        self.draw_isometric_diamond(cx, cy, 14, 7, Color::rgba(40, 44, 52, 255));
                        for dy in 0..14 {
                            self.set_pixel(cx - 4, cy - dy, Color::rgba(80, 80, 90, 255));
                            self.set_pixel(cx + 4, cy - dy, Color::rgba(100, 100, 110, 255));
                        }
                        self.set_pixel(cx, cy - 15, Color::rgba(220, 50, 50, 255)); // Warning beacon
                    }
                    transport_types::enum_::IndustryType::PowerPlant => {
                        // Concrete cooling tower + generator turbine hall
                        self.draw_isometric_diamond(cx, cy, 14, 7, Color::rgba(200, 205, 215, 255));
                        for dy in 0..16 {
                            let width = (dy / 3).max(1);
                            for dx in -width..=width {
                                self.set_pixel(cx + dx, cy - dy, Color::rgba(180, 185, 195, 255));
                            }
                        }
                        for dy in 0..8 {
                            self.set_pixel(cx - 8, cy - dy, Color::rgba(240, 200, 50, 255));
                        }
                    }
                    transport_types::enum_::IndustryType::Forest => {
                        // Dense conifer canopy cluster with timber log stacks
                        self.draw_isometric_diamond(cx, cy, 14, 7, Color::rgba(34, 139, 34, 255));
                        for dy in 0..10 {
                            for dx in -dy..=dy {
                                if (dx + dy) % 2 == 0 {
                                    self.set_pixel(cx + dx / 2, cy - dy - 2, Color::rgba(20, 100, 25, 255));
                                }
                            }
                        }
                        for dx in -5..=5 {
                            self.set_pixel(cx + dx, cy + 2, Color::rgba(139, 69, 19, 255)); // Log stack
                        }
                    }
                    transport_types::enum_::IndustryType::Sawmill => {
                        // Timber processing shed with lumber stacks
                        self.draw_isometric_diamond(cx, cy, 14, 7, Color::rgba(160, 110, 60, 255));
                        for dy in 0..10 {
                            self.set_pixel(cx - 6, cy - dy, Color::rgba(130, 80, 40, 255));
                            self.set_pixel(cx + 6, cy - dy, Color::rgba(150, 100, 50, 255));
                        }
                        for dy in 0..4 {
                            for dx in 2..7 {
                                self.set_pixel(cx + dx, cy - dy, Color::rgba(230, 190, 80, 255)); // Yellow lumber
                            }
                        }
                    }
                    transport_types::enum_::IndustryType::Factory => {
                        // Brick manufacturing building with sawtooth roof
                        self.draw_isometric_diamond(cx, cy, 14, 7, Color::rgba(180, 60, 50, 255));
                        for dy in 0..12 {
                            self.set_pixel(cx - 8, cy - dy, Color::rgba(140, 40, 35, 255));
                            self.set_pixel(cx + 8, cy - dy, Color::rgba(160, 50, 45, 255));
                        }
                        for dy in 0..16 {
                            self.set_pixel(cx + 5, cy - dy, Color::rgba(80, 80, 80, 255)); // Smokestack
                        }
                    }
                    _ => {
                        // General industrial facility
                        self.draw_isometric_diamond(cx, cy, 14, 7, Color::rgba(120, 130, 140, 255));
                        for dy in 0..10 {
                            self.set_pixel(cx - 6, cy - dy, Color::rgba(90, 100, 110, 255));
                            self.set_pixel(cx + 6, cy - dy, Color::rgba(110, 120, 130, 255));
                        }
                    }
                }
            }
            SpriteId::BridgeRamp(mode, axis, is_start) => {
                // Concrete/stone bridge ramp abutment foundation
                self.draw_isometric_diamond(cx, cy, 15, 8, Color::rgba(110, 115, 125, 255));
                let deck_col = match mode {
                    transport_types::TransportMode::Rail => Color::rgba(140, 100, 70, 255),
                    transport_types::TransportMode::Road => Color::rgba(55, 55, 60, 255),
                };
                for d in -6..=6 {
                    let off_y = if is_start { (d + 6) / 3 } else { (6 - d) / 3 };
                    match axis {
                        transport_types::BridgeAxis::AxisX => {
                            self.set_pixel(cx + d * 2, cy + d - off_y, deck_col);
                            self.set_pixel(cx + d * 2 + 1, cy + d - off_y, deck_col);
                        }
                        transport_types::BridgeAxis::AxisY => {
                            self.set_pixel(cx - d * 2, cy + d - off_y, deck_col);
                            self.set_pixel(cx - d * 2 - 1, cy + d - off_y, deck_col);
                        }
                    }
                }
            }
            SpriteId::BridgeMiddle(mode, axis, bridge_type) => {
                let deck_col = match mode {
                    transport_types::TransportMode::Rail => Color::rgba(60, 60, 65, 255),
                    transport_types::TransportMode::Road => Color::rgba(45, 45, 50, 255),
                };
                self.draw_isometric_diamond(cx, cy, 16, 8, deck_col);

                match bridge_type {
                    transport_types::BridgeType::Wooden => {
                        let timber_col = Color::rgba(139, 69, 19, 255);
                        for dy in 0..12 {
                            self.set_pixel(cx - 8, cy + dy, timber_col);
                            self.set_pixel(cx + 8, cy + dy, timber_col);
                        }
                    }
                    transport_types::BridgeType::SteelGirder => {
                        let steel_col = Color::rgba(90, 110, 130, 255);
                        for dy in -4..=4 {
                            self.set_pixel(cx - 8, cy + dy, steel_col);
                            self.set_pixel(cx + 8, cy + dy, steel_col);
                        }
                        for dy in 0..16 {
                            self.set_pixel(cx - 1, cy + dy + 4, Color::rgba(150, 155, 160, 255));
                            self.set_pixel(cx, cy + dy + 4, Color::rgba(170, 175, 180, 255));
                            self.set_pixel(cx + 1, cy + dy + 4, Color::rgba(130, 135, 140, 255));
                        }
                    }
                    transport_types::BridgeType::Suspension => {
                        let tower_col = Color::rgba(200, 60, 50, 255);
                        for dy in 0..20 {
                            self.set_pixel(cx - 6, cy - dy, tower_col);
                            self.set_pixel(cx + 6, cy - dy, tower_col);
                        }
                        for dx in -6..=6 {
                            let sag = (dx * dx) / 4;
                            self.set_pixel(cx + dx, cy - 18 + sag, Color::rgba(230, 230, 230, 255));
                        }
                    }
                    transport_types::BridgeType::TubularSilicon => {
                        let tube_glass = Color::rgba(70, 200, 240, 180);
                        for dy in -5..=3 {
                            self.set_pixel(cx - 10, cy + dy, tube_glass);
                            self.set_pixel(cx + 10, cy + dy, tube_glass);
                        }
                        for dx in -10..=10 {
                            self.set_pixel(cx + dx, cy - 6, Color::rgba(120, 220, 255, 200));
                        }
                    }
                }

                match mode {
                    transport_types::TransportMode::Rail => {
                        let rail_iron = Color::rgba(220, 220, 225, 255);
                        match axis {
                            transport_types::BridgeAxis::AxisX => {
                                for d in -6..=6 {
                                    self.set_pixel(cx + d * 2, cy + d - 1, rail_iron);
                                    self.set_pixel(cx + d * 2, cy + d + 1, rail_iron);
                                }
                            }
                            transport_types::BridgeAxis::AxisY => {
                                for d in -6..=6 {
                                    self.set_pixel(cx - d * 2, cy + d - 1, rail_iron);
                                    self.set_pixel(cx - d * 2, cy + d + 1, rail_iron);
                                }
                            }
                        }
                    }
                    transport_types::TransportMode::Road => {
                        let road_mark = Color::rgba(250, 250, 250, 255);
                        match axis {
                            transport_types::BridgeAxis::AxisX => {
                                for d in -6..=6 {
                                    if d % 3 != 0 {
                                        self.set_pixel(cx + d * 2, cy + d, road_mark);
                                    }
                                }
                            }
                            transport_types::BridgeAxis::AxisY => {
                                for d in -6..=6 {
                                    if d % 3 != 0 {
                                        self.set_pixel(cx - d * 2, cy + d, road_mark);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            SpriteId::TunnelPortal(mode, _axis, _is_entrance) => {
                let stone_col = Color::rgba(80, 85, 95, 255);
                self.draw_isometric_diamond(cx, cy, 15, 8, stone_col);

                let pitch_black = Color::rgba(10, 12, 16, 255);
                for dy in -7..=0 {
                    for dx in -4..=4 {
                        self.set_pixel(cx + dx, cy + dy, pitch_black);
                    }
                }

                let arch_col = Color::rgba(120, 125, 135, 255);
                for dx in -5..=5 {
                    self.set_pixel(cx + dx, cy - 8, arch_col);
                }

                match mode {
                    transport_types::TransportMode::Rail => {
                        self.set_pixel(cx - 2, cy - 1, Color::rgba(200, 200, 200, 255));
                        self.set_pixel(cx + 2, cy - 1, Color::rgba(200, 200, 200, 255));
                    }
                    transport_types::TransportMode::Road => {
                        self.set_pixel(cx, cy - 1, Color::rgba(240, 240, 240, 255));
                    }
                }
            }
            SpriteId::AirportTile(_apt_type, element) => {
                let tarmac = Color::rgba(45, 48, 55, 255);
                self.draw_isometric_diamond(cx, cy, 16, 8, tarmac);

                match element {
                    transport_types::AirportTileElement::Runway => {
                        let white = Color::rgba(255, 255, 255, 255);
                        for d in -6..=6 {
                            if (d + 6) % 3 != 0 {
                                self.set_pixel(cx + d * 2, cy + d, white);
                            }
                        }
                    }
                    transport_types::AirportTileElement::Taxiway => {
                        let yellow = Color::rgba(240, 210, 40, 255);
                        for d in -5..=5 {
                            self.set_pixel(cx + d * 2, cy + d, yellow);
                        }
                    }
                    transport_types::AirportTileElement::Gate => {
                        let yellow = Color::rgba(240, 210, 40, 255);
                        for dx in -3..=3 {
                            self.set_pixel(cx + dx, cy, yellow);
                        }
                        self.set_pixel(cx, cy - 2, Color::rgba(255, 50, 50, 255));
                        self.set_pixel(cx, cy + 2, Color::rgba(255, 50, 50, 255));
                    }
                    transport_types::AirportTileElement::Hangar => {
                        let roof = Color::rgba(130, 140, 155, 255);
                        let dark_door = Color::rgba(20, 20, 25, 255);
                        for dy in -6..=0 {
                            for dx in -6..=6 {
                                self.set_pixel(cx + dx, cy + dy, roof);
                            }
                        }
                        for dy in -3..=0 {
                            for dx in -3..=3 {
                                self.set_pixel(cx + dx, cy + dy, dark_door);
                            }
                        }
                    }
                    transport_types::AirportTileElement::TerminalBuilding => {
                        let glass = Color::rgba(70, 130, 180, 255);
                        let concrete = Color::rgba(210, 215, 220, 255);
                        for dy in -8..=0 {
                            for dx in -7..=7 {
                                self.set_pixel(cx + dx, cy + dy, concrete);
                            }
                        }
                        for dy in -6..=-2 {
                            for dx in -5..=5 {
                                self.set_pixel(cx + dx, cy + dy, glass);
                            }
                        }
                    }
                    transport_types::AirportTileElement::Helipad => {
                        let yellow = Color::rgba(240, 210, 40, 255);
                        let white = Color::rgba(255, 255, 255, 255);
                        // Yellow boundary circle/diamond
                        self.draw_isometric_diamond(cx, cy, 10, 5, yellow);
                        // White 'H'
                        for dy in -3..=3 {
                            self.set_pixel(cx - 2, cy + dy, white);
                            self.set_pixel(cx + 2, cy + dy, white);
                        }
                        self.set_pixel(cx - 1, cy, white);
                        self.set_pixel(cx, cy, white);
                        self.set_pixel(cx + 1, cy, white);
                    }
                }
            }
            SpriteId::Station(_) => {
                // Elevated station platform along track
                let plat_concrete = Color::rgba(180, 185, 190, 255);
                let edge_yellow = Color::rgba(245, 205, 40, 255);
                let canopy_roof = Color::rgba(50, 70, 95, 255);
                let canopy_post = Color::rgba(40, 45, 50, 255);

                // Platform base along Track X
                for d in -14..=14 {
                    let px = cx - d * 2;
                    let py = cy + d - 5;
                    self.set_pixel(px, py, plat_concrete);
                    self.set_pixel(px + 1, py, plat_concrete);
                    self.set_pixel(px - 1, py, plat_concrete);
                    // Yellow safety edge on track side
                    self.set_pixel(px - 2, py + 1, edge_yellow);
                }
                // Passenger waiting canopy posts
                for post_d in [-8, 0, 8] {
                    let post_x = cx - post_d * 2;
                    let post_y = cy + post_d - 5;
                    for dy in 1..=8 {
                        self.set_pixel(post_x + 2, post_y - dy, canopy_post);
                    }
                }
                // Canopy roof
                for d in -10..=10 {
                    let rx = cx - d * 2 + 2;
                    let ry = cy + d - 13;
                    self.set_pixel(rx - 2, ry, canopy_roof);
                    self.set_pixel(rx - 1, ry, canopy_roof);
                    self.set_pixel(rx, ry, canopy_roof);
                    self.set_pixel(rx + 1, ry, canopy_roof);
                }
            }
            SpriteId::Aircraft(ac_type, _heading) => {
                let white = Color::rgba(245, 245, 250, 255);
                let wing_col = match ac_type {
                    transport_types::AircraftType::SmallPropeller => Color::rgba(50, 120, 220, 255),
                    transport_types::AircraftType::PassengerJetliner => Color::rgba(220, 50, 50, 255),
                    transport_types::AircraftType::Helicopter => Color::rgba(40, 180, 80, 255),
                };

                // Fuselage
                for dy in -4..=4 {
                    self.set_pixel(cx, cy + dy, white);
                    self.set_pixel(cx + 1, cy + dy, white);
                }

                // Wings or rotor
                match ac_type {
                    transport_types::AircraftType::Helicopter => {
                        // Rotor blades
                        for d in -5..=5 {
                            self.set_pixel(cx + d, cy, wing_col);
                            self.set_pixel(cx, cy + d, wing_col);
                        }
                    }
                    _ => {
                        // Wings
                        for dx in -6..=6 {
                            self.set_pixel(cx + dx, cy, wing_col);
                            self.set_pixel(cx + dx, cy - 1, wing_col);
                        }
                    }
                }
            }
            _ => {
                self.set_pixel(cx, cy, tint);
            }
        }
    }

    fn draw_rect(&mut self, rect: ScreenRect, color: Color, filled: bool) {
        let x0 = rect.x as i32;
        let y0 = rect.y as i32;
        let w = rect.width as i32;
        let h = rect.height as i32;

        if filled {
            for dy in 0..h {
                for dx in 0..w {
                    self.set_pixel(x0 + dx, y0 + dy, color);
                }
            }
        } else {
            for dx in 0..w {
                self.set_pixel(x0 + dx, y0, color);
                self.set_pixel(x0 + dx, y0 + h - 1, color);
            }
            for dy in 0..h {
                self.set_pixel(x0, y0 + dy, color);
                self.set_pixel(x0 + w - 1, y0 + dy, color);
            }
        }
    }

    fn draw_text(&mut self, _pos: Vec2, _text: &str, _size: f32, _color: Color) {
        // Text rasterization stub for software framebuffer
    }

    fn end_frame(&mut self) {
        // Frame finished
    }
}

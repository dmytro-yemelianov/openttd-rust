use transport_dashboard::{CompanyLedger, TelemetryEngine};
use transport_render::{
    Camera, Color, FrameInterpolator, ProjectionMode, SceneBuilder, SoftwareFramebuffer,
    Vec2, CURATED_SPRITES,
};
use transport_scenario::{MapGenConfig, MapGenerator, ScenarioController, ScenarioDefinition};
use transport_sim::{Command, CommandResult, Simulator, World};
use transport_types::{RoadBits, RoadStopType, RoadType, TileIndex};
use transport_world::MapSize;
use wasm_bindgen::prelude::*;

/// Below this, a frame would draw several times more pixels than are shown.
const MIN_ZOOM: f32 = 0.5;

/// High-level session bridge designed for WebAssembly or embedded canvas hosts.
pub struct WasmGameSession {
    pub sim: Simulator,
    pub camera: Camera,
    pub interpolator: FrameInterpolator,
    pub framebuffer: SoftwareFramebuffer,
    pub rgba_bytes: Vec<u8>,
    /// Output of `scale_framebuffer`, kept to reuse its allocation
    scaled: Vec<u32>,
    pub scenario: ScenarioController,
    pub telemetry: TelemetryEngine,
    pub ledger: CompanyLedger,
}

impl WasmGameSession {
    /// Construct a new session with specified render viewport dimensions and generation seed.
    pub fn new(width: u32, height: u32, seed: u64) -> Self {
        let config = MapGenConfig {
            seed,
            size: MapSize::new(48, 48),
            ..Default::default()
        };

        let world = MapGenerator::generate(&config);
        let mut camera = Camera::new(width as f32, height as f32, ProjectionMode::Isometric);
        let middle = TileIndex::new(config.size.width / 2, config.size.height / 2);
        let elevation = world.map.get(middle).map_or(0, |t| t.base.height);
        let start = camera.world_to_screen(middle, (8, 8), elevation);
        camera.offset = Vec2::new(
            camera.offset.x + width as f32 / 2.0 - start.x,
            camera.offset.y + height as f32 / 2.0 - start.y,
        );

        let interpolator = FrameInterpolator::new();
        let framebuffer = SoftwareFramebuffer::new(width, height);
        let rgba_bytes = vec![255; (width * height * 4) as usize];
        let company_id = world.current_company_id;
        let ledger = CompanyLedger::new(company_id, 0);
        let telemetry = TelemetryEngine::new();
        let scenario = ScenarioController::new(ScenarioDefinition::default());
        let sim = Simulator::with_world(world);

        Self {
            sim,
            camera,
            interpolator,
            framebuffer,
            rgba_bytes,
            scaled: Vec::new(),
            scenario,
            telemetry,
            ledger,
        }
    }

    /// Access reference to underlying world state.
    pub fn world(&self) -> &World {
        &self.sim.world
    }

    /// Access mutable reference to underlying world state.
    pub fn world_mut(&mut self) -> &mut World {
        &mut self.sim.world
    }

    /// Advance simulation by one discrete tick.
    pub fn tick(&mut self) {
        self.sim.tick();
        let next_tick = self.sim.world.tick.0;
        self.ledger.tick_advance(next_tick);
        self.telemetry
            .sample_from_world(&self.sim.world, self.sim.world.current_company_id, 100, 50);
        self.scenario.update(&self.sim.world);
    }

    /// Get current simulation tick.
    pub fn tick_count(&self) -> u32 {
        self.sim.world.tick.0
    }

    /// Synchronize internal RGBA byte buffer from framebuffer pixels (converting to RGBA order).
    pub fn sync_rgba(&mut self) {
        let len = self.framebuffer.pixels.len() * 4;
        if self.rgba_bytes.len() != len {
            self.rgba_bytes.resize(len, 255);
        }

        for (i, &p) in self.framebuffer.pixels.iter().enumerate() {
            let b = (p & 0xFF) as u8;
            let g = ((p >> 8) & 0xFF) as u8;
            let r = ((p >> 16) & 0xFF) as u8;
            let a = ((p >> 24) & 0xFF) as u8;
            let o = i * 4;
            self.rgba_bytes[o] = r;
            self.rgba_bytes[o + 1] = g;
            self.rgba_bytes[o + 2] = b;
            self.rgba_bytes[o + 3] = a;
        }
    }

    /// Render a frame with sub-tick interpolation factor alpha into the internal framebuffer.
    pub fn render(&mut self, alpha: f32) -> &[u32] {
        // Sprites have one size, so draw the visible area at 1:1 and scale
        // the finished picture.
        let zoom = self.camera.zoom;
        let mut camera = self.camera.clone();
        camera.zoom = 1.0;
        camera.viewport_width = (self.camera.viewport_width / zoom).ceil();
        camera.viewport_height = (self.camera.viewport_height / zoom).ceil();
        // Whole pixels, so neighbouring sprites round the same way.
        let half_width = camera.viewport_width / 2.0;
        let origin_x = (self.camera.offset.x + self.camera.viewport_width / 2.0) / zoom;
        camera.offset = Vec2::new(
            origin_x.round() - half_width,
            (self.camera.offset.y / zoom).round(),
        );

        let (width, height) = (self.framebuffer.width, self.framebuffer.height);
        let mut scene = SceneBuilder::new();
        scene.build(&self.sim.world, &self.interpolator, &camera, alpha);
        scene.render(&mut self.framebuffer, &camera, Color::rgba(20, 30, 45, 255));
        if zoom != 1.0 {
            self.scale_framebuffer(width, height);
        }
        &self.framebuffer.pixels
    }

    /// Resample the framebuffer to `width` x `height`, nearest neighbour.
    fn scale_framebuffer(&mut self, width: u32, height: u32) {
        let zoom = self.camera.zoom;
        let source = &self.framebuffer;
        let nearest = |i: u32, len: u32| ((i as f32 / zoom) as u32).min(len - 1) as usize;
        let columns: Vec<usize> = (0..width).map(|x| nearest(x, source.width)).collect();
        self.scaled.clear();
        for y in 0..height {
            let start = nearest(y, source.height) * source.width as usize;
            let row = &source.pixels[start..start + source.width as usize];
            self.scaled.extend(columns.iter().map(|&x| row[x]));
        }
        std::mem::swap(&mut self.framebuffer.pixels, &mut self.scaled);
        self.framebuffer.width = width;
        self.framebuffer.height = height;
    }

    /// Render and return raw pointer to RGBA byte buffer.
    pub fn render_rgba(&mut self, alpha: f32) -> *const u8 {
        self.render(alpha);
        self.sync_rgba();
        self.rgba_bytes.as_ptr()
    }

    /// Resize framebuffer and camera viewport.
    pub fn resize(&mut self, width: u32, height: u32) {
        if self.framebuffer.width != width || self.framebuffer.height != height {
            self.framebuffer.width = width;
            self.framebuffer.height = height;
            self.framebuffer.pixels.resize((width * height) as usize, 0xFF000000);
            self.camera.viewport_width = width as f32;
            self.camera.viewport_height = height as f32;
            self.sync_rgba();
        }
    }

    /// Pan camera by screen pixel offsets.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.camera.pan(Vec2::new(dx, dy));
    }

    /// Zoom camera around center.
    pub fn zoom(&mut self, factor: f32) {
        let center = Vec2::new(
            self.camera.viewport_width / 2.0,
            self.camera.viewport_height / 2.0,
        );
        self.zoom_at(factor, center.x, center.y);
    }

    /// Zoom camera, keeping the point at screen position (x, y) in place.
    pub fn zoom_at(&mut self, factor: f32, x: f32, y: f32) {
        let before = self.camera.zoom;
        self.camera.set_zoom((before * factor).max(MIN_ZOOM));
        let scale = self.camera.zoom / before;
        // `world_to_screen` adds half the viewport width to x, but nothing to y.
        let x = x - self.camera.viewport_width / 2.0;
        self.camera.offset.x = x - (x - self.camera.offset.x) * scale;
        self.camera.offset.y = y - (y - self.camera.offset.y) * scale;
    }

    /// Replace a placeholder with a sprite from its PNG bytes.
    pub fn load_sprite(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        self.framebuffer.atlas.load_curated_sprite(name, bytes)
    }

    /// Unproject screen coordinate to world TileIndex.
    pub fn screen_to_tile(&self, sx: f32, sy: f32) -> Option<TileIndex> {
        self.camera
            .screen_to_world(Vec2::new(sx, sy))
    }

    /// Raw pointer to pixel buffer (for Wasm linear memory access).
    pub fn pixel_buffer_ptr(&self) -> *const u32 {
        self.framebuffer.pixels.as_ptr()
    }

    /// Total byte length of pixel buffer.
    pub fn pixel_buffer_len(&self) -> usize {
        self.framebuffer.pixels.len() * 4
    }

    /// Export telemetry and financial metrics as JSON.
    pub fn telemetry_json(&self) -> String {
        transport_dashboard::export_json(&self.telemetry, &self.ledger).unwrap_or_default()
    }

    /// Build rail on a tile.
    /// track_dir: 0 => X, 1 => Y, 2 => Upper, 3 => Lower, 4 => Left, 5 => Right.
    pub fn build_rail(&mut self, x: u16, y: u16, track_dir: u8) -> bool {
        let track = match track_dir {
            0 => transport_types::Track::X,
            1 => transport_types::Track::Y,
            2 => transport_types::Track::Upper,
            3 => transport_types::Track::Lower,
            4 => transport_types::Track::Left,
            5 => transport_types::Track::Right,
            _ => transport_types::Track::X,
        };
        let company_id = self.sim.world.current_company_id;
        let cmd = Command::BuildRail {
            company_id,
            tile: TileIndex::new(x, y),
            track,
            rail_type: transport_types::RailType::Normal,
        };
        self.sim.process_command(cmd).is_success()
    }

    /// Build a signal on a rail tile.
    /// signal_type: 1 => OneWay, 2 => TwoWay, 3 => PathSignal, 4 => ComboSignal.
    pub fn build_signal(&mut self, x: u16, y: u16, signal_type: u8, one_way: bool) -> bool {
        let signal = match signal_type {
            1 => transport_types::SignalType::OneWay,
            2 => transport_types::SignalType::TwoWay,
            3 => transport_types::SignalType::PathSignal,
            4 => transport_types::SignalType::ComboSignal,
            _ => transport_types::SignalType::PathSignal,
        };
        let company_id = self.sim.world.current_company_id;
        let cmd = Command::BuildSignal {
            company_id,
            tile: TileIndex::new(x, y),
            signal,
            one_way,
        };
        self.sim.process_command(cmd).is_success()
    }

    /// Spawn a train consist (locomotive + passenger coach) on a tile.
    pub fn spawn_train(&mut self, x: u16, y: u16) -> bool {
        let company_id = self.sim.world.current_company_id;
        let order_list_id = match self.sim.world.order_lists.keys().next().copied() {
            Some(id) => id,
            None => {
                let create_res = self.sim.process_command(Command::CreateOrderList {});
                match create_res {
                    CommandResult::Success(transport_sim::CommandSuccess::OrderListCreated(id)) => id,
                    _ => transport_types::OrderListID(1),
                }
            }
        };

        let cmd = Command::PurchaseVehicle {
            company_id,
            engine_id: transport_types::EngineID(1),
            kind: transport_types::enum_::VehicleKind::Train,
            position: TileIndex::new(x, y),
            order_list_id,
        };

        match self.sim.process_command(cmd) {
            CommandResult::Success(transport_sim::CommandSuccess::VehiclePurchased(vid)) => {
                let _ = self.sim.process_command(Command::AttachWagon {
                    company_id,
                    vehicle_id: vid,
                    wagon_def: transport_world::train::TrainWagonDef::passenger_coach(),
                });
                true
            }
            _ => false,
        }
    }

    /// Build road network bits on a tile (bits: NW=1, SW=2, SE=4, NE=8).
    pub fn build_road(&mut self, x: u16, y: u16, road_bits: u8) -> bool {
        let company_id = self.sim.world.current_company_id;
        let cmd = Command::BuildRoad {
            company_id,
            tile: TileIndex::new(x, y),
            road_bits: RoadBits::new(road_bits),
            road_type: RoadType::Standard,
        };
        self.sim.process_command(cmd).is_success()
    }

    /// Build a road stop on a tile (1: BusStop, 2: TruckBay).
    pub fn build_road_stop(&mut self, x: u16, y: u16, stop_type: u8) -> bool {
        let company_id = self.sim.world.current_company_id;
        let stop = if stop_type == 2 {
            RoadStopType::TruckBay
        } else {
            RoadStopType::BusStop
        };
        let cmd = Command::BuildRoadStop {
            company_id,
            tile: TileIndex::new(x, y),
            stop_type: stop,
        };
        self.sim.process_command(cmd).is_success()
    }

    /// Spawn a passenger bus on a road tile.
    pub fn spawn_bus(&mut self, x: u16, y: u16) -> bool {
        let company_id = self.sim.world.current_company_id;
        let order_list_id = match self.sim.world.order_lists.keys().next().copied() {
            Some(id) => id,
            None => {
                let create_res = self.sim.process_command(Command::CreateOrderList {});
                match create_res {
                    CommandResult::Success(transport_sim::CommandSuccess::OrderListCreated(id)) => id,
                    _ => transport_types::OrderListID(1),
                }
            }
        };

        let cmd = Command::PurchaseVehicle {
            company_id,
            engine_id: transport_types::EngineID(101),
            kind: transport_types::enum_::VehicleKind::RoadVehicle,
            position: TileIndex::new(x, y),
            order_list_id,
        };

        self.sim.process_command(cmd).is_success()
    }

    /// Spawn a freight cargo truck on a road tile.
    pub fn spawn_truck(&mut self, x: u16, y: u16) -> bool {
        let company_id = self.sim.world.current_company_id;
        let order_list_id = match self.sim.world.order_lists.keys().next().copied() {
            Some(id) => id,
            None => {
                let create_res = self.sim.process_command(Command::CreateOrderList {});
                match create_res {
                    CommandResult::Success(transport_sim::CommandSuccess::OrderListCreated(id)) => id,
                    _ => transport_types::OrderListID(1),
                }
            }
        };

        let cmd = Command::PurchaseVehicle {
            company_id,
            engine_id: transport_types::EngineID(102),
            kind: transport_types::enum_::VehicleKind::RoadVehicle,
            position: TileIndex::new(x, y),
            order_list_id,
        };

        self.sim.process_command(cmd).is_success()
    }

    /// Build an elevated bridge across water/valley (mode: 0=Rail, 1=Road; bridge_type: 0=Wooden, 1=SteelGirder, 2=Suspension, 3=TubularSilicon).
    pub fn build_bridge(
        &mut self,
        start_x: u16,
        start_y: u16,
        end_x: u16,
        end_y: u16,
        mode: u8,
        bridge_type: u8,
    ) -> bool {
        let company_id = self.sim.world.current_company_id;
        let transport_mode = transport_types::TransportMode::from_u8(mode);
        let btype = transport_types::BridgeType::from_u8(bridge_type);
        let cmd = Command::BuildBridge {
            company_id,
            start_tile: TileIndex::new(start_x, start_y),
            end_tile: TileIndex::new(end_x, end_y),
            transport_mode,
            bridge_type: btype,
        };
        self.sim.process_command(cmd).is_success()
    }

    /// Build a subterranean tunnel bore (mode: 0=Rail, 1=Road; end_x, end_y can be 0xFFFF for auto-scan).
    pub fn build_tunnel(
        &mut self,
        start_x: u16,
        start_y: u16,
        end_x: u16,
        end_y: u16,
        mode: u8,
    ) -> bool {
        let company_id = self.sim.world.current_company_id;
        let transport_mode = transport_types::TransportMode::from_u8(mode);
        let end_tile = if end_x == 0xFFFF || end_y == 0xFFFF {
            None
        } else {
            Some(TileIndex::new(end_x, end_y))
        };
        let cmd = Command::BuildTunnel {
            company_id,
            start_tile: TileIndex::new(start_x, start_y),
            end_tile,
            transport_mode,
        };
        self.sim.process_command(cmd).is_success()
    }

    /// Build a multi-tile airport facility at coordinates (top_left_x, top_left_y).
    /// airport_type: 0=SmallAirfield, 1=CityAirport, 2=MetropolitanAirport, 3=Heliport
    pub fn build_airport(&mut self, top_left_x: u16, top_left_y: u16, airport_type_val: u8) -> bool {
        let company_id = self.sim.world.current_company_id;
        let airport_type = transport_types::AirportType::from_u8(airport_type_val);
        let cmd = Command::BuildAirport {
            company_id,
            top_left: TileIndex::new(top_left_x, top_left_y),
            airport_type,
        };
        self.sim.process_command(cmd).is_success()
    }

    /// Purchase an aircraft for an airport.
    /// aircraft_type: 0=SmallPropeller, 1=PassengerJetliner, 2=Helicopter
    /// Returns the vehicle ID (0 is a valid one), or None on failure.
    pub fn purchase_aircraft(&mut self, airport_id: u32, aircraft_type_val: u8) -> Option<u32> {
        let company_id = self.sim.world.current_company_id;
        let aircraft_type = transport_types::AircraftType::from_u8(aircraft_type_val);
        let cmd = Command::PurchaseAircraft {
            company_id,
            airport_id: transport_types::AirportID(airport_id),
            aircraft_type,
        };
        match self.sim.process_command(cmd) {
            CommandResult::Success(transport_sim::CommandSuccess::AircraftPurchased(vid)) => Some(vid.0),
            _ => None,
        }
    }

    /// Look up airport ID at tile coordinates, or None (0 is a valid ID).
    pub fn airport_at(&self, x: u16, y: u16) -> Option<u32> {
        self.sim
            .world
            .tile_to_airport
            .get(&TileIndex::new(x, y))
            .map(|id| id.0)
    }

    /// Purchase an aircraft for an airport at the given tile coordinates.
    pub fn purchase_aircraft_at(&mut self, x: u16, y: u16, aircraft_type_val: u8) -> Option<u32> {
        let airport_id = self.airport_at(x, y)?;
        self.purchase_aircraft(airport_id, aircraft_type_val)
    }

    /// Submit a command serialized as JSON.
    pub fn submit_command_json(&mut self, cmd_json: &str) -> bool {
        if let Ok(cmd) = serde_json::from_str::<Command>(cmd_json) {
            match self.sim.process_command(cmd) {
                CommandResult::Success(_) => true,
                CommandResult::Failure(_) => false,
            }
        } else {
            false
        }
    }

    /// Total count of active industries in the world.
    pub fn get_industry_count(&self) -> u32 {
        self.sim.world.industries.len() as u32
    }

    /// Query industry summary at index as a serialized JSON string.
    pub fn get_industry_info_json(&self, index: u32) -> String {
        let mut ind_list: Vec<_> = self.sim.world.industries.values().collect();
        ind_list.sort_by_key(|i| i.id.0);
        if let Some(ind) = ind_list.get(index as usize) {
            format!(
                r#"{{"id":{},"name":"{}","type":"{:?}","x":{},"y":{},"rate":{},"produced":{},"transported":{}}}"#,
                ind.id.0,
                ind.name,
                ind.industry_type,
                ind.location.x,
                ind.location.y,
                ind.production_rate,
                ind.last_month_produced,
                ind.last_month_transported
            )
        } else {
            "{}".to_string()
        }
    }
}

/// WebAssembly-exported game engine binding for canvas hosts and browser applications.
#[wasm_bindgen]
pub struct WasmEngine {
    session: WasmGameSession,
}

#[wasm_bindgen]
impl WasmEngine {
    /// Construct a new simulation engine instance.
    #[wasm_bindgen(constructor)]
    pub fn new(width: u32, height: u32, seed: u64) -> Self {
        Self {
            session: WasmGameSession::new(width, height, seed),
        }
    }

    /// Step simulation tick.
    pub fn tick(&mut self) {
        self.session.tick();
    }

    /// Current tick count.
    pub fn get_tick(&self) -> u32 {
        self.session.tick_count()
    }

    /// Render frame with sub-tick interpolation alpha and return pointer to RGBA byte array.
    pub fn render(&mut self, alpha: f32) -> *const u8 {
        self.session.render_rgba(alpha)
    }

    /// Pointer to zero-copy linear memory RGBA byte buffer.
    pub fn pixel_buffer_ptr(&mut self) -> *const u8 {
        self.session.sync_rgba();
        self.session.rgba_bytes.as_ptr()
    }

    /// Total byte length of RGBA buffer (width * height * 4).
    pub fn pixel_buffer_len(&self) -> usize {
        self.session.rgba_bytes.len()
    }

    /// Framebuffer width in pixels.
    pub fn width(&self) -> u32 {
        self.session.framebuffer.width
    }

    /// Framebuffer height in pixels.
    pub fn height(&self) -> u32 {
        self.session.framebuffer.height
    }

    /// Resize canvas viewport and underlying software framebuffer.
    pub fn resize(&mut self, width: u32, height: u32) {
        self.session.resize(width, height);
    }

    /// Pan camera by pixel delta.
    pub fn pan(&mut self, dx: f32, dy: f32) {
        self.session.pan(dx, dy);
    }

    /// Zoom camera with relative factor.
    pub fn zoom(&mut self, factor: f32) {
        self.session.zoom(factor);
    }

    /// Zoom camera, keeping the point at screen position (x, y) in place.
    pub fn zoom_at(&mut self, factor: f32, x: f32, y: f32) {
        self.session.zoom_at(factor, x, y);
    }

    /// Paths of the sprites to pass to `load_sprite`.
    pub fn sprite_names() -> Vec<String> {
        CURATED_SPRITES.iter().map(|(name, _)| name.to_string()).collect()
    }

    /// Replace a placeholder with a sprite from its PNG bytes.
    pub fn load_sprite(&mut self, name: &str, bytes: &[u8]) -> Result<(), JsValue> {
        self.session
            .load_sprite(name, bytes)
            .map_err(|e| JsValue::from_str(&e))
    }

    /// Unproject screen coordinate to encoded packed tile `(y << 16) | x`.
    pub fn screen_to_tile(&self, sx: f32, sy: f32) -> Option<u32> {
        self.session
            .screen_to_tile(sx, sy)
            .map(|t| ((t.y as u32) << 16) | (t.x as u32))
    }

    /// Export telemetry and ledger metrics as JSON string.
    pub fn telemetry_json(&self) -> String {
        self.session.telemetry_json()
    }

    /// Submit a command JSON payload for authoritative simulation execution.
    pub fn submit_command_json(&mut self, cmd_json: &str) -> bool {
        self.session.submit_command_json(cmd_json)
    }

    /// Build rail on a tile (0: X, 1: Y, 2: Upper, 3: Lower, 4: Left, 5: Right).
    pub fn build_rail(&mut self, x: u16, y: u16, track_dir: u8) -> bool {
        self.session.build_rail(x, y, track_dir)
    }

    /// Build a signal on a rail tile (3: PathSignal).
    pub fn build_signal(&mut self, x: u16, y: u16, signal_type: u8, one_way: bool) -> bool {
        self.session.build_signal(x, y, signal_type, one_way)
    }

    /// Spawn a train consist at the given tile coordinates.
    pub fn spawn_train(&mut self, x: u16, y: u16) -> bool {
        self.session.spawn_train(x, y)
    }

    /// Build road network on a tile (1: NW, 2: SW, 4: SE, 8: NE; e.g. 5 for X, 10 for Y, 15 for Crossroads).
    pub fn build_road(&mut self, x: u16, y: u16, road_bits: u8) -> bool {
        self.session.build_road(x, y, road_bits)
    }

    /// Build a road stop on a tile (1: BusStop, 2: TruckBay).
    pub fn build_road_stop(&mut self, x: u16, y: u16, stop_type: u8) -> bool {
        self.session.build_road_stop(x, y, stop_type)
    }

    /// Spawn a passenger bus at tile coordinates.
    pub fn spawn_bus(&mut self, x: u16, y: u16) -> bool {
        self.session.spawn_bus(x, y)
    }

    /// Spawn a freight cargo truck at tile coordinates.
    pub fn spawn_truck(&mut self, x: u16, y: u16) -> bool {
        self.session.spawn_truck(x, y)
    }

    /// Total count of active industries.
    pub fn get_industry_count(&self) -> u32 {
        self.session.get_industry_count()
    }

    /// Query industry info at index as JSON.
    pub fn get_industry_info_json(&self, index: u32) -> String {
        self.session.get_industry_info_json(index)
    }

    /// Build an elevated bridge (mode: 0=Rail, 1=Road; bridge_type: 0=Wooden, 1=Steel, 2=Suspension, 3=Tubular).
    pub fn build_bridge(
        &mut self,
        start_x: u16,
        start_y: u16,
        end_x: u16,
        end_y: u16,
        mode: u8,
        bridge_type: u8,
    ) -> bool {
        self.session
            .build_bridge(start_x, start_y, end_x, end_y, mode, bridge_type)
    }

    /// Build a subterranean tunnel (mode: 0=Rail, 1=Road; pass 0xFFFF for end coordinates to auto-scan).
    pub fn build_tunnel(
        &mut self,
        start_x: u16,
        start_y: u16,
        end_x: u16,
        end_y: u16,
        mode: u8,
    ) -> bool {
        self.session.build_tunnel(start_x, start_y, end_x, end_y, mode)
    }

    /// Build a multi-tile airport facility (airport_type: 0=SmallAirfield, 1=CityAirport, 2=MetropolitanAirport, 3=Heliport).
    pub fn build_airport(&mut self, top_left_x: u16, top_left_y: u16, airport_type_val: u8) -> bool {
        self.session.build_airport(top_left_x, top_left_y, airport_type_val)
    }

    /// Purchase an aircraft for an airport (aircraft_type: 0=SmallPropeller, 1=PassengerJetliner, 2=Helicopter).
    /// Returns the vehicle ID (0 is a valid one), or None on failure.
    pub fn purchase_aircraft(&mut self, airport_id: u32, aircraft_type_val: u8) -> Option<u32> {
        self.session.purchase_aircraft(airport_id, aircraft_type_val)
    }

    /// Look up airport ID at tile coordinates, or None (0 is a valid ID).
    pub fn airport_at(&self, x: u16, y: u16) -> Option<u32> {
        self.session.airport_at(x, y)
    }

    /// Purchase an aircraft for an airport at the given tile coordinates.
    pub fn purchase_aircraft_at(&mut self, x: u16, y: u16, aircraft_type_val: u8) -> Option<u32> {
        self.session.purchase_aircraft_at(x, y, aircraft_type_val)
    }
}

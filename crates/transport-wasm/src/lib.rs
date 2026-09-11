use transport_dashboard::{CompanyLedger, TelemetryEngine};
use transport_render::{
    Camera, Color, FrameInterpolator, ProjectionMode, SceneBuilder, SoftwareFramebuffer,
};
use transport_scenario::{MapGenConfig, MapGenerator, ScenarioController, ScenarioDefinition};
use transport_sim::{Command, CommandResult, Simulator, World};
use transport_types::TileIndex;
use transport_world::MapSize;
use wasm_bindgen::prelude::*;

/// High-level session bridge designed for WebAssembly or embedded canvas hosts.
pub struct WasmGameSession {
    pub sim: Simulator,
    pub camera: Camera,
    pub interpolator: FrameInterpolator,
    pub framebuffer: SoftwareFramebuffer,
    pub rgba_bytes: Vec<u8>,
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
        camera.offset = transport_render::Vec2::new(
            width as f32 / 2.0,
            (height as f32 / 4.0).max(50.0),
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
        let mut scene = SceneBuilder::new();
        scene.build(&self.sim.world, &self.interpolator, &self.camera, alpha);
        scene.render(&mut self.framebuffer, &self.camera, Color::rgba(20, 30, 45, 255));
        &self.framebuffer.pixels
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
        self.camera.pan(transport_render::Vec2::new(dx, dy));
    }

    /// Zoom camera around center.
    pub fn zoom(&mut self, factor: f32) {
        self.camera.set_zoom(self.camera.zoom * factor);
    }

    /// Unproject screen coordinate to world TileIndex.
    pub fn screen_to_tile(&self, sx: f32, sy: f32) -> Option<TileIndex> {
        self.camera
            .screen_to_world(transport_render::Vec2::new(sx, sy))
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

    /// Total count of active industries.
    pub fn get_industry_count(&self) -> u32 {
        self.session.get_industry_count()
    }

    /// Query industry info at index as JSON.
    pub fn get_industry_info_json(&self, index: u32) -> String {
        self.session.get_industry_info_json(index)
    }
}

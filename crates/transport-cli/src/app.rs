use transport_api::ingress::CommandQueue;
use transport_dashboard::{
    render_telemetry_card, CompanyLedger, FinancialCategory, TelemetryEngine,
};
use transport_render::Camera;
use transport_scenario::{
    MapGenerator, ScenarioController, ScenarioDefinition, ScenarioStatus,
};
use transport_sim::World;
use transport_types::{CompanyID, TileIndex};

use crate::terminal_view::render_terminal_viewport;

/// Main application orchestrator binding all simulation, scenario, dashboard and render engines.
pub struct GameApp {
    pub world: World,
    pub scenario: ScenarioController,
    pub telemetry: TelemetryEngine,
    pub ledger: CompanyLedger,
    pub camera: Camera,
    pub cursor: TileIndex,
    pub command_queue: CommandQueue,
    pub company_id: CompanyID,
}

impl GameApp {
    pub fn new(scenario_def: ScenarioDefinition) -> Self {
        let world = MapGenerator::generate(&scenario_def.map_config);
        let company_id = world.current_company_id;
        let ledger = CompanyLedger::new(company_id, world.tick.0);
        let telemetry = TelemetryEngine::new();
        let scenario = ScenarioController::new(scenario_def);

        let camera = Camera::new(800.0, 600.0, transport_render::ProjectionMode::Isometric);
        let cursor = TileIndex::new(world.map.size().width / 2, world.map.size().height / 2);
        let command_queue = CommandQueue::new();

        Self {
            world,
            scenario,
            telemetry,
            ledger,
            camera,
            cursor,
            command_queue,
            company_id,
        }
    }

    /// Construct a dedicated railway demonstration scenario with mainline, passing siding, PBS signals, and trains.
    pub fn new_rail_demo() -> Self {
        let map_size = transport_world::map::MapSize::new(24, 16);
        let mut world = World::new(map_size);

        // 1. Create company
        let company_id = CompanyID(1);
        let company = transport_world::Company::new(
            company_id,
            "Grand Valley Railroad".into(),
            transport_types::Money(250_000),
            0x38BDF8,
        );
        world.companies.insert(company_id, company);
        world.current_company_id = company_id;

        // 2. Clear terrain corridor
        for x in 2..=21 {
            for y in 6..=10 {
                if let Some(t) = world.map.get_mut(TileIndex::new(x, y)) {
                    t.base.kind = transport_types::enum_::TileKind::Clear;
                }
            }
        }

        // 3. Build main rail line (Track X) from x = 3 to x = 20 along y = 8
        for x in 3..=20 {
            let tile = TileIndex::new(x, 8);
            let _ = world.map.build_rail(
                tile,
                transport_types::Track::X,
                transport_types::RailType::Normal,
                Some(company_id),
            );
        }

        // 4. Build passing siding along y = 7 from x = 8 to x = 15
        for x in 8..=15 {
            let tile = TileIndex::new(x, 7);
            let _ = world.map.build_rail(
                tile,
                transport_types::Track::X,
                transport_types::RailType::Normal,
                Some(company_id),
            );
        }
        let _ = world.map.build_rail(
            TileIndex::new(7, 8),
            transport_types::Track::Upper,
            transport_types::RailType::Normal,
            Some(company_id),
        );
        let _ = world.map.build_rail(
            TileIndex::new(16, 8),
            transport_types::Track::Lower,
            transport_types::RailType::Normal,
            Some(company_id),
        );

        // 5. Build PBS Signals guarding passing siding
        let _ = world.map.build_signal(
            TileIndex::new(7, 8),
            transport_types::SignalType::PathSignal,
            false,
        );
        let _ = world.map.build_signal(
            TileIndex::new(16, 8),
            transport_types::SignalType::PathSignal,
            false,
        );

        // 6. Stations: West Terminal (3, 8) and East Station (20, 8)
        let st_west_id = transport_types::StationID(1);
        let mut st_west = transport_world::Station::new(
            st_west_id,
            "West Valley Terminal".into(),
            vec![TileIndex::new(3, 8)],
        );
        st_west.company_id = Some(company_id);
        world.stations.insert(st_west_id, st_west);
        let _ = world.map.set_station_at(TileIndex::new(3, 8), st_west_id, Some(company_id));

        let st_east_id = transport_types::StationID(2);
        let mut st_east = transport_world::Station::new(
            st_east_id,
            "East Ridge Depot".into(),
            vec![TileIndex::new(20, 8)],
        );
        st_east.company_id = Some(company_id);
        world.stations.insert(st_east_id, st_east);
        let _ = world.map.set_station_at(TileIndex::new(20, 8), st_east_id, Some(company_id));

        world.rebuild_derived_indexes();

        // 7. Orders: Schedule between West and East stations
        let ord_list_a = transport_types::OrderListID(1);
        world.order_lists.insert(
            ord_list_a,
            vec![
                transport_types::OrderType::GoToStation {
                    station_id: st_east_id,
                    conditions: None,
                },
                transport_types::OrderType::WaitTime(5),
                transport_types::OrderType::GoToStation {
                    station_id: st_west_id,
                    conditions: None,
                },
                transport_types::OrderType::WaitTime(5),
            ],
        );

        let ord_list_b = transport_types::OrderListID(2);
        world.order_lists.insert(
            ord_list_b,
            vec![
                transport_types::OrderType::GoToStation {
                    station_id: st_west_id,
                    conditions: None,
                },
                transport_types::OrderType::WaitTime(5),
                transport_types::OrderType::GoToStation {
                    station_id: st_east_id,
                    conditions: None,
                },
                transport_types::OrderType::WaitTime(5),
            ],
        );

        // 8. Spawn two trains with passenger consists
        let vid_1 = transport_types::VehicleID(1);
        let mut veh_1 = transport_world::Vehicle::new(
            vid_1,
            company_id,
            transport_types::EngineID(1),
            transport_types::enum_::VehicleKind::Train,
            TileIndex::new(4, 8),
            ord_list_a,
        );
        veh_1.state = transport_types::VehicleState::Traveling;
        world.vehicles.insert(vid_1, veh_1);

        let mut consist_1 = transport_world::train::TrainConsist::new(
            vid_1,
            transport_world::train::TrainEngineDef::default_steam(),
            TileIndex::new(4, 8),
            transport_types::Track::X,
        );
        consist_1.wagons.push(transport_world::train::TrainWagon::new(
            transport_world::train::TrainWagonDef::passenger_coach(),
            TileIndex::new(3, 8),
            transport_types::Track::X,
        ));
        world.train_consists.insert(vid_1, consist_1);

        let vid_2 = transport_types::VehicleID(2);
        let mut veh_2 = transport_world::Vehicle::new(
            vid_2,
            company_id,
            transport_types::EngineID(2),
            transport_types::enum_::VehicleKind::Train,
            TileIndex::new(19, 8),
            ord_list_b,
        );
        veh_2.state = transport_types::VehicleState::Traveling;
        world.vehicles.insert(vid_2, veh_2);

        let mut consist_2 = transport_world::train::TrainConsist::new(
            vid_2,
            transport_world::train::TrainEngineDef::default_diesel(),
            TileIndex::new(19, 8),
            transport_types::Track::X,
        );
        consist_2.wagons.push(transport_world::train::TrainWagon::new(
            transport_world::train::TrainWagonDef::passenger_coach(),
            TileIndex::new(20, 8),
            transport_types::Track::X,
        ));
        world.train_consists.insert(vid_2, consist_2);

        let scenario_def = ScenarioDefinition {
            title: "Grand Valley PBS Rail Corridor".into(),
            briefing: "Two passenger trains operating across a mainline with passing siding and PBS signaling.".into(),
            ..Default::default()
        };

        let ledger = CompanyLedger::new(company_id, world.tick.0);
        let telemetry = TelemetryEngine::new();
        let scenario = ScenarioController::new(scenario_def);

        let mut camera = Camera::new(800.0, 600.0, transport_render::ProjectionMode::Isometric);
        camera.offset = transport_render::Vec2::new(12.0 * camera.tile_width, 8.0 * camera.tile_height);
        let cursor = TileIndex::new(12, 8);
        let command_queue = CommandQueue::new();

        Self {
            world,
            scenario,
            telemetry,
            ledger,
            camera,
            cursor,
            command_queue,
            company_id,
        }
    }

    /// Advance the simulation by one discrete tick.
    pub fn step_tick(&mut self) {
        // Advance world through simulator microkernel tick
        let mut sim = transport_sim::Simulator::with_world(std::mem::replace(
            &mut self.world,
            World::new(transport_world::map::MapSize::new(1, 1)),
        ));
        sim.tick();
        self.world = sim.world;

        let next_tick = self.world.tick.0;

        // Advance ledger tick
        self.ledger.tick_advance(next_tick);

        // Periodically earn modest operating revenue or vehicle operating cost
        if next_tick % 30 == 0 && !self.world.vehicles.is_empty() {
            self.ledger
                .record_transaction(FinancialCategory::CargoFreight, 250);
            self.ledger
                .record_transaction(FinancialCategory::VehicleRunning, 50);
            self.scenario.record_cargo_delivered(transport_types::CargoType(1), 5);
        }

        // Sample telemetry
        self.telemetry
            .sample_from_world(&self.world, self.company_id, 120, 45);

        // Update scenario
        self.scenario.update(&self.world);
    }

    /// Run simulation for N ticks sequentially.
    pub fn run_ticks(&mut self, n: u32) {
        for _ in 0..n {
            self.step_tick();
        }
    }

    /// Render a full terminal dashboard screen.
    pub fn render_screen(&self) -> String {
        let mut out = String::new();

        // 1. Telemetry Dashboard & Financial Report
        out.push_str(&render_telemetry_card(&self.telemetry, &self.ledger));
        out.push('\n');

        // 2. Scenario Objectives & Status
        out.push_str("=========================================================================\n");
        out.push_str(&format!(
            " SCENARIO: {} \n",
            self.scenario.definition().title
        ));
        out.push_str(&format!(
            " Briefing: {}\n",
            self.scenario.definition().briefing
        ));

        match self.scenario.status() {
            ScenarioStatus::InProgress {
                elapsed_ticks,
                progress,
            } => {
                out.push_str(&format!(" Status: IN PROGRESS (Tick {elapsed_ticks})\n"));
                for p in progress {
                    let mark = if p.is_satisfied { "✓" } else { "○" };
                    out.push_str(&format!(
                        "   [{}] {} ({}/{})\n",
                        mark, p.description, p.current, p.target
                    ));
                }
            }
            ScenarioStatus::Victory { completed_at_tick } => {
                out.push_str(&format!(
                    " Status: ★★★ VICTORY ACHIEVED at Tick {completed_at_tick} ★★★\n"
                ));
            }
            ScenarioStatus::Defeat { tick, reason } => {
                out.push_str(&format!(
                    " Status: ✕ DEFEAT at Tick {tick}: {reason}\n"
                ));
            }
        }
        out.push_str("=========================================================================\n");

        // 3. Industries & Supply Chains Summary (if any present)
        if !self.world.industries.is_empty() {
            out.push_str(" INDUSTRIES & SUPPLY CHAINS:\n");
            let mut ind_list: Vec<_> = self.world.industries.values().collect();
            ind_list.sort_by_key(|i| i.id.0);
            for ind in ind_list.iter().take(4) {
                out.push_str(&format!(
                    "   • {:<26} Rate: {:>3}/mo | Last Prod: {:>3} | Transported: {:>3}\n",
                    ind.name, ind.production_rate, ind.last_month_produced, ind.last_month_transported
                ));
            }
            out.push_str("-------------------------------------------------------------------------\n");
        }

        // 4. Viewport Grid
        out.push_str(&render_terminal_viewport(
            &self.world,
            &self.camera,
            28,
            14,
            Some(self.cursor),
        ));

        out
    }
}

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

    /// Construct a dedicated road and transit demonstration scenario with bus lines, freight truck corridor, crossroads, and road stops.
    pub fn new_road_demo() -> Self {
        let map_size = transport_world::map::MapSize::new(26, 18);
        let mut world = World::new(map_size);

        // 1. Create company
        let company_id = CompanyID(1);
        let company = transport_world::Company::new(
            company_id,
            "Valley Transit & Freight Co.".into(),
            transport_types::Money(250_000),
            0xF59E0B,
        );
        world.companies.insert(company_id, company);
        world.current_company_id = company_id;

        // 2. Clear terrain corridor
        for x in 2..=23 {
            for y in 3..=15 {
                if let Some(t) = world.map.get_mut(TileIndex::new(x, y)) {
                    t.base.kind = transport_types::enum_::TileKind::Clear;
                }
            }
        }

        // 3. Towns
        let town_a_id = transport_types::TownID(1);
        let mut town_a = transport_world::town::Town::new(
            town_a_id,
            "Oakwood".into(),
            TileIndex::new(4, 4),
        );
        town_a.census_population = 600;
        world.towns.insert(town_a_id, town_a);

        let town_b_id = transport_types::TownID(2);
        let mut town_b = transport_world::town::Town::new(
            town_b_id,
            "Pinecrest".into(),
            TileIndex::new(21, 13),
        );
        town_b.census_population = 450;
        world.towns.insert(town_b_id, town_b);

        // 4. Build East-West highway (y = 8, x = 3..=22)
        for x in 3..=22 {
            let tile = TileIndex::new(x, 8);
            let _ = world.map.build_road(
                tile,
                transport_types::RoadBits::X,
                transport_types::RoadType::Paved,
                Some(company_id),
            );
        }

        // 5. Build North-South road (x = 12, y = 4..=14)
        for y in 4..=14 {
            let tile = TileIndex::new(12, y);
            let _ = world.map.build_road(
                tile,
                transport_types::RoadBits::Y,
                transport_types::RoadType::Standard,
                Some(company_id),
            );
        }

        // 6. Crossroads at (12, 8)
        let _ = world.map.build_road(
            TileIndex::new(12, 8),
            transport_types::RoadBits::CROSSROADS,
            transport_types::RoadType::Paved,
            Some(company_id),
        );

        // 7. Branch connecting Oakwood town (x = 4, y = 4..=8)
        for y in 5..=7 {
            let _ = world.map.build_road(
                TileIndex::new(4, y),
                transport_types::RoadBits::Y,
                transport_types::RoadType::Standard,
                Some(company_id),
            );
        }
        let _ = world.map.build_road(
            TileIndex::new(4, 8),
            transport_types::RoadBits::new(transport_types::RoadBits::X.0 | transport_types::RoadBits::NE.0),
            transport_types::RoadType::Standard,
            Some(company_id),
        );
        let _ = world.map.build_road(
            TileIndex::new(4, 4),
            transport_types::RoadBits::SW,
            transport_types::RoadType::Standard,
            Some(company_id),
        );

        // 8. Branch connecting Pinecrest town (x = 21, y = 8..=13)
        for y in 9..=12 {
            let _ = world.map.build_road(
                TileIndex::new(21, y),
                transport_types::RoadBits::Y,
                transport_types::RoadType::Standard,
                Some(company_id),
            );
        }
        let _ = world.map.build_road(
            TileIndex::new(21, 8),
            transport_types::RoadBits::new(transport_types::RoadBits::X.0 | transport_types::RoadBits::SW.0),
            transport_types::RoadType::Standard,
            Some(company_id),
        );
        let _ = world.map.build_road(
            TileIndex::new(21, 13),
            transport_types::RoadBits::NE,
            transport_types::RoadType::Standard,
            Some(company_id),
        );

        // 9. Build road stops
        let st_bus_1_id = transport_types::StationID(1);
        let mut st_bus_1 = transport_world::Station::new(
            st_bus_1_id,
            "Oakwood Bus Terminal".into(),
            vec![TileIndex::new(4, 5)],
        );
        st_bus_1.company_id = Some(company_id);
        world.stations.insert(st_bus_1_id, st_bus_1);
        let _ = world.map.build_road_stop(TileIndex::new(4, 5), transport_types::RoadStopType::BusStop, st_bus_1_id, Some(company_id));

        let st_bus_2_id = transport_types::StationID(2);
        let mut st_bus_2 = transport_world::Station::new(
            st_bus_2_id,
            "Pinecrest Bus Depot".into(),
            vec![TileIndex::new(21, 12)],
        );
        st_bus_2.company_id = Some(company_id);
        world.stations.insert(st_bus_2_id, st_bus_2);
        let _ = world.map.build_road_stop(TileIndex::new(21, 12), transport_types::RoadStopType::BusStop, st_bus_2_id, Some(company_id));

        let st_truck_1_id = transport_types::StationID(3);
        let mut st_truck_1 = transport_world::Station::new(
            st_truck_1_id,
            "North Industrial Loading Bay".into(),
            vec![TileIndex::new(12, 4)],
        );
        st_truck_1.company_id = Some(company_id);
        world.stations.insert(st_truck_1_id, st_truck_1);
        let _ = world.map.build_road_stop(TileIndex::new(12, 4), transport_types::RoadStopType::TruckBay, st_truck_1_id, Some(company_id));

        let st_truck_2_id = transport_types::StationID(4);
        let mut st_truck_2 = transport_world::Station::new(
            st_truck_2_id,
            "South Valley Freight Bay".into(),
            vec![TileIndex::new(12, 14)],
        );
        st_truck_2.company_id = Some(company_id);
        world.stations.insert(st_truck_2_id, st_truck_2);
        let _ = world.map.build_road_stop(TileIndex::new(12, 14), transport_types::RoadStopType::TruckBay, st_truck_2_id, Some(company_id));

        world.rebuild_derived_indexes();

        // 10. Schedules
        let bus_orders = transport_types::OrderListID(1);
        world.order_lists.insert(
            bus_orders,
            vec![
                transport_types::OrderType::GoToStation {
                    station_id: st_bus_2_id,
                    conditions: None,
                },
                transport_types::OrderType::WaitTime(3),
                transport_types::OrderType::GoToStation {
                    station_id: st_bus_1_id,
                    conditions: None,
                },
                transport_types::OrderType::WaitTime(3),
            ],
        );

        let truck_orders = transport_types::OrderListID(2);
        world.order_lists.insert(
            truck_orders,
            vec![
                transport_types::OrderType::GoToStation {
                    station_id: st_truck_2_id,
                    conditions: None,
                },
                transport_types::OrderType::WaitTime(3),
                transport_types::OrderType::GoToStation {
                    station_id: st_truck_1_id,
                    conditions: None,
                },
                transport_types::OrderType::WaitTime(3),
            ],
        );

        // 11. Spawn Bus and Truck
        let vid_bus = transport_types::VehicleID(101);
        let mut veh_bus = transport_world::Vehicle::new(
            vid_bus,
            company_id,
            transport_types::EngineID(101),
            transport_types::enum_::VehicleKind::RoadVehicle,
            TileIndex::new(4, 5),
            bus_orders,
        );
        veh_bus.state = transport_types::VehicleState::Traveling;
        world.vehicles.insert(vid_bus, veh_bus);
        let bus_consist = transport_world::road::RoadVehicleConsist::new(
            vid_bus,
            transport_world::road::RoadVehicleDef::default_bus(),
        );
        world.road_vehicles.insert(vid_bus, bus_consist);

        let vid_truck = transport_types::VehicleID(102);
        let mut veh_truck = transport_world::Vehicle::new(
            vid_truck,
            company_id,
            transport_types::EngineID(102),
            transport_types::enum_::VehicleKind::RoadVehicle,
            TileIndex::new(12, 4),
            truck_orders,
        );
        veh_truck.state = transport_types::VehicleState::Traveling;
        world.vehicles.insert(vid_truck, veh_truck);
        let truck_consist = transport_world::road::RoadVehicleConsist::new(
            vid_truck,
            transport_world::road::RoadVehicleDef::default_truck(),
        );
        world.road_vehicles.insert(vid_truck, truck_consist);

        let scenario_def = ScenarioDefinition {
            title: "Trans-Valley Road Transit & Freight Corridor".into(),
            briefing: "Bus line connecting Oakwood and Pinecrest, and freight truck corridor operating through a central crossroad.".into(),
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

    /// Construct a dedicated aviation demonstration scenario with City Airport, Small Airfield, downtown Heliport, turboprop airliner, and VTOL rotorcraft.
    pub fn new_aviation_demo() -> Self {
        let map_size = transport_world::map::MapSize::new(28, 16);
        let mut sim = transport_sim::Simulator::new(map_size);

        let company_id = CompanyID(1);
        sim.world.companies.insert(
            company_id,
            transport_world::Company::new(
                company_id,
                "Skyline Regional Airways".into(),
                transport_types::Money(350_000),
                0x38BDF8,
            ),
        );
        sim.world.current_company_id = company_id;

        // Clear corridor
        for x in 1..=26 {
            for y in 1..=14 {
                if let Some(t) = sim.world.map.get_mut(TileIndex::new(x, y)) {
                    t.base.kind = transport_types::enum_::TileKind::Clear;
                }
            }
        }

        // Build CityAirport at (2, 2)
        let orig_res = sim.process_command(transport_sim::Command::BuildAirport {
            company_id,
            top_left: TileIndex::new(2, 2),
            airport_type: transport_types::AirportType::CityAirport,
        });
        let (orig_apt_id, orig_station_id) = match orig_res {
            transport_sim::CommandResult::Success(transport_sim::CommandSuccess::AirportBuilt {
                airport_id,
                station_id,
            }) => (airport_id, station_id),
            _ => panic!("Failed to build origin airport"),
        };

        // Build SmallAirfield at (21, 2)
        let dest_res = sim.process_command(transport_sim::Command::BuildAirport {
            company_id,
            top_left: TileIndex::new(21, 2),
            airport_type: transport_types::AirportType::SmallAirfield,
        });
        let (_dest_apt_id, dest_station_id) = match dest_res {
            transport_sim::CommandResult::Success(transport_sim::CommandSuccess::AirportBuilt {
                airport_id,
                station_id,
            }) => (airport_id, station_id),
            _ => panic!("Failed to build destination airport"),
        };

        // Build Heliport at (13, 11)
        let heli_res = sim.process_command(transport_sim::Command::BuildAirport {
            company_id,
            top_left: TileIndex::new(13, 11),
            airport_type: transport_types::AirportType::Heliport,
        });
        let (heli_apt_id, heli_station_id) = match heli_res {
            transport_sim::CommandResult::Success(transport_sim::CommandSuccess::AirportBuilt {
                airport_id,
                station_id,
            }) => (airport_id, station_id),
            _ => panic!("Failed to build heliport"),
        };

        // Purchase SmallPropeller at origin
        let prop_vid = match sim.process_command(transport_sim::Command::PurchaseAircraft {
            company_id,
            airport_id: orig_apt_id,
            aircraft_type: transport_types::AircraftType::SmallPropeller,
        }) {
            transport_sim::CommandResult::Success(transport_sim::CommandSuccess::AircraftPurchased(vid)) => vid,
            _ => panic!("Failed to purchase plane"),
        };

        // Purchase Helicopter at Heliport
        let heli_vid = match sim.process_command(transport_sim::Command::PurchaseAircraft {
            company_id,
            airport_id: heli_apt_id,
            aircraft_type: transport_types::AircraftType::Helicopter,
        }) {
            transport_sim::CommandResult::Success(transport_sim::CommandSuccess::AircraftPurchased(vid)) => vid,
            _ => panic!("Failed to purchase helicopter"),
        };

        // Orders for Plane: fly between City Airport and Small Airfield
        let ord_list_plane = match sim.process_command(transport_sim::Command::CreateOrderList {}) {
            transport_sim::CommandResult::Success(transport_sim::CommandSuccess::OrderListCreated(id)) => id,
            _ => panic!("Failed to create order list"),
        };
        let _ = sim.process_command(transport_sim::Command::AddOrderToList {
            order_list_id: ord_list_plane,
            order: transport_types::enum_::OrderType::GoToStation {
                station_id: dest_station_id,
                conditions: None,
            },
        });
        let _ = sim.process_command(transport_sim::Command::AddOrderToList {
            order_list_id: ord_list_plane,
            order: transport_types::enum_::OrderType::GoToStation {
                station_id: orig_station_id,
                conditions: None,
            },
        });
        if let Some(v) = sim.world.vehicles.get_mut(&prop_vid) {
            v.orders = ord_list_plane;
            v.current_order = Some(transport_types::OrderIndex(0));
        }

        // Orders for Helicopter: fly between Heliport and City Airport
        let ord_list_heli = match sim.process_command(transport_sim::Command::CreateOrderList {}) {
            transport_sim::CommandResult::Success(transport_sim::CommandSuccess::OrderListCreated(id)) => id,
            _ => panic!("Failed to create order list"),
        };
        let _ = sim.process_command(transport_sim::Command::AddOrderToList {
            order_list_id: ord_list_heli,
            order: transport_types::enum_::OrderType::GoToStation {
                station_id: orig_station_id,
                conditions: None,
            },
        });
        let _ = sim.process_command(transport_sim::Command::AddOrderToList {
            order_list_id: ord_list_heli,
            order: transport_types::enum_::OrderType::GoToStation {
                station_id: heli_station_id,
                conditions: None,
            },
        });
        if let Some(v) = sim.world.vehicles.get_mut(&heli_vid) {
            v.orders = ord_list_heli;
            v.current_order = Some(transport_types::OrderIndex(0));
        }

        let world = sim.world;
        let scenario_def = ScenarioDefinition {
            title: "Skyline Regional Aviation Network".into(),
            briefing: "Passenger turboprop shuttling between City Airport & Regional Airfield, with downtown Heliport VTOL service.".into(),
            ..Default::default()
        };

        let ledger = CompanyLedger::new(company_id, world.tick.0);
        let telemetry = TelemetryEngine::new();
        let scenario = ScenarioController::new(scenario_def);

        let mut camera = Camera::new(800.0, 600.0, transport_render::ProjectionMode::Isometric);
        camera.offset = transport_render::Vec2::new(14.0 * camera.tile_width, 8.0 * camera.tile_height);
        let cursor = TileIndex::new(14, 8);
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

    /// Construct a scenic multimodal showcase scenario featuring grass hills, pine forests, lakeshore, town, trains, buses, and an airfield.
    pub fn new_scenic_showcase() -> Self {
        let map_size = transport_world::map::MapSize::new(32, 32);
        let mut sim = transport_sim::Simulator::new(map_size);

        let company_id = CompanyID(1);
        sim.world.companies.insert(
            company_id,
            transport_world::Company::new(
                company_id,
                "Scenic Valley Transport".into(),
                transport_types::Money(500_000),
                0x38BDF8,
            ),
        );
        sim.world.current_company_id = company_id;

        // 1. Terrain sculpting: rolling hills, serene lake and natural river
        let mut vertex_h = [[1i16; 33]; 33];

        let lcx = 8.0f32;
        let lcy = 22.0f32;
        let lr = 4.5f32;

        for (y, row) in vertex_h.iter_mut().enumerate() {
            for (x, h) in row.iter_mut().enumerate() {
                let dl = ((x as f32 - lcx).powi(2) + (y as f32 - lcy).powi(2)).sqrt();
                let dx = (x as i32 - 8).abs();
                let in_river = (y == 23 && dx <= 3) || (y == 24 && dx <= 2) || (y >= 25 && dx <= 1);

                if dl <= lr || in_river {
                    *h = 0;
                } else {
                    // Scenic zoning:
                    // 1. Pine Valley town & rail corridor: level plain at height 1
                    if (6..=13).contains(&y) && (3..=25).contains(&x) {
                        *h = 1;
                    } else if (17..=22).contains(&y) && (19..=25).contains(&x) {
                        // Regional Airfield terrace at height 2
                        *h = 2;
                    } else if x + y > 38 || (x >= 24 && y <= 8) || (y <= 4 && x >= 15) {
                        *h = 3;
                    } else if x + y > 27 || x >= 18 || y <= 5 {
                        *h = 2;
                    } else {
                        *h = 1;
                    }
                }
            }
        }

        // Iterative relaxation pass: enforce OpenTTD slope continuity (|Δz| <= 1 everywhere)
        let mut changed = true;
        while changed {
            changed = false;
            for y in 0..33 {
                for x in 0..33 {
                    if vertex_h[y][x] == 0 {
                        continue;
                    }
                    let mut min_nbr = i16::MAX;
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            if dx == 0 && dy == 0 {
                                continue;
                            }
                            let nx = x as i32 + dx;
                            let ny = y as i32 + dy;
                            if (0..33).contains(&nx) && (0..33).contains(&ny) {
                                min_nbr = min_nbr.min(vertex_h[ny as usize][nx as usize]);
                            }
                        }
                    }
                    if vertex_h[y][x] > min_nbr + 1 {
                        vertex_h[y][x] = min_nbr + 1;
                        changed = true;
                    }
                }
            }
        }

        for y in 0..32 {
            for x in 0..32 {
                let t = TileIndex::new(x as u16, y as u16);
                if let Some(tile) = sim.world.map.get_mut(t) {
                    let z_n = vertex_h[y][x];
                    let z_w = vertex_h[y][x + 1];
                    let z_e = vertex_h[y + 1][x];
                    let z_s = vertex_h[y + 1][x + 1];
                    let min_z = z_n.min(z_w).min(z_e).min(z_s);

                    tile.base.height = z_n;
                    if min_z == 0 {
                        tile.base.kind = transport_types::enum_::TileKind::Water;
                    } else {
                        tile.base.kind = transport_types::enum_::TileKind::Grass;
                    }
                }
            }
        }

        // 2. Plant lush forests and groves
        for y in 1..31 {
            for x in 1..31 {
                let t = TileIndex::new(x, y);
                if let Some(tile) = sim.world.map.get_mut(t) {
                    if tile.base.kind == transport_types::enum_::TileKind::Grass {
                        let is_ridge = tile.base.height >= 2 && x >= 20;
                        let is_lakeside = (x as i32 - 12).pow(2) + (y as i32 - 20).pow(2) < 20;
                        let is_scattered = (x * 7 + y * 13) % 19 == 0;

                        if is_ridge || is_lakeside || is_scattered {
                            tile.base.kind = transport_types::enum_::TileKind::Trees;
                        }
                    }
                }
            }
        }

        // 3. Town: Pine Valley (Houses around (12, 8))
        let town_id = transport_types::TownID(1);
        let mut town = transport_world::town::Town::new(town_id, "Pine Valley".into(), TileIndex::new(12, 8));
        town.census_population = 240;

        for (i, &(dx, dy)) in [
            (11, 7), (12, 7), (13, 7),
            (11, 8),          (13, 8),
            (11, 9), (12, 9), (13, 9),
        ].iter().enumerate() {
            let t = TileIndex::new(dx, dy);
            if let Some(tile) = sim.world.map.get_mut(t) {
                tile.base.kind = transport_types::enum_::TileKind::House;
            }
            let b_id = transport_types::BuildingID(i as u32 + 1);
            let bldg = transport_world::town::Building::new(
                b_id,
                town_id,
                t,
                if i % 2 == 0 {
                    transport_world::town::BuildingKind::Residential
                } else {
                    transport_world::town::BuildingKind::Commercial
                },
                20,
            );
            sim.world.buildings.insert(b_id, bldg);
            town.building_ids.push(b_id);
        }
        sim.world.towns.insert(town_id, town);

        // 4. Railway line (Track X along y = 11 from x = 4 to x = 24)
        for x in 4..=24 {
            let t = TileIndex::new(x, 11);
            let _ = sim.world.map.build_rail(
                t,
                transport_types::Track::X,
                transport_types::RailType::Normal,
                Some(company_id),
            );
        }

        let station_id = transport_types::StationID(1);
        let station = transport_world::Station::new(
            station_id,
            "Pine Valley Central".into(),
            vec![TileIndex::new(12, 11), TileIndex::new(13, 11)],
        );
        sim.world.stations.insert(station_id, station);
        sim.world.tile_to_station.insert(TileIndex::new(12, 11), station_id);
        sim.world.tile_to_station.insert(TileIndex::new(13, 11), station_id);

        // Spawn a passenger train on the tracks
        let train_orders = match sim.process_command(transport_sim::Command::CreateOrderList {}) {
            transport_sim::CommandResult::Success(transport_sim::CommandSuccess::OrderListCreated(id)) => id,
            _ => transport_types::OrderListID(1),
        };
        let vid = transport_types::VehicleID(1);
        let mut veh = transport_world::Vehicle::new(
            vid,
            company_id,
            transport_types::EngineID(1),
            transport_types::enum_::VehicleKind::Train,
            TileIndex::new(16, 11),
            train_orders,
        );
        veh.state = transport_types::VehicleState::Traveling;
        sim.world.vehicles.insert(vid, veh);

        let mut consist = transport_world::train::TrainConsist::new(
            vid,
            transport_world::train::TrainEngineDef::default_diesel(),
            TileIndex::new(16, 11),
            transport_types::Track::X,
        );
        consist.wagons.push(transport_world::train::TrainWagon::new(
            transport_world::train::TrainWagonDef::passenger_coach(),
            TileIndex::new(15, 11),
            transport_types::Track::X,
        ));
        consist.wagons.push(transport_world::train::TrainWagon::new(
            transport_world::train::TrainWagonDef::passenger_coach(),
            TileIndex::new(14, 11),
            transport_types::Track::X,
        ));
        sim.world.train_consists.insert(vid, consist);

        // 5. Road corridor connecting town to the south
        for y in 9..=16 {
            let t = TileIndex::new(10, y);
            let _ = sim.world.map.build_road(
                t,
                transport_types::RoadBits::Y,
                transport_types::RoadType::Paved,
                Some(company_id),
            );
        }

        // Spawn a passenger bus
        let bus_vid = transport_types::VehicleID(2);
        let mut bus_veh = transport_world::Vehicle::new(
            bus_vid,
            company_id,
            transport_types::EngineID(101),
            transport_types::enum_::VehicleKind::RoadVehicle,
            TileIndex::new(10, 12),
            train_orders,
        );
        bus_veh.state = transport_types::VehicleState::Traveling;
        sim.world.vehicles.insert(bus_vid, bus_veh);
        let bus_consist = transport_world::road::RoadVehicleConsist::new(
            bus_vid,
            transport_world::road::RoadVehicleDef::default_bus(),
        );
        sim.world.road_vehicles.insert(bus_vid, bus_consist);

        // 6. Passenger ferry cruising across the lake
        let ferry_vid = transport_types::VehicleID(3);
        let mut ferry_veh = transport_world::Vehicle::new(
            ferry_vid,
            company_id,
            transport_types::EngineID(301),
            transport_types::enum_::VehicleKind::Ship,
            TileIndex::new(8, 20),
            train_orders,
        );
        ferry_veh.state = transport_types::VehicleState::Traveling;
        sim.world.vehicles.insert(ferry_vid, ferry_veh);

        // 7. Regional Small Airfield in the south-east (x: 20..24, y: 18..21)
        if let transport_sim::CommandResult::Success(transport_sim::CommandSuccess::AirportBuilt {
            airport_id,
            ..
        }) = sim.process_command(transport_sim::Command::BuildAirport {
            company_id,
            top_left: TileIndex::new(20, 18),
            airport_type: transport_types::AirportType::SmallAirfield,
        }) {
            let _ = sim.process_command(transport_sim::Command::PurchaseAircraft {
                company_id,
                airport_id,
                aircraft_type: transport_types::AircraftType::SmallPropeller,
            });
        }

        sim.world.rebuild_derived_indexes();

        let world = sim.world;
        let scenario_def = ScenarioDefinition {
            title: "Scenic Pine Valley Multimodal Corridor".into(),
            briefing: "Rolling hills, dense pine forests, lakeside ferry dock, mainline passenger rail, and regional airfield.".into(),
            ..Default::default()
        };

        let ledger = CompanyLedger::new(company_id, world.tick.0);
        let telemetry = TelemetryEngine::new();
        let scenario = ScenarioController::new(scenario_def);

        let mut camera = Camera::new(1600.0, 1000.0, transport_render::ProjectionMode::Isometric);
        let center = camera.world_to_screen(TileIndex::new(16, 16), (8, 8), 0);
        camera.offset = transport_render::Vec2::new(center.x - 800.0, center.y - 500.0);
        let cursor = TileIndex::new(12, 11);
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

        // Task 9: snapshot the company's balance before the tick. Cargo
        // delivery revenue is credited straight to `company.money` inside
        // `Simulator::tick()`'s automatic cargo-transfer step with no
        // separate reporting channel (no event, no return value -- see the
        // Task 9 report), so it has to be recovered by subtraction below.
        let balance_before = sim
            .world
            .companies
            .get(&self.company_id)
            .map(|c| c.money)
            .unwrap_or(transport_types::Money::ZERO);

        sim.tick();
        self.world = sim.world;

        let next_tick = self.world.tick.0;

        // Advance ledger tick
        self.ledger.tick_advance(next_tick);

        // Task 9: recompute the exact running-cost and infrastructure-
        // maintenance charges `Simulator::tick()` just applied, using the
        // same shared pure helpers it calls internally
        // (`transport_sim::running_costs`), and record them into the ledger
        // under their real categories. Both helpers return an empty `Vec`
        // outside a `TICKS_PER_PERIOD` boundary, so this is a no-op on most
        // ticks; on a boundary tick it recomputes -- not guesses -- the
        // identical total already subtracted from `company.money`, since it
        // is the very same function called against the very same (post-
        // tick) world state.
        let running_cost_total: i64 =
            transport_sim::running_costs::periodic_running_costs(&self.world, self.world.tick)
                .into_iter()
                .filter(|(company_id, _)| *company_id == self.company_id)
                .fold(0i64, |acc, (_, amount)| acc.saturating_add(amount.0));
        if running_cost_total != 0 {
            self.ledger
                .record_transaction(FinancialCategory::VehicleRunning, running_cost_total);
        }

        let maintenance_total: i64 = transport_sim::running_costs::periodic_infrastructure_maintenance(
            &self.world,
            self.world.tick,
        )
        .into_iter()
        .filter(|(company_id, _)| *company_id == self.company_id)
        .fold(0i64, |acc, (_, amount)| acc.saturating_add(amount.0));
        if maintenance_total != 0 {
            self.ledger.record_transaction(
                FinancialCategory::InfrastructureMaintenance,
                maintenance_total,
            );
        }

        // Running costs and maintenance (just recorded above) are the only
        // other automatic movements of `company.money` during a tick besides
        // cargo delivery revenue, so the residual balance delta -- after
        // adding back what was just charged -- is exactly this tick's
        // delivery revenue.
        let balance_after = self
            .world
            .companies
            .get(&self.company_id)
            .map(|c| c.money)
            .unwrap_or(transport_types::Money::ZERO);
        let revenue = balance_after
            .0
            .saturating_sub(balance_before.0)
            .saturating_add(running_cost_total)
            .saturating_add(maintenance_total);
        if revenue > 0 {
            self.ledger
                .record_transaction(FinancialCategory::CargoFreight, revenue);
        }

        // Scenario objective tracking (unrelated to the ledger): advance the
        // cargo-delivered objective on the same cadence this used before.
        if next_tick % 30 == 0 && !self.world.vehicles.is_empty() {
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

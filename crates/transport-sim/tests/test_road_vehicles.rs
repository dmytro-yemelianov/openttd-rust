use transport_sim::{Command, CommandFailure, CommandResult, CommandSuccess, Simulator, TICKS_PER_MONTH};
use transport_types::enum_::{IndustryType, OrderType, VehicleKind};
use transport_types::road::{RoadBits, RoadBorder, RoadStopType, RoadType};
use transport_types::unit::{CargoAmount, Money};
use transport_types::{
    CargoType, CompanyID, EngineID, IndustryID, RailType, StationID, TileIndex, Track, TownID,
};
use transport_world::industry::Industry;
use transport_world::map::MapSize;
use transport_world::town::Town;
use transport_world::{Company, Station};
use transport_sim::solvers::road_path::{RoadPathResult, RoadPathSolver};

fn unwrap_success(result: CommandResult) -> CommandSuccess {
    match result {
        CommandResult::Success(s) => s,
        CommandResult::Failure(f) => panic!("Command failed: {f:?}"),
    }
}

#[test]
fn test_road_construction_and_stops() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Roadways Ltd".into(), Money(50_000), 0x00FF00),
    );

    // 1. Build road along X-axis: (10, 10) to (14, 10)
    for x in 10..=14 {
        let res = unwrap_success(sim.process_command(Command::BuildRoad {
            company_id,
            tile: TileIndex::new(x, 10),
            road_bits: RoadBits::X,
            road_type: RoadType::Standard,
        }));
        match res {
            CommandSuccess::RoadBuilt { tile, road_bits } => {
                assert_eq!(tile, TileIndex::new(x, 10));
                assert_eq!(road_bits, RoadBits::X);
            }
            other => panic!("Expected RoadBuilt, got {other:?}"),
        }
    }

    // 2. Crossroad at (12, 10): Overlay RoadBits::Y
    let res = unwrap_success(sim.process_command(Command::BuildRoad {
        company_id,
        tile: TileIndex::new(12, 10),
        road_bits: RoadBits::Y,
        road_type: RoadType::Standard,
    }));
    match res {
        CommandSuccess::RoadBuilt { tile, road_bits } => {
            assert_eq!(tile, TileIndex::new(12, 10));
            assert_eq!(road_bits, RoadBits::CROSSROADS);
        }
        other => panic!("Expected Crossroads RoadBuilt, got {other:?}"),
    }

    // 3. Build a Bus Stop at (10, 10)
    let res = unwrap_success(sim.process_command(Command::BuildRoadStop {
        company_id,
        tile: TileIndex::new(10, 10),
        stop_type: RoadStopType::BusStop,
    }));
    let bus_station_id = match res {
        CommandSuccess::RoadStopBuilt { tile, station_id, stop_type } => {
            assert_eq!(tile, TileIndex::new(10, 10));
            assert_eq!(stop_type, RoadStopType::BusStop);
            station_id
        }
        other => panic!("Expected RoadStopBuilt, got {other:?}"),
    };

    // 4. Build a Truck Bay at (14, 10)
    let res = unwrap_success(sim.process_command(Command::BuildRoadStop {
        company_id,
        tile: TileIndex::new(14, 10),
        stop_type: RoadStopType::TruckBay,
    }));
    let truck_station_id = match res {
        CommandSuccess::RoadStopBuilt { tile, station_id, stop_type } => {
            assert_eq!(tile, TileIndex::new(14, 10));
            assert_eq!(stop_type, RoadStopType::TruckBay);
            station_id
        }
        other => panic!("Expected RoadStopBuilt, got {other:?}"),
    };

    // Verify world station lookup and map metadata
    assert_ne!(bus_station_id, truck_station_id);
    assert_eq!(
        sim.world.get_station_at_tile(&TileIndex::new(10, 10)).map(|s| s.id),
        Some(bus_station_id)
    );
    assert_eq!(
        sim.world.get_station_at_tile(&TileIndex::new(14, 10)).map(|s| s.id),
        Some(truck_station_id)
    );

    let info_bus = sim.world.map.get_road_info(TileIndex::new(10, 10)).unwrap();
    assert_eq!(info_bus.stop_type, RoadStopType::BusStop);
    assert_eq!(info_bus.station_id, Some(bus_station_id));

    let info_truck = sim.world.map.get_road_info(TileIndex::new(14, 10)).unwrap();
    assert_eq!(info_truck.stop_type, RoadStopType::TruckBay);
    assert_eq!(info_truck.station_id, Some(truck_station_id));

    // 5. Remove a road segment at (13, 10)
    let res = unwrap_success(sim.process_command(Command::RemoveRoad {
        company_id,
        tile: TileIndex::new(13, 10),
        road_bits: RoadBits::X,
    }));
    match res {
        CommandSuccess::RoadRemoved { tile, road_bits } => {
            assert_eq!(tile, TileIndex::new(13, 10));
            assert_eq!(road_bits, RoadBits::empty());
        }
        other => panic!("Expected RoadRemoved, got {other:?}"),
    }
    assert!(sim.world.map.get_road_info(TileIndex::new(13, 10)).is_none());
}

#[test]
fn test_road_pathfinder_turns_and_reachability() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Pathfinder Co".into(), Money(50_000), 0x00FF00),
    );

    // Build an L-shaped road:
    // (5, 5) RoadBits::X (exit SE to (6, 5))
    // (6, 5) Corner: NW and SW (entry NW from (5, 5), exit SW to (6, 6))
    // (6, 6) RoadBits::Y (entry NE from (6, 5), exit SW to (6, 7))
    // (6, 7) RoadBits::Y (entry NE from (6, 6))
    let corner_bits = RoadBits::new(RoadBorder::NorthWest.to_bit() | RoadBorder::SouthWest.to_bit());

    unwrap_success(sim.process_command(Command::BuildRoad {
        company_id,
        tile: TileIndex::new(5, 5),
        road_bits: RoadBits::X,
        road_type: RoadType::Standard,
    }));
    unwrap_success(sim.process_command(Command::BuildRoad {
        company_id,
        tile: TileIndex::new(6, 5),
        road_bits: corner_bits,
        road_type: RoadType::Standard,
    }));
    unwrap_success(sim.process_command(Command::BuildRoad {
        company_id,
        tile: TileIndex::new(6, 6),
        road_bits: RoadBits::Y,
        road_type: RoadType::Standard,
    }));
    unwrap_success(sim.process_command(Command::BuildRoad {
        company_id,
        tile: TileIndex::new(6, 7),
        road_bits: RoadBits::Y,
        road_type: RoadType::Standard,
    }));

    let solver = RoadPathSolver::default();

    // 1. Path from (5, 5) to (6, 7)
    let res = solver.find_path(&sim.world.map, TileIndex::new(5, 5), TileIndex::new(6, 7));
    match res {
        RoadPathResult::Found(path) => {
            assert_eq!(
                path,
                vec![
                    TileIndex::new(5, 5),
                    TileIndex::new(6, 5),
                    TileIndex::new(6, 6),
                    TileIndex::new(6, 7),
                ]
            );
        }
        other => panic!("Expected path found, got {other:?}"),
    }

    // 2. Reverse path from (6, 7) to (5, 5)
    let res_rev = solver.find_path(&sim.world.map, TileIndex::new(6, 7), TileIndex::new(5, 5));
    match res_rev {
        RoadPathResult::Found(path) => {
            assert_eq!(
                path,
                vec![
                    TileIndex::new(6, 7),
                    TileIndex::new(6, 6),
                    TileIndex::new(6, 5),
                    TileIndex::new(5, 5),
                ]
            );
        }
        other => panic!("Expected reverse path found, got {other:?}"),
    }

    // 3. Unreachable target (disconnected grass tile at (10, 10))
    let res_unreachable = solver.find_path(&sim.world.map, TileIndex::new(5, 5), TileIndex::new(10, 10));
    assert_eq!(res_unreachable, RoadPathResult::Unreachable);
}

#[test]
fn test_passenger_bus_service_between_towns() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    let initial_money = Money(100_000);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Transit Authority".into(), initial_money, 0x0000FF),
    );

    // 1. Create two towns:
    // Town 1 at (10, 10)
    let mut town1 = Town::new(TownID(1), "Meadowbrook".into(), TileIndex::new(10, 10));
    town1.census_population = 160;
    sim.world.towns.insert(TownID(1), town1);

    // Town 2 at (14, 10)
    let mut town2 = Town::new(TownID(2), "Sunnyside".into(), TileIndex::new(14, 10));
    town2.census_population = 160;
    sim.world.towns.insert(TownID(2), town2);

    // 2. Build road network connecting (10, 10) to (14, 10)
    for x in 10..=14 {
        unwrap_success(sim.process_command(Command::BuildRoad {
            company_id,
            tile: TileIndex::new(x, 10),
            road_bits: RoadBits::X,
            road_type: RoadType::Standard,
        }));
    }

    // 3. Build Bus Stops at (10, 10) and (14, 10)
    let r_stop1 = unwrap_success(sim.process_command(Command::BuildRoadStop {
        company_id,
        tile: TileIndex::new(10, 10),
        stop_type: RoadStopType::BusStop,
    }));
    let stop1_id = match r_stop1 {
        CommandSuccess::RoadStopBuilt { station_id, .. } => station_id,
        _ => panic!("Expected RoadStopBuilt"),
    };

    let r_stop2 = unwrap_success(sim.process_command(Command::BuildRoadStop {
        company_id,
        tile: TileIndex::new(14, 10),
        stop_type: RoadStopType::BusStop,
    }));
    let stop2_id = match r_stop2 {
        CommandSuccess::RoadStopBuilt { station_id, .. } => station_id,
        _ => panic!("Expected RoadStopBuilt"),
    };

    // 4. Create Order List: GoToStation(stop1), GoToStation(stop2)
    let r_order_list = unwrap_success(sim.process_command(Command::CreateOrderList {}));
    let order_list_id = match r_order_list {
        CommandSuccess::OrderListCreated(id) => id,
        _ => panic!("Expected OrderListCreated"),
    };

    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id,
        order: OrderType::GoToStation {
            station_id: stop1_id,
            conditions: None,
        },
    }));
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id,
        order: OrderType::GoToStation {
            station_id: stop2_id,
            conditions: None,
        },
    }));

    // 5. Purchase Passenger Bus at (10, 10)
    let r_bus = unwrap_success(sim.process_command(Command::PurchaseVehicle {
        company_id,
        engine_id: EngineID(101), // Default bus
        kind: VehicleKind::RoadVehicle,
        position: TileIndex::new(10, 10),
        order_list_id,
    }));
    let bus_id = match r_bus {
        CommandSuccess::VehiclePurchased(id) => id,
        _ => panic!("Expected VehiclePurchased"),
    };

    assert!(sim.world.road_vehicles.contains_key(&bus_id));

    // 6. Run monthly cycle to generate town passengers
    sim.process_monthly_industry_cycle();

    let station1 = sim.world.stations.get(&stop1_id).unwrap();
    let waiting_passengers = station1
        .get_goods(CargoType::PASSENGERS)
        .map(|g| g.amount.0)
        .unwrap_or(0);
    assert!(
        waiting_passengers > 0,
        "Station 1 must have captured town passengers"
    );

    // 7. Advance ticks to simulate bus journey and passenger delivery
    let money_before_transport = sim.world.companies.get(&company_id).unwrap().money;

    for _ in 0..20 {
        sim.tick();
    }

    let bus = sim.world.vehicles.get(&bus_id).unwrap();
    let consist = sim.world.road_vehicles.get(&bus_id).unwrap();

    // Verify bus has moved along the road or has active speed
    assert!(bus.position.x >= 10 && bus.position.x <= 14);
    assert_eq!(bus.position.y, 10);
    assert_eq!(consist.def.capacity, CargoAmount(31));

    // Let the bus complete trips back and forth
    for _ in 0..500 {
        sim.tick();
    }

    let money_after_transport = sim.world.companies.get(&company_id).unwrap().money;
    assert!(
        money_after_transport > money_before_transport,
        "Company should earn passenger revenue from bus service"
    );
}

#[test]
fn test_freight_truck_cargo_delivery() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    let initial_money = Money(100_000);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Freightways".into(), initial_money, 0xFF9900),
    );

    // 1. Create a Coal Mine at (10, 10), footprint (2, 2)
    let mine_id = IndustryID(1);
    let coal_mine = Industry::new(
        mine_id,
        "Redstone Coal Mine".into(),
        IndustryType::CoalMine,
        TileIndex::new(10, 10),
        (2, 2),
        None,
    );
    sim.world.add_industry(coal_mine);

    // 2. Build road network connecting (12, 10) to (16, 10)
    for x in 12..=16 {
        unwrap_success(sim.process_command(Command::BuildRoad {
            company_id,
            tile: TileIndex::new(x, 10),
            road_bits: RoadBits::X,
            road_type: RoadType::Standard,
        }));
    }

    // 3. Build Truck Bay at (12, 10) covering Coal Mine (distance <= 3)
    let r_bay1 = unwrap_success(sim.process_command(Command::BuildRoadStop {
        company_id,
        tile: TileIndex::new(12, 10),
        stop_type: RoadStopType::TruckBay,
    }));
    let bay1_id = match r_bay1 {
        CommandSuccess::RoadStopBuilt { station_id, .. } => station_id,
        _ => panic!("Expected RoadStopBuilt"),
    };

    // 4. Build receiving Truck Bay at (16, 10)
    let r_bay2 = unwrap_success(sim.process_command(Command::BuildRoadStop {
        company_id,
        tile: TileIndex::new(16, 10),
        stop_type: RoadStopType::TruckBay,
    }));
    let bay2_id = match r_bay2 {
        CommandSuccess::RoadStopBuilt { station_id, .. } => station_id,
        _ => panic!("Expected RoadStopBuilt"),
    };

    // 5. Create Order List for Truck: Bay 1 -> Bay 2
    let r_order_list = unwrap_success(sim.process_command(Command::CreateOrderList {}));
    let order_list_id = match r_order_list {
        CommandSuccess::OrderListCreated(id) => id,
        _ => panic!("Expected OrderListCreated"),
    };

    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id,
        order: OrderType::GoToStation {
            station_id: bay1_id,
            conditions: None,
        },
    }));
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id,
        order: OrderType::GoToStation {
            station_id: bay2_id,
            conditions: None,
        },
    }));

    // 6. Purchase Freight Truck at (12, 10)
    let r_truck = unwrap_success(sim.process_command(Command::PurchaseVehicle {
        company_id,
        engine_id: EngineID(102), // Default freight truck
        kind: VehicleKind::RoadVehicle,
        position: TileIndex::new(12, 10),
        order_list_id,
    }));
    let truck_id = match r_truck {
        CommandSuccess::VehiclePurchased(id) => id,
        _ => panic!("Expected VehiclePurchased"),
    };
    assert!(sim.world.road_vehicles.contains_key(&truck_id));

    // 7. Advance full monthly cycle to generate coal at bay 1
    for _ in 0..TICKS_PER_MONTH {
        sim.tick();
    }

    let bay1 = sim.world.stations.get(&bay1_id).unwrap();
    let waiting_coal = bay1
        .get_goods(CargoType::COAL)
        .map(|g| g.amount.0)
        .unwrap_or(0);
    assert!(waiting_coal > 0, "Bay 1 must capture coal from mine");

    let money_before_haul = sim.world.companies.get(&company_id).unwrap().money;

    // 8. Run simulation for multiple ticks allowing truck to load and deliver
    for _ in 0..600 {
        sim.tick();
    }

    let money_after_haul = sim.world.companies.get(&company_id).unwrap().money;
    assert!(
        money_after_haul > money_before_haul,
        "Company should earn revenue from coal freight transport"
    );

    let bay2 = sim.world.stations.get(&bay2_id).unwrap();
    let delivered_coal = bay2
        .get_goods(CargoType::COAL)
        .map(|g| g.delivered_since_last_visit.0)
        .unwrap_or(0);
    assert!(
        delivered_coal > 0,
        "Coal should have been delivered to destination truck bay"
    );
}

/// Regression for Task 7d, Defect 3: `Simulator::process_command_unified`'s
/// `Command::BuildRoadStop` arm mutated a `Station` -- either appending the
/// new tile to an existing nearby station's tile list, or allocating and
/// inserting a brand-new `Station` -- BEFORE calling `Map::build_road_stop`
/// to find out whether the placement was even valid. A placement that
/// ultimately failed (wrong terrain under the tile) therefore still left
/// that mutation behind, violating `memory/safeguards.md` section 4 ("Failed
/// commands must mutate zero state"). Fixed by reordering so nothing is
/// written to `self.world.stations` (or charged) until `Map::build_road_stop`
/// confirms success.
#[test]
fn test_build_road_stop_rejected_placement_does_not_mutate_an_existing_station() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Rejected Stops Ltd".into(), Money(50_000), 0x00FF00),
    );

    // 1. Successfully build one road stop at (10, 10) -- default tile kind
    // is Clear, one of `Map::build_road_stop`'s accepted kinds.
    let r1 = unwrap_success(sim.process_command(Command::BuildRoadStop {
        company_id,
        tile: TileIndex::new(10, 10),
        stop_type: RoadStopType::BusStop,
    }));
    let station_id = match r1 {
        CommandSuccess::RoadStopBuilt { station_id, .. } => station_id,
        other => panic!("Expected RoadStopBuilt, got {other:?}"),
    };
    let tiles_before = sim.world.stations[&station_id].tiles.clone();
    let money_before = sim.world.companies[&company_id].money;
    let station_count_before = sim.world.stations.len();

    // 2. Lay rail track at an adjacent tile (11, 10) -- within the "nearby"
    // dx<=2, dy<=2 radius of the existing station's tile, but `TileKind::Rail`
    // is not one of `Map::build_road_stop`'s accepted kinds (Road, Clear,
    // Grass), so the placement must fail.
    sim.world
        .map
        .build_rail(TileIndex::new(11, 10), Track::X, RailType::Normal, Some(company_id))
        .unwrap();

    let result = sim.process_command(Command::BuildRoadStop {
        company_id,
        tile: TileIndex::new(11, 10),
        stop_type: RoadStopType::BusStop,
    });
    assert!(
        matches!(result, CommandResult::Failure(CommandFailure::InvalidPlacement(_))),
        "expected an InvalidPlacement failure, got {result:?}"
    );

    // Nothing must have moved: no new station, the existing station's tile
    // list untouched, the company's balance untouched, and the failing tile
    // not registered anywhere.
    assert_eq!(
        sim.world.stations.len(),
        station_count_before,
        "a rejected placement must not create a new station entity"
    );
    assert_eq!(
        sim.world.stations[&station_id].tiles, tiles_before,
        "a rejected placement must not append the failing tile to an existing \
         nearby station's tile list -- under the defect this mutation happened \
         before `Map::build_road_stop` was even called, so it survived the \
         later failure"
    );
    assert_eq!(
        sim.world.companies[&company_id].money, money_before,
        "a rejected BuildRoadStop must leave the company's balance EXACTLY unchanged"
    );
    assert!(
        !sim.world.tile_to_station.contains_key(&TileIndex::new(11, 10)),
        "the failing tile must not be registered in tile_to_station"
    );
}

/// Regression for Task 7d, Defect 4: `Simulator::process_command_unified`'s
/// `Command::BuildRoadStop` arm searched for an existing nearby station to
/// attach to by iterating `self.world.stations` -- a `HashMap` -- and taking
/// the FIRST match it encountered. `memory/safeguards.md` section 1
/// explicitly forbids letting `HashMap` iteration order drive a simulation
/// outcome: with several equally-"nearby" candidate stations, which one won
/// depended on hash bucket layout, which differs between `HashMap` instances
/// (`std`'s default hasher is randomly seeded per instance). Fixed by
/// collecting every nearby candidate, sorting by `StationID`, and always
/// picking the lowest.
///
/// To make this meaningful rather than accidentally passing: six candidate
/// stations, all owned by the same company and all within the dx<=2/dy<=2
/// "nearby" radius of the target tile, are given deliberately unsorted,
/// non-contiguous `StationID`s (40, 3, 27, 11, 8, 19 -- the lowest, 3, is
/// neither first nor last in this list). The entire scenario -- a fresh
/// `Simulator`, and so a fresh `HashMap` with its own independently-seeded
/// hasher -- is rebuilt from scratch across 40 trials. Under the buggy
/// "first HashMap match" rule, at least one of those 40 independently-seeded
/// hashers would be overwhelmingly likely to iterate the six candidates in
/// an order that picks something other than `StationID(3)`; the fixed rule
/// must pick `StationID(3)` on every single trial, because it no longer
/// depends on iteration order at all.
#[test]
fn test_build_road_stop_attaches_to_the_same_nearby_station_across_many_fresh_hashmaps() {
    let target_tile = TileIndex::new(20, 20);
    let candidates: [(u32, TileIndex); 6] = [
        (40, TileIndex::new(19, 19)),
        (3, TileIndex::new(19, 20)),
        (27, TileIndex::new(19, 21)),
        (11, TileIndex::new(20, 19)),
        (8, TileIndex::new(21, 19)),
        (19, TileIndex::new(21, 21)),
    ];
    let lowest = StationID(3);

    for trial in 0..40 {
        let mut sim = Simulator::new(MapSize::new(32, 32));
        let company_id = CompanyID(1);
        sim.world.companies.insert(
            company_id,
            Company::new(company_id, "Determinism Co".into(), Money(50_000), 0x00FF00),
        );

        for &(id, tile) in &candidates {
            let sid = StationID(id);
            let mut station = Station::new(sid, format!("Candidate {id}"), vec![tile]);
            station.company_id = Some(company_id);
            sim.world.stations.insert(sid, station);
        }

        let result = sim.process_command(Command::BuildRoadStop {
            company_id,
            tile: target_tile,
            stop_type: RoadStopType::BusStop,
        });
        let chosen = match result {
            CommandResult::Success(CommandSuccess::RoadStopBuilt { station_id, .. }) => station_id,
            other => panic!("trial {trial}: expected RoadStopBuilt, got {other:?}"),
        };
        assert_eq!(
            chosen, lowest,
            "trial {trial}: must deterministically attach to the lowest-StationID \
             nearby candidate ({lowest:?}), not whichever station a HashMap \
             happened to iterate first"
        );
    }
}

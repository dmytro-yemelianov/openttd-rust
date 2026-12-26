use transport_sim::{Simulator, TICKS_PER_MONTH};
use transport_types::enum_::IndustryType;
use transport_types::unit::{CargoAmount, Money};
use transport_types::{CargoType, CompanyID, IndustryID, StationID, TileIndex, TownID};
use transport_world::industry::Industry;
use transport_world::map::MapSize;
use transport_world::town::Town;
use transport_world::{Company, Station};

#[test]
fn test_primary_industry_production_and_station_capture() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Miner Co".into(), Money(50000), 0xFF00),
    );

    // 1. Create a Coal Mine at (10, 10), footprint (2, 2)
    let mine_id = IndustryID(1);
    let coal_mine = Industry::new(
        mine_id,
        "Blackstone Coal Mine".into(),
        IndustryType::CoalMine,
        TileIndex::new(10, 10),
        (2, 2),
        None,
    );
    sim.world.add_industry(coal_mine);

    // 2. Build a station at (12, 10) covering the mine (within radius 3)
    let station_id = StationID(1);
    let station = Station::new(
        station_id,
        "Mine Yard".into(),
        vec![TileIndex::new(12, 10)],
    );
    sim.world.stations.insert(station_id, station);
    sim.world.rebuild_derived_indexes();

    // Verify catchment query identifies covering station
    let mine = sim.world.industries.get(&mine_id).unwrap();
    let covering = sim.world.stations_covering_industry(mine);
    assert_eq!(covering, vec![station_id]);

    // 3. Advance simulation for 1 full monthly cycle (100 ticks)
    for _ in 0..TICKS_PER_MONTH {
        sim.tick();
    }

    // 4. Verify station has received produced Coal
    let station = sim.world.stations.get(&station_id).unwrap();
    let coal_entry = station.get_goods(CargoType::COAL);
    assert!(coal_entry.is_some(), "Station must have coal in waiting pool");
    let waiting_amount = coal_entry.unwrap().amount.0;
    assert!(
        waiting_amount > 0,
        "Station should have captured coal from mine, got {waiting_amount}"
    );

    // 5. Verify industry stats and production rate adjustment
    let updated_mine = sim.world.industries.get(&mine_id).unwrap();
    assert_eq!(updated_mine.last_month_produced, 100);
    assert_eq!(updated_mine.last_month_transported, waiting_amount as u16);
    assert!(
        updated_mine.production_rate >= 100,
        "Production rate should stay healthy or grow with active service"
    );
}

#[test]
fn test_secondary_industry_conversion_and_town_growth() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Timber & Towns".into(), Money(50000), 0xFF00),
    );

    // 1. Create a Sawmill (secondary processor) at (15, 15), footprint (2, 2)
    let mill_id = IndustryID(2);
    let sawmill = Industry::new(
        mill_id,
        "Riverdale Sawmill".into(),
        IndustryType::Sawmill,
        TileIndex::new(15, 15),
        (2, 2),
        None,
    );
    sim.world.add_industry(sawmill);

    // 2. Build a station at (17, 15) covering the Sawmill
    let mill_station_id = StationID(2);
    let mill_station = Station::new(
        mill_station_id,
        "Sawmill Siding".into(),
        vec![TileIndex::new(17, 15)],
    );
    sim.world.stations.insert(mill_station_id, mill_station);

    // 3. Create a Town at (20, 20) with a town station at (21, 20)
    let town_id = TownID(1);
    let town = Town::new(town_id, "Riverdale".into(), TileIndex::new(20, 20));
    sim.world.towns.insert(town_id, town);

    let town_station_id = StationID(3);
    let town_station = Station::new(
        town_station_id,
        "Riverdale Central".into(),
        vec![TileIndex::new(21, 20)],
    );
    sim.world.stations.insert(town_station_id, town_station);

    sim.world.rebuild_derived_indexes();

    // 4. Simulate a delivery of 50 units of Wood to the Sawmill station
    let wood_amount = CargoAmount(50);
    let covered_industries = sim
        .world
        .industries_covered_by_station(sim.world.stations.get(&mill_station_id).unwrap());
    assert_eq!(covered_industries, vec![mill_id]);

    let mill = sim.world.industries.get_mut(&mill_id).unwrap();
    assert!(mill.accepts_cargo(CargoType::WOOD));
    mill.receive_cargo(CargoType::WOOD, wood_amount);
    assert_eq!(mill.stockpile.len(), 1);
    assert_eq!(mill.stockpile[0], (CargoType::WOOD, CargoAmount(50)));

    // 5. Advance monthly cycle: Sawmill converts Wood -> Goods and delivers to covering station
    for _ in 0..TICKS_PER_MONTH {
        sim.tick();
    }

    let station_after = sim.world.stations.get(&mill_station_id).unwrap();
    let goods_entry = station_after.get_goods(CargoType::GOODS);
    assert!(
        goods_entry.is_some(),
        "Sawmill station must now hold converted Goods"
    );
    assert!(
        goods_entry.unwrap().amount.0 > 0,
        "Produced Goods must be waiting at station"
    );

    // 6. Deliver 20 units of Goods to the Town station
    let town_station = sim.world.stations.get(&town_station_id).unwrap();
    let covered_towns = sim.world.towns_covered_by_station(town_station);
    assert_eq!(covered_towns, vec![town_id]);

    let town = sim.world.towns.get_mut(&town_id).unwrap();
    town.goods_delivered_this_month += 20;

    // Advance to next monthly cycle and verify growth evaluation occurred
    let initial_growth = town.growth_counter;
    for _ in 0..TICKS_PER_MONTH {
        sim.tick();
    }

    let town_after = sim.world.towns.get(&town_id).unwrap();
    // Goods delivery gives +2 to growth counter and resets monthly goods count
    assert_eq!(town_after.goods_delivered_this_month, 0);
    assert!(
        town_after.growth_counter >= initial_growth + 2,
        "Town growth counter should have received goods delivery bonus"
    );
}

#[test]
fn test_end_to_end_coal_haul_and_power_delivery() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = match sim.process_command(transport_sim::Command::CreateCompany {
        name: "Trans-Continental Coal".into(),
        money: Money(100000),
        color: 0x00FF00,
    }) {
        transport_sim::CommandResult::Success(transport_sim::CommandSuccess::CompanyCreated(id)) => id,
        _ => panic!("Expected company created"),
    };

    // Set up navigable waterway from (2, 2) to (8, 2)
    for x in 1..=9 {
        let t = TileIndex::new(x, 2);
        sim.world.map.set(
            t,
            transport_world::map::Tile {
                base: transport_world::map::TileBase {
                    kind: transport_types::enum_::TileKind::Water,
                    owner: None,
                    height: 0,
                    water_height: 1,
                },
                extension: transport_world::map::TileExtension { data: 0 },
            },
        ).unwrap();
    }

    // 1. Place Coal Mine at (1, 1) covering Dock A at (2, 2)
    let mine_id = IndustryID(10);
    let coal_mine = Industry::new(
        mine_id,
        "Mountain Coal".into(),
        IndustryType::CoalMine,
        TileIndex::new(1, 1),
        (2, 2),
        None,
    );
    sim.world.add_industry(coal_mine);

    // 2. Place Power Plant at (7, 1) covering Dock B at (8, 2)
    let plant_id = IndustryID(20);
    let power_plant = Industry::new(
        plant_id,
        "Harbor Power Station".into(),
        IndustryType::PowerPlant,
        TileIndex::new(7, 1),
        (2, 2),
        None,
    );
    sim.world.add_industry(power_plant);

    // 3. Build Dock A at (2, 2) and Dock B at (8, 2)
    let dock_a_id = match sim.process_command(transport_sim::Command::BuildStation {
        company_id,
        name: "Mine Port".into(),
        tiles: vec![TileIndex::new(2, 2)],
    }) {
        transport_sim::CommandResult::Success(transport_sim::CommandSuccess::StationBuilt(id)) => id,
        _ => panic!("Expected dock A built"),
    };

    let dock_b_id = match sim.process_command(transport_sim::Command::BuildStation {
        company_id,
        name: "Power Port".into(),
        tiles: vec![TileIndex::new(8, 2)],
    }) {
        transport_sim::CommandResult::Success(transport_sim::CommandSuccess::StationBuilt(id)) => id,
        _ => panic!("Expected dock B built"),
    };

    // 4. Create OrderList: Dock A -> Dock B
    let order_list_id = match sim.process_command(transport_sim::Command::CreateOrderList {}) {
        transport_sim::CommandResult::Success(transport_sim::CommandSuccess::OrderListCreated(id)) => id,
        _ => panic!("Expected order list created"),
    };
    sim.process_command(transport_sim::Command::AddOrderToList {
        order_list_id,
        order: transport_types::enum_::OrderType::GoToStation {
            station_id: dock_a_id,
            conditions: None,
        },
    });
    sim.process_command(transport_sim::Command::AddOrderToList {
        order_list_id,
        order: transport_types::enum_::OrderType::GoToStation {
            station_id: dock_b_id,
            conditions: None,
        },
    });

    // 5. Run 100 ticks so Coal Mine generates coal at Dock A
    for _ in 0..TICKS_PER_MONTH {
        sim.tick();
    }
    let coal_at_dock_a = sim
        .world
        .stations
        .get(&dock_a_id)
        .unwrap()
        .get_goods(CargoType::COAL)
        .map(|g| g.amount.0)
        .unwrap_or(0);
    assert!(coal_at_dock_a > 0, "Dock A must have coal ready for transport");

    // 6. Purchase ship at Dock A
    let ship_id = match sim.process_command(transport_sim::Command::PurchaseVehicle {
        company_id,
        engine_id: transport_types::EngineID(1),
        kind: transport_types::enum_::VehicleKind::Ship,
        position: TileIndex::new(2, 2),
        order_list_id,
    }) {
        transport_sim::CommandResult::Success(transport_sim::CommandSuccess::VehiclePurchased(id)) => id,
        _ => panic!("Expected ship purchased"),
    };

    // 7. Tick ship so it loads Coal at Dock A
    sim.tick();
    let ship = sim.world.vehicles.get(&ship_id).unwrap();
    let ship_has_coal = ship.cargo.iter().any(|(c, a)| *c == CargoType::COAL && a.0 > 0);
    assert!(ship_has_coal, "Ship must have loaded coal from Dock A");

    let balance_before_travel = sim.world.companies.get(&company_id).unwrap().money;

    // Advance simulation until ship reaches Dock B
    for _ in 0..15 {
        sim.tick();
        if sim.world.vehicles.get(&ship_id).unwrap().position == TileIndex::new(8, 2) {
            break;
        }
    }
    assert_eq!(
        sim.world.vehicles.get(&ship_id).unwrap().position,
        TileIndex::new(8, 2)
    );

    // Advance 1 tick to complete unloading at Dock B if not already completed
    sim.tick();
    let balance_after = sim.world.companies.get(&company_id).unwrap().money;
    assert!(
        balance_after.0 > balance_before_travel.0,
        "Company should receive freight revenue on delivery (before: {}, after: {})",
        balance_before_travel.0,
        balance_after.0
    );

    // Verify Power Plant received delivered Coal into its stockpile
    let plant = sim.world.industries.get(&plant_id).unwrap();
    let plant_received_coal = plant.stockpile.iter().any(|(c, a)| *c == CargoType::COAL && a.0 > 0);
    assert!(
        plant_received_coal,
        "Power Plant should receive coal into its stockpile upon station delivery"
    );
}

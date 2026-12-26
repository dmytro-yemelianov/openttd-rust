use transport_sim::{Command, CommandResult, Simulator};
use transport_types::unit::Money;
use transport_types::{CompanyID, VehicleID};
use transport_world::map::MapSize;
use transport_world::Company;

#[test]
fn selling_an_unknown_vehicle_fails_and_changes_nothing() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Dealer Co".into(), Money(10_000), 0x00FF00),
    );

    let before = sim.world.companies[&company_id].money;
    // `process_command` takes the command by value (lib.rs:807); the `&Command`
    // form is `process_command_unified` (lib.rs:898).
    let result = sim.process_command(Command::SellVehicle {
        company_id,
        vehicle_id: VehicleID(999),
    });

    assert!(matches!(result, CommandResult::Failure(_)));
    assert_eq!(sim.world.companies[&company_id].money, before);
    assert!(sim.world.vehicles.is_empty());
}

#[test]
fn selling_a_new_vehicle_returns_the_resale_value_and_removes_it() {
    use transport_types::enum_::VehicleKind;
    use transport_types::{EngineID, TileIndex};
    use transport_world::definitions::Engine;

    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Dealer Co".into(), Money(100_000), 0x00FF00),
    );

    let engine_id = EngineID(1);
    let engine_cost = Money(20_000);
    let engine = Engine::new(
        engine_id,
        "Test Hauler".into(),
        VehicleKind::RoadVehicle,
        300,
        2_000,
        20,
        transport_types::unit::Speed(80.0),
        engine_cost,
        Money(50),
        vec![],
        1950,
        None,
    );
    sim.world.engines.insert(engine_id, engine);

    let order_list_id = match sim.process_command(Command::CreateOrderList {}) {
        CommandResult::Success(transport_sim::CommandSuccess::OrderListCreated(id)) => id,
        other => panic!("expected an order list, got {other:?}"),
    };

    let vehicle_id = match sim.process_command(Command::PurchaseVehicle {
        company_id,
        engine_id,
        kind: VehicleKind::RoadVehicle,
        position: TileIndex::new(4, 4),
        order_list_id,
    }) {
        CommandResult::Success(transport_sim::CommandSuccess::VehiclePurchased(id)) => id,
        other => panic!("expected a purchase, got {other:?}"),
    };

    // Sold immediately after purchase: nothing is lost yet.
    let expected_proceeds = Money(20_000);

    let after_purchase = sim.world.companies[&company_id].money;
    let result = sim.process_command(Command::SellVehicle {
        company_id,
        vehicle_id,
    });

    match result {
        CommandResult::Success(transport_sim::CommandSuccess::VehicleSold {
            vehicle_id: sold_id,
            proceeds,
        }) => {
            assert_eq!(sold_id, vehicle_id);
            assert_eq!(proceeds, expected_proceeds);
        }
        other => panic!("expected a sale, got {other:?}"),
    }
    assert_eq!(
        sim.world.companies[&company_id].money,
        after_purchase.saturating_add(expected_proceeds)
    );
    assert!(!sim.world.vehicles.contains_key(&vehicle_id));
    assert!(!sim.world.road_vehicles.contains_key(&vehicle_id));
}

/// Regression: `world.engines` (the generic per-mode engine table) has NEVER
/// held an entry for any aircraft `EngineID` (`AircraftDef::default_propeller`
/// etc. use `EngineID(10)`/`11`/`12`, seeded nowhere in `World::new`). Before
/// this fix, `Command::SellVehicle`'s handler priced resale by looking up
/// `world.engines.get(&vehicle.engine_id)` for every kind; that lookup always
/// MISSED for an aircraft, `unwrap_or(Money::ZERO)` kicked in, and
/// a vehicle worth nothing sells for `Money(0)` -- a company that paid `Money(38_281)`
/// for this aircraft recovered nothing at all when selling it. This test
/// would have caught that: it pins a NONZERO, hand-computed resale value,
/// not merely "the sale succeeded" (the pre-existing
/// `selling_an_aircraft_releases_its_gate_reservation` test below only ever
/// checked the gate, never the money).
#[test]
fn selling_an_aircraft_returns_a_nonzero_hand_computed_resale_value() {
    use transport_sim::CommandSuccess;
    use transport_types::aviation::{AircraftType, AirportType};
    use transport_types::TileIndex;

    let mut sim = Simulator::new(MapSize::new(64, 64));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Skyward Resale Co".into(), Money(500_000), 0x00FF00),
    );

    let airport_id = match sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(2, 2),
        airport_type: AirportType::SmallAirfield,
    }) {
        CommandResult::Success(CommandSuccess::AirportBuilt { airport_id, .. }) => airport_id,
        other => panic!("expected an airport, got {other:?}"),
    };

    let vehicle_id = match sim.process_command(Command::PurchaseAircraft {
        company_id,
        airport_id,
        aircraft_type: AircraftType::SmallPropeller,
    }) {
        CommandResult::Success(CommandSuccess::AircraftPurchased(id)) => id,
        other => panic!("expected an aircraft purchase, got {other:?}"),
    };

    // `AircraftDef::default_propeller`: cost `Money(38_281)`. Sold
    // immediately after purchase: nothing is lost yet.
    let expected_proceeds = Money(38_281);
    let before_sale = sim.world.companies[&company_id].money;

    let result = sim.process_command(Command::SellVehicle {
        company_id,
        vehicle_id,
    });

    match result {
        CommandResult::Success(CommandSuccess::VehicleSold {
            vehicle_id: sold_id,
            proceeds,
        }) => {
            assert_eq!(sold_id, vehicle_id);
            assert_eq!(
                proceeds, expected_proceeds,
                "an aircraft's resale proceeds must be computed from its OWN \
                 AircraftDef price (38_281), never Money(0) from a missing \
                 `world.engines` lookup"
            );
            assert!(proceeds > Money::ZERO);
        }
        other => panic!("expected a sale, got {other:?}"),
    }
    assert_eq!(
        sim.world.companies[&company_id].money,
        before_sale.saturating_add(expected_proceeds)
    );
    assert!(!sim.world.vehicles.contains_key(&vehicle_id));
    assert!(!sim.world.aircraft.contains_key(&vehicle_id));
}

/// Selling an aircraft must release the airport gate it holds.
///
/// `Airport::gate_occupied` slots are only ever cleared by
/// `release_gate(gate_idx, vehicle_id)`, which requires the exact
/// `VehicleID` that reserved the slot. `PurchaseAircraft` reserves a gate
/// immediately on purchase (the aircraft starts `ParkedAtGate`), so if
/// `SellVehicle` removed the aircraft without releasing its gate, that gate
/// would stay reserved forever -- no vehicle ID that could ever release it
/// still exists. This test fills every gate at a SmallAirfield (2 gates),
/// confirms the airport is at capacity, sells one aircraft, and confirms the
/// freed gate can now be reused by a new purchase. Before the fix in this
/// task, the final purchase would fail with `CapacityExceeded` even though a
/// gate had just been vacated.
#[test]
fn selling_an_aircraft_releases_its_gate_reservation() {
    use transport_sim::{CommandFailure, CommandSuccess};
    use transport_types::aviation::AircraftType;
    use transport_types::aviation::AirportType;
    use transport_types::TileIndex;

    let mut sim = Simulator::new(MapSize::new(64, 64));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Gate Co".into(), Money(500_000), 0x00FF00),
    );

    let airport_id = match sim.process_command(Command::BuildAirport {
        company_id,
        top_left: TileIndex::new(2, 2),
        airport_type: AirportType::SmallAirfield,
    }) {
        CommandResult::Success(CommandSuccess::AirportBuilt { airport_id, .. }) => airport_id,
        other => panic!("expected an airport, got {other:?}"),
    };
    // SmallAirfield has exactly 2 gates.
    assert_eq!(sim.world.airports[&airport_id].gate_tiles.len(), 2);

    let purchase_one = |sim: &mut Simulator| match sim.process_command(Command::PurchaseAircraft {
        company_id,
        airport_id,
        aircraft_type: AircraftType::SmallPropeller,
    }) {
        CommandResult::Success(CommandSuccess::AircraftPurchased(id)) => id,
        other => panic!("expected an aircraft purchase, got {other:?}"),
    };

    let first_vehicle_id = purchase_one(&mut sim);
    let _second_vehicle_id = purchase_one(&mut sim);

    // Both gates are now occupied: a third purchase must fail.
    let overflow = sim.process_command(Command::PurchaseAircraft {
        company_id,
        airport_id,
        aircraft_type: AircraftType::SmallPropeller,
    });
    assert_eq!(
        overflow,
        CommandResult::Failure(CommandFailure::CapacityExceeded)
    );

    // Sell the first aircraft, freeing its gate. Also assert the proceeds
    // are nonzero (see `selling_an_aircraft_returns_a_nonzero_hand_computed_
    // resale_value` above for the hand-computed literal this test doesn't
    // repeat): before the fix, every aircraft resale silently paid
    // `Money(0)` because `world.engines` has no entry for any aircraft
    // `EngineID`, and this test previously never checked the money at all.
    let sale = sim.process_command(Command::SellVehicle {
        company_id,
        vehicle_id: first_vehicle_id,
    });
    match &sale {
        CommandResult::Success(CommandSuccess::VehicleSold { proceeds, .. }) => {
            assert!(
                *proceeds > Money::ZERO,
                "selling an aircraft must recover a nonzero amount, got {proceeds:?}"
            );
        }
        other => panic!("expected a sale, got {other:?}"),
    }
    assert!(!sim.world.aircraft.contains_key(&first_vehicle_id));
    assert!(sim.world.airports[&airport_id]
        .gate_occupied
        .iter()
        .all(|slot| *slot != Some(first_vehicle_id)));

    // The freed gate must now be usable by a new purchase.
    let third_vehicle_id = purchase_one(&mut sim);
    assert_ne!(third_vehicle_id, first_vehicle_id);
}

/// The price paid and the price that resale starts from must be the same one.
#[test]
fn an_aircraft_never_sells_for_more_than_it_cost() {
    use transport_sim::CommandSuccess;
    use transport_types::aviation::{AircraftType, AirportType};
    use transport_types::TileIndex;

    let aircraft = [
        (AircraftType::SmallPropeller, 38_281),
        (AircraftType::PassengerJetliner, 49_218),
        (AircraftType::Helicopter, 41_015),
    ];
    for (aircraft_type, price) in aircraft {
        let mut sim = Simulator::new(MapSize::new(64, 64));
        let company_id = CompanyID(1);
        sim.world.companies.insert(company_id, Company::new(company_id, "Air".into(), Money(500_000), 0));
        let built = sim.process_command(Command::BuildAirport {
            company_id,
            top_left: TileIndex::new(2, 2),
            airport_type: AirportType::CityAirport,
        });
        let CommandResult::Success(CommandSuccess::AirportBuilt { airport_id, .. }) = built else {
            panic!("no airport: {built:?}");
        };
        let before = sim.world.companies[&company_id].money;
        let bought = sim.process_command(Command::PurchaseAircraft { company_id, airport_id, aircraft_type });
        let CommandResult::Success(CommandSuccess::AircraftPurchased(vehicle_id)) = bought else {
            panic!("no {aircraft_type:?}: {bought:?}");
        };
        let paid = before.0 - sim.world.companies[&company_id].money.0;
        assert_eq!(paid, price, "{aircraft_type:?}");
        sim.process_command(Command::SellVehicle { company_id, vehicle_id });
        assert!(sim.world.companies[&company_id].money <= before, "{aircraft_type:?} sold at a profit");
    }
}

/// Rows of `tests/oracle/vehicle_value.tsv`: age in days, price, value. OpenTTD pays the value when it sells a vehicle.
#[test]
fn a_vehicle_sells_for_its_value_in_openttd() {
    use transport_types::enum_::VehicleKind;
    use transport_types::unit::Ticks;
    use transport_types::{EngineID, TileIndex};

    let path = format!("{}/../../tests/oracle/vehicle_value.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(path).unwrap();
    let rows: Vec<Vec<i64>> =
        text.lines().filter(|l| !l.starts_with('#')).map(|l| l.split(' ').map(|n| n.parse().unwrap()).collect()).collect();
    assert!(rows.len() > 10);
    for row in rows {
        let mut sim = Simulator::new(MapSize::new(16, 16));
        let company_id = CompanyID(1);
        sim.world.companies.insert(company_id, Company::new(company_id, "Dealer".into(), Money(100_000), 0));
        let CommandResult::Success(transport_sim::CommandSuccess::OrderListCreated(order_list_id)) = sim.process_command(Command::CreateOrderList {}) else {
            panic!()
        };
        let CommandResult::Success(transport_sim::CommandSuccess::VehiclePurchased(vehicle_id)) = sim.process_command(Command::PurchaseVehicle {
            company_id,
            engine_id: EngineID(101),
            kind: VehicleKind::RoadVehicle,
            position: TileIndex::new(4, 4),
            order_list_id,
        }) else {
            panic!()
        };
        sim.world.vehicles.get_mut(&vehicle_id).unwrap().purchase_price = Money(row[1]);
        sim.world.tick = Ticks(row[0] as u32 * 74);
        let CommandResult::Success(transport_sim::CommandSuccess::VehicleSold { proceeds, .. }) =
            sim.process_command(Command::SellVehicle { company_id, vehicle_id })
        else {
            panic!()
        };
        assert_eq!(proceeds.0, row[2], "{} days old, bought for {}", row[0], row[1]);
    }
}

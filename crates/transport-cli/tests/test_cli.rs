use pretty_assertions::assert_eq;
use transport_cli::app::GameApp;
use transport_cli::render_terminal_viewport;
use transport_scenario::ScenarioDefinition;

#[test]
fn test_cli_game_app_lifecycle_and_rendering() {
    let scenario = ScenarioDefinition::default();
    let mut app = GameApp::new(scenario);

    // Initial tick
    assert_eq!(app.world.tick.0, 0);

    // Step 50 ticks
    app.run_ticks(50);
    assert_eq!(app.world.tick.0, 50);

    // Render full screen
    let screen = app.render_screen();
    assert!(screen.contains("NETWORK TELEMETRY DASHBOARD"));
    assert!(screen.contains("SCENARIO: Coastal Commuter Connection"));
    assert!(screen.contains("Viewport"));

    // Render custom terminal viewport
    let view = render_terminal_viewport(&app.world, &app.camera, 20, 10, Some(app.cursor));
    assert!(view.contains("Legend"));
}

/// Task 9: `GameApp::step_tick` must record the *real* cargo delivery
/// revenue `Simulator::tick()` credits into `company.money` -- not a fixed
/// placeholder -- as `FinancialCategory::CargoFreight` in the ledger.
///
/// A vehicle sits at a destination station 10 tiles from its cargo's source
/// station, carrying 40 units loaded on tick 0, delivered on tick 0 (so
/// `transit_ticks == 0`).
///
/// Hand-computed, following OpenTTD's GetTransportedGoodsIncome for passengers
/// (price 3185, full time factor 255 because no transit period has passed):
///   40 * 10 * 255 * 3185 / 2^21 = 154 (truncates)
#[test]
fn test_step_tick_pays_real_cargo_delivery_revenue_into_the_ledger() {
    use transport_types::enum_::{OrderType, VehicleKind};
    use transport_types::unit::{CargoAmount, Ticks};
    use transport_types::{CargoPacketID, CargoType, EngineID, OrderListID, StationID, TileIndex, VehicleID};
    use transport_world::cargo_packet::CargoPacket;
    use transport_world::entities::Vehicle;
    use transport_world::Station;

    const EXPECTED_REVENUE: i64 = 154;

    let mut app = GameApp::new(ScenarioDefinition::default());
    let company_id = app.company_id;

    let source_id = StationID(9_001);
    let source_tile = TileIndex::new(1, 1);
    app.world.stations.insert(
        source_id,
        Station::new(source_id, "Source".into(), vec![source_tile]),
    );

    let dest_id = StationID(9_002);
    let dest_tile = TileIndex::new(1, 11); // 10 tiles from source_tile
    app.world.stations.insert(
        dest_id,
        Station::new(dest_id, "Destination".into(), vec![dest_tile]),
    );
    app.world.tile_to_station.insert(dest_tile, dest_id);

    let order_list_id = OrderListID(9_001);
    app.world.order_lists.insert(
        order_list_id,
        vec![OrderType::GoToStation {
            station_id: dest_id,
            conditions: None,
        }],
    );

    let vehicle_id = VehicleID(9_001);
    let mut vehicle = Vehicle::new(
        vehicle_id,
        company_id,
        EngineID(1),
        VehicleKind::Ship,
        dest_tile,
        order_list_id,
    );
    vehicle.cargo.push((CargoType(0), CargoAmount(40)));
    vehicle.packets.push(CargoPacket::new(
        CargoPacketID(1),
        CargoType(0),
        40,
        source_id,
        Ticks(0),
    ));
    app.world.vehicles.insert(vehicle_id, vehicle);

    let balance_before = app.world.companies.get(&company_id).unwrap().money;

    app.step_tick();

    let balance_after = app.world.companies.get(&company_id).unwrap().money;
    assert_eq!(
        balance_after.0 - balance_before.0,
        EXPECTED_REVENUE,
        "sanity check: real money must move by the hand-computed delivery revenue"
    );

    assert_eq!(
        app.ledger.current_tick.revenue_cargo, EXPECTED_REVENUE,
        "CargoFreight must be recorded into the ledger with the exact delivery revenue, \
         not a fixed placeholder"
    );
    // Isolation check: tick 1 is not a `TICKS_PER_PERIOD`
    // boundary, so no running cost or maintenance should have been charged
    // or recorded alongside the revenue.
    assert_eq!(app.ledger.current_tick.cost_running, 0);
    assert_eq!(app.ledger.current_tick.cost_maintenance, 0);
}

/// Task 9: running costs and infrastructure maintenance must reach the
/// ledger under their real categories. `cost_maintenance` in particular was
/// unreachable dead state before this task (no category ever routed into
/// it), so this asserts it is actually non-zero after a real fleet-and-
/// network scenario ticks across a `TICKS_PER_PERIOD` boundary --
/// not merely that the category exists.
#[test]
fn test_rail_demo_running_cost_and_maintenance_populate_the_ledger() {
    let mut app = GameApp::new_rail_demo();
    app.world.infrastructure_maintenance = true;

    // Two owned stations and owned rail track already exist in this demo,
    // and both trains own an engine, so both running cost and
    // infrastructure maintenance must be non-zero once a period boundary
    // has been crossed and archived.
    app.run_ticks(transport_sim::TICKS_PER_MONTH + 50);

    let total_running: i64 = app
        .ledger
        .tick_history
        .to_vec()
        .iter()
        .map(|p| p.cost_running)
        .sum::<i64>()
        + app.ledger.current_tick.cost_running;
    let total_maintenance: i64 = app
        .ledger
        .tick_history
        .to_vec()
        .iter()
        .map(|p| p.cost_maintenance)
        .sum::<i64>()
        + app.ledger.current_tick.cost_maintenance;

    assert!(
        total_running > 0,
        "VehicleRunning must be recorded into the ledger for an owned fleet"
    );
    assert!(
        total_maintenance > 0,
        "InfrastructureMaintenance must be recorded into the ledger for owned stations and track"
    );
}

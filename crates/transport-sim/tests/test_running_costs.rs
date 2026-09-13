//! Task 4: vehicles cost money to run, on both live tick paths.
//!
//! `Simulator::tick()` (used by transport-cli, transport-wasm, and most
//! transport-sim tests) and `EconomyDriver` (run through `Microkernel`, used
//! by transport-api, transport-orm, and AI tests) must both charge the same
//! per-mode, age-adjusted running cost from
//! `transport_economy::costs::running_cost`, not a flat token rate on one
//! path and nothing at all on the other.

use transport_sim::{Command, CommandResult, CommandSuccess, Simulator};
use transport_types::unit::Money;
use transport_types::{CompanyID, EngineID, TileIndex};
use transport_types::enum_::VehicleKind;
use transport_world::map::MapSize;
use transport_world::Company;

fn unwrap_success(result: CommandResult) -> CommandSuccess {
    match result {
        CommandResult::Success(s) => s,
        CommandResult::Failure(f) => panic!("Command failed: {f:?}"),
    }
}

/// A fleet that owns a real, purchased vehicle and never delivers anything
/// must still see its treasury drain over time: running costs are charged
/// whether or not the vehicle ever moves. If running costs were removed
/// entirely this test would fail, because an idle vehicle with no revenue
/// would leave the balance unchanged.
#[test]
fn an_idle_fleet_drains_the_treasury() {
    let mut sim = Simulator::new(MapSize::new(32, 32));
    let company_id = CompanyID(1);
    sim.world.companies.insert(
        company_id,
        Company::new(company_id, "Idle Co".into(), Money(10_000), 0x00FF00),
    );

    let order_list_id = match unwrap_success(sim.process_command(Command::CreateOrderList {})) {
        CommandSuccess::OrderListCreated(id) => id,
        other => panic!("Expected OrderListCreated, got {other:?}"),
    };

    // Purchase a real vehicle through the normal command path so it is
    // charged its purchase cost and dated (`built_at`), then let it sit
    // doing nothing -- no orders, no cargo, no destination.
    unwrap_success(sim.process_command(Command::PurchaseVehicle {
        company_id,
        engine_id: EngineID(1),
        kind: VehicleKind::Ship,
        position: TileIndex::new(4, 4),
        order_list_id,
    }));

    let before = sim.world.companies[&company_id].money;
    for _ in 0..(transport_sim::TICKS_PER_MONTH * 3) {
        sim.tick();
    }
    let after = sim.world.companies[&company_id].money;
    assert!(
        after < before,
        "a company with a real, idle vehicle and no deliveries must lose money \
         to running costs: {before:?} -> {after:?}"
    );
}

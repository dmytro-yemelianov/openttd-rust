//! Task 4: vehicles cost money to run, on both live tick paths.
//!
//! `Simulator::tick()` (used by transport-cli, transport-wasm, and most
//! transport-sim tests) and `EconomyDriver` (run through `Microkernel`, used
//! by transport-api, transport-orm, and AI tests) must both charge the same
//! per-mode, age-adjusted running cost from
//! `transport_economy::costs::running_cost`, not a flat token rate on one
//! path and nothing at all on the other.

use transport_sim::drivers::EconomyDriver;
use transport_sim::kernel::Microkernel;
use transport_sim::{Command, CommandResult, CommandSuccess, Simulator, World};
use transport_types::enum_::VehicleKind;
use transport_types::unit::Money;
use transport_types::{CompanyID, EngineID, OrderListID, TileIndex, VehicleID};
use transport_world::entities::Vehicle;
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

/// Installs one company with one idle Ship (no orders, so it never moves,
/// loads, or earns revenue: the only source of a balance change is running
/// costs) into `world`, purchased at world tick 0. Used identically against
/// `Simulator::tick()`'s `World` and `Microkernel`'s `World` -- both wrap the
/// same `World` type -- so both paths tick an identical fleet from an
/// identical starting state.
fn install_idle_ship(world: &mut World, company_id: CompanyID) {
    world.companies.insert(
        company_id,
        Company::new(company_id, "Parity Co".into(), Money(100_000), 0x00FF00),
    );
    let order_list_id = OrderListID(0);
    world.order_lists.insert(order_list_id, Vec::new());
    let vehicle = Vehicle::new(
        VehicleID(1),
        company_id,
        EngineID(1),
        VehicleKind::Ship,
        TileIndex::new(4, 4),
        order_list_id,
    );
    // `Vehicle::new` defaults `built_at` to `Ticks::ZERO`, matching a vehicle
    // purchased at world tick 0 -- both `world`s below start at tick 0.
    world.vehicles.insert(VehicleID(1), vehicle);
}

/// Ruling (Task 4 fix round 1): `Simulator::tick()`'s schedule is canonical
/// (it's the path the CLI and wasm hosts run, i.e. what a player observes),
/// and `EconomyDriver` (run through `Microkernel`) must match it exactly --
/// not merely charge the same amount per individual charge, but the same
/// TOTAL over an identical span. Before the fix, `EconomyDriver` read
/// `ctx.tick` from *before* the Microkernel's end-of-tick `advance_tick()`
/// while `Simulator::tick()` read its tick counter from *after* its own
/// `advance_tick()`; both charge every 100 ticks, but on schedules offset by
/// one tick, so over a 300-tick span the Simulator path charged 3 times and
/// the Microkernel path only 2. This test drives an identical fleet through
/// both paths for an identical number of ticks from an identical starting
/// balance and asserts the resulting balances match.
#[test]
fn both_tick_paths_charge_the_same_total_running_cost_over_identical_spans() {
    let company_id = CompanyID(1);

    let mut sim = Simulator::new(MapSize::new(16, 16));
    install_idle_ship(&mut sim.world, company_id);
    let sim_before = sim.world.companies[&company_id].money;
    for _ in 0..300 {
        sim.tick();
    }
    let sim_after = sim.world.companies[&company_id].money;

    let mut kernel = Microkernel::new(MapSize::new(16, 16));
    install_idle_ship(&mut kernel.world, company_id);
    kernel.register_driver(EconomyDriver::new());
    let kernel_before = kernel.world.companies[&company_id].money;
    for _ in 0..300 {
        kernel.tick().expect("microkernel tick failed");
    }
    let kernel_after = kernel.world.companies[&company_id].money;

    assert_eq!(
        sim_before, kernel_before,
        "sanity check: both paths must start from an identical balance"
    );
    assert_eq!(
        sim_after, kernel_after,
        "both live tick paths must charge an identical fleet the identical \
         TOTAL running cost over an identical number of ticks, not merely \
         the same amount per individual charge: Simulator {sim_before:?} -> \
         {sim_after:?}, Microkernel {kernel_before:?} -> {kernel_after:?}"
    );
}

/// Ruling (Task 4 fix round 1), Important 3: no existing test drove
/// `Microkernel` + `EconomyDriver` + a purchased vehicle past the 100-tick
/// period boundary, so `KernelIntent::DeductCost` had never been observed to
/// actually reduce a company's money with the real per-mode, age-adjusted
/// formula. This crosses two period boundaries (200 ticks) and pins an exact,
/// hand-computed expected balance.
///
/// `EngineID(1)` ("Coastal Cargo Vessel", seeded by `World::new`) is a Ship
/// with declared `running_cost` `Money(20)`. `RUNNING_COST_PERMILLE_SHIP` is
/// 350, `RUNNING_COST_AGE_SURCHARGE_PERMILLE` is 4 (permille per period), and
/// `MIN_RUNNING_COST` is 1 (all from `transport_economy::tuning`, unchanged
/// by this fix). At the first period boundary (tick 100) the vehicle is 1
/// period old; at the second (tick 200) it is 2 periods old:
///
/// ```text
/// base       = max(20, 1)                          = 20
/// tick 100: age_periods = (100 - 0) / 100           = 1
///           surcharge   = min(1 * 4, 1000)          = 4
///           cost        = floor(floor(20*350/1000) * (1000+4) / 1000)
///                       = floor(7 * 1004 / 1000)    = floor(7028/1000) = 7
/// tick 200: age_periods = (200 - 0) / 100           = 2
///           surcharge   = min(2 * 4, 1000)          = 8
///           cost        = floor(7 * 1008 / 1000)    = floor(7056/1000) = 7
/// total charged over 200 ticks                      = 7 + 7 = 14
/// ```
#[test]
fn microkernel_economy_driver_charges_exact_running_cost_across_two_periods() {
    let company_id = CompanyID(1);
    let mut kernel = Microkernel::new(MapSize::new(16, 16));
    install_idle_ship(&mut kernel.world, company_id);
    kernel.register_driver(EconomyDriver::new());

    let before = kernel.world.companies[&company_id].money;
    assert_eq!(before, Money(100_000));

    for _ in 0..200 {
        kernel.tick().expect("microkernel tick failed");
    }

    let after = kernel.world.companies[&company_id].money;
    assert_eq!(
        after,
        Money(100_000 - 14),
        "EconomyDriver must charge exactly Money(14) total across two \
         100-tick periods for this vehicle: got {before:?} -> {after:?}"
    );
}

# Task h4_01_revenue_costs: Real Revenue and Costs, Surfaced Through the Ledger (Horizon 4, P1) ([memory/tasks/h4_01_revenue_costs.md](memory/tasks/h4_01_revenue_costs.md))

## Status: COMPLETED

## Problem Description
- Before this work package, every economic number in the simulation was a stub: cargo delivery paid a flat `amount * 10` regardless of distance or speed, running vehicles cost nothing, infrastructure (stations, track, bridges, tunnels, airports) cost nothing to maintain, and `BuildBridge`/`BuildTunnel`/`BuildAirport` built for free.
- `crates/transport-dashboard`'s `CompanyLedger`/`FinancialPeriod` already modeled a full multi-category ledger (`revenue_cargo`, `revenue_passenger`, `cost_running`, `cost_construction`, `cost_maintenance`, `cost_interest`), but nothing ever called `record_transaction` with real figures, and `FinancialCategory` had no maintenance variant at all - `cost_maintenance` was unreachable dead state.
- The Lean 4 proof of the payment rule (`lean/src/Transport/Payment.lean`, added in the immediately preceding task) had only one calibration theorem, exercising the `< 50` transit-decay bucket with a zero penalty factor - retuning any of the other four decay bands, or `MAX_PENALTY_PERCENT`, could silently diverge Rust from Lean with no proof noticing.

## Objective & Scope
1. **`transport-economy` crate** (Task 1): pure, integer, saturating-arithmetic rules with every coefficient centralized in `tuning.rs` - `delivery_revenue` (distance/transit-decay/penalty-aware payment), later joined by `costs.rs` (`running_cost`, `depreciated_value`, `resale_value`, `infrastructure_maintenance`, `construction_cost`).
2. **Cargo provenance** (Task 2): `Vehicle.packets: CargoPacketQueue` tracks each parcel's source station and load tick alongside the existing `Vehicle.cargo` aggregate, so revenue can be computed from real distance and transit time on every unload path (`Simulator::handle_cargo_transfer`, `Command::UnloadCargo`/`TransferCargo`, `LogisticsDriver`).
3. **Real delivery revenue** (Task 3): every live cargo-unload path pays `transport_economy::delivery_revenue(count, distance, transit_ticks, cargo_params)` instead of the old flat stub.
4. **Real running costs** (Task 4): per-vehicle, per-mode, age-adjusted running costs charged every `TICKS_PER_PERIOD` (100 ticks) via the shared `periodic_running_costs` helper, identical on both live tick paths (`Simulator::tick()` and `EconomyDriver` under `Microkernel`).
5. **Depreciation, resale, `SellVehicle`** (Task 5): vehicles lose book value with age and can be sold back for a discounted fraction of it.
6. **Infrastructure maintenance** (Task 6): per-period maintenance billed per station, airport, bridge, tunnel and rail/road tile a company owns, via the shared `periodic_infrastructure_maintenance` helper (same duplication discipline as Task 4).
7. **Construction costs** (Task 7): `BuildBridge`, `BuildTunnel` and `BuildAirport` charge real, pre-existing (Horizon 3) cost formulas instead of building for free; `BuildRail`/`BuildRoad`/`BuildStation`/`PurchaseVehicle` already charged and are unchanged.
8. **Lean 4 proof of the payment rule** (Task 8): `lean/src/Transport/Payment.lean` proves `delivery_revenue` is non-negative, floors at `MIN_DELIVERY_REVENUE`, is monotone in count and distance, antitone in transit time, and matches one hand-computed calibration value - all by `decide` or straightforward `Nat` lemmas, zero `sorry`.
9. **Telemetry and bookkeeping** (this task, Task 9, closes the package):
   - Added `FinancialCategory::InfrastructureMaintenance`, mapped to `cost_maintenance` in `CompanyLedger::record_transaction` (`crates/transport-dashboard/src/ledger.rs`) - the only category that was ever missing.
   - Wired `crates/transport-cli/src/app.rs`'s `GameApp::step_tick` to record the *real* per-tick economy into the ledger: `VehicleRunning` and `InfrastructureMaintenance` are recomputed after each tick via the exact same shared pure helpers `Simulator::tick()` calls internally (`transport_sim::running_costs::{periodic_running_costs, periodic_infrastructure_maintenance}`), so the ledger's totals are provably identical to what was actually charged, not a re-implementation that could drift. `CargoFreight` is recovered as the residual balance delta once running cost and maintenance are accounted for, since `Simulator::tick()`'s automatic cargo-transfer step credits `company.money` directly with no separate reporting channel.
   - Added a per-period financial breakdown line to `crates/transport-cli/src/main.rs`'s default (headless) run output: `period N  revenue R  running -X  maintenance -Y  construction -Z  net (+/-)P`, built from `FinancialPeriod::{total_revenue, total_expenses, net_profit}` and reusing the existing `+`/net-sign convention from `render_financial_table`.
   - Closed the Lean drift gap: added five `decide`-proved theorems, one per transit-decay bucket boundary (`< 50`, `< 150`, `< 300`, `< 600`, else), plus one with a `penaltyFactor` that exceeds `MAX_PENALTY_PERCENT` and is clamped to it - so retuning any decay band or the penalty cap now breaks a proof, not just silently drifts from the Rust implementation.
   - **Known gap, reported rather than papered over**: construction costs (`StationConstruction`) are not wired into the CLI's ledger. `GameApp::step_tick()` only ever calls `Simulator::tick()` (which never issues commands), and every `Build*` command the demo constructors do issue (`new_rail_demo`, `new_aviation_demo`, etc.) runs once at scenario setup, before the ledger exists - there is no live command-execution channel in `transport-cli` today (`GameApp::command_queue` is unused dead state). Wiring construction would have required inventing a new command-dispatch pipeline with no test demanding it; the smallest-honest-integration instruction was to report this rather than build one speculatively. The ledger *category* (`StationConstruction`) already exists and already works correctly wherever a caller does invoke `record_transaction` with it.

## Target Files
- [crates/transport-economy/src/payment.rs](crates/transport-economy/src/payment.rs)
- [crates/transport-economy/src/costs.rs](crates/transport-economy/src/costs.rs)
- [crates/transport-economy/src/tuning.rs](crates/transport-economy/src/tuning.rs)
- [crates/transport-sim/src/revenue.rs](crates/transport-sim/src/revenue.rs)
- [crates/transport-sim/src/running_costs.rs](crates/transport-sim/src/running_costs.rs)
- [crates/transport-sim/src/lib.rs](crates/transport-sim/src/lib.rs)
- [crates/transport-world/src/cargo_packet.rs](crates/transport-world/src/cargo_packet.rs)
- [crates/transport-world/src/entities.rs](crates/transport-world/src/entities.rs)
- [crates/transport-api/src/driver.rs](crates/transport-api/src/driver.rs)
- [crates/transport-dashboard/src/ledger.rs](crates/transport-dashboard/src/ledger.rs)
- [crates/transport-cli/src/app.rs](crates/transport-cli/src/app.rs)
- [crates/transport-cli/src/main.rs](crates/transport-cli/src/main.rs)
- [lean/src/Transport/Payment.lean](lean/src/Transport/Payment.lean)

## Acceptance Criteria & Tests
- `test_infrastructure_maintenance_category_populates_cost_maintenance` (`crates/transport-dashboard/tests/test_dashboard.rs`) - `InfrastructureMaintenance` actually routes into `cost_maintenance`, not merely exists as a variant.
- `test_step_tick_pays_real_cargo_delivery_revenue_into_the_ledger` (`crates/transport-cli/tests/test_cli.rs`) - a hand-computed `delivery_revenue` value (78, derived in the test's doc comment from `count=40, distance=10, transit=0`) is both the real money credited to the company and the exact value recorded as `CargoFreight`; running cost and maintenance are asserted zero in the same tick to isolate the check.
- `test_rail_demo_running_cost_and_maintenance_populate_the_ledger` (`crates/transport-cli/tests/test_cli.rs`) - running a real fleet-and-network scenario (`GameApp::new_rail_demo`) across a `TICKS_PER_PERIOD` boundary produces non-zero `cost_running` and non-zero `cost_maintenance` in the ledger - the specific "never reachable before" regression this task closes.
- `decay_bucket_under_50_ticks_pins_exact_revenue`, `decay_bucket_under_150_ticks_pins_exact_revenue`, `decay_bucket_under_300_ticks_pins_exact_revenue`, `decay_bucket_under_600_ticks_pins_exact_revenue`, `decay_bucket_600_or_more_ticks_pins_exact_revenue`, `penalty_capped_at_max_pins_exact_revenue` (`lean/src/Transport/Payment.lean`) - one `decide`-proved exact value per decay bucket boundary, plus one at the `MAX_PENALTY_PERCENT` clamp.
- All verification gates pass cleanly: `cargo clippy --workspace --locked --all-targets -- -D warnings` (zero warnings), `cargo test --workspace --locked` (275 passed, 0 failed), `cd lean && lake build` (20 jobs, clean), `python3 tools/check_lean_coverage.py` (18 modules, 0 sorry/admit), `python3 tools/test_ctx.py` (9 tests, OK).

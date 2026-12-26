# Coding-Agent Handoff and Simulation Status

Updated 2026-09-13. This file documents the production status of the `openttd-rust` simulation ecosystem.

## Verified Production Baseline

Gates below were re-run on 2026-09-13 at `feat/horizon-3-roads-bridges-aviation`.

- **14 Workspace Crates**:
  - `transport-types`: Fixed-width IDs, arithmetic types, unit primitives, capability tokens, rail/road/bridge-tunnel/aviation vocabularies.
  - `transport-world`: Spatial map storage, entity pools, towns, buildings, industries, stations, trains, road consists, bridges/tunnels, airports.
  - `transport-sim`: Deterministic Capability Microkernel (DCM), 5-phase deterministic tick cycle, ship/rail/road transport slices, A* water and road pathfinding, PBS signaling, AI competitor.
  - `transport-economy`: Pure, integer, saturating-arithmetic economy rules — distance/transit-decay/penalty-aware delivery revenue, per-mode age-adjusted running costs, depreciation and resale, per-entity infrastructure maintenance, and construction costs.
  - `transport-people`: Tiered population, commute journeys, turnstiles, anti-laundering trip economics.
  - `transport-api`: Wait-free ring buffer pub/sub, total-order command ingress bus.
  - `transport-orm`: WAL crash recovery, non-blocking asynchronous snapshotting, generational save/restore.
  - `transport-render`: Agnostic presentation layer, 2:1 dimetric isometric/orthographic camera, Painter's depth sorting, sub-tick interpolation, software framebuffer (BMP/PPM export).
  - `transport-world-render`: Upstream-faithful tile rendering — terrain, water, rail, road, town, industry, airport, bridge/tunnel dispatchers.
  - `transport-tools`: Interaction controller, capability-aware dry-run validation, catchment overlays, ghost previews.
  - `transport-scenario`: Procedural integer map generator, waterway reachability flood-fill, milestone objectives.
  - `transport-dashboard`: Hierarchical RRD ring buffer, multi-scale financial ledger, ASCII sparklines, Prometheus/JSON exporters.
  - `transport-cli`: Runnable CLI binary with live ANSI viewport, telemetry dashboard, interactive/demo modes.
  - `transport-wasm`: WebAssembly bridge and HTML5 Canvas host.

- **348/348 Passing Tests**: `cargo test --workspace --locked` passes 100% across all crates.
- **Zero Compiler & Clippy Warnings**: `cargo clippy --workspace --locked --all-targets -- -D warnings` is clean.
- **Formal Verification in Lean 4**: `lake build` completes in 19 jobs with zero errors — `Transport.lean` plus 16 `Transport.*` proof modules (RoadTopology, BridgeTunnel, Aviation, Render, WorldRender, Atlas, Scenario, Dashboard, Tools, RingBuffer, PeepEconomy, JournalIntegrity, PathfindingBudget, TraceEquivalence, IDValidity, PersonLocation).
- **Automated CI/CD**: `.github/workflows/rust.yml` enforces `cargo check`, `cargo clippy -D warnings`, `cargo test`, `lake build` and `tools/check_lean_coverage.py` on all pushes and PRs.
- **Verified Lean coverage**: every module under `lean/src` is reachable from the `Transport` default target and contains zero `sorry`/`admit` - enforced by `tools/check_lean_coverage.py`, not by convention.

## Transport Modes Implemented

| Mode | Network | Vehicles | Commands |
|---|---|---|---|
| Water | Water tiles, A* with turn-cost penalties | Ships | `BuildStation`, `PurchaseVehicle`, `LoadCargo`/`UnloadCargo` |
| Rail | Track bits, PBS signaling, reservations | Trains + wagon consists | `BuildRail`, `RemoveRail`, `BuildSignal`, `AttachWagon` |
| Road | `RoadBits` topology, road A* | Buses, trucks, goods trucks | `BuildRoad`, `RemoveRoad`, `BuildRoadStop` |
| Air | Airports (small airfield / city / metro) | Aircraft | `BuildAirport`, `DemolishAirport`, `PurchaseAircraft` |
| Crossings | Bridge spans + ramps, tunnel portals | Rail & road modes | `BuildBridge`, `RemoveBridge`, `BuildTunnel`, `RemoveTunnel` |

Command failures are strongly typed (`CommandFailure`) and never mutate `World` state.

## Simulation Status

The simulation operates as a deterministic discrete-tick microkernel:
- Strictly decoupled: The simulation core has **zero** graphics or GUI dependencies.
- Movement, logistics, and passenger commutes execute deterministically across ticks.
- Commands are ordered, validated with non-mutating dry-run tokens, and journaled to WAL.
- Presentation clients (`transport-render`, `transport-world-render`, `transport-cli`, `transport-wasm`) consume egress state read-only and emit staged commands via `transport-api`.

### Economy

The simulation has a real economy (Horizon 4, P1), computed by `transport-economy` and charged/paid on the live tick paths in `transport-sim`:
- **Earns money**: cargo delivered to a station pays distance-and-transit-time-aware revenue (faster and farther pays more, per-cargo penalty factors reduce but never eliminate payment). Selling a vehicle returns a depreciated resale value.
- **Costs money**: every vehicle charges a per-mode, age-adjusted running cost each economy period; every company-owned station, airport, bridge, tunnel and rail/road tile charges periodic infrastructure maintenance regardless of use; `BuildRail`, `BuildRoad`, `BuildStation`, `BuildBridge`, `BuildTunnel`, `BuildAirport` and `PurchaseVehicle` all charge real construction/purchase costs (bridges, tunnels and airports used to build for free).
- All of it is now surfaced through `transport-dashboard`'s `CompanyLedger`: `transport-cli`'s `GameApp::step_tick` records real running cost, infrastructure maintenance and delivery revenue into the ledger every tick (recomputed from the same shared pure helpers the simulator itself charges from, so the ledger cannot drift from what was actually charged), and the CLI's headless run output prints a per-period `revenue`/`running`/`maintenance`/`construction`/`net` breakdown line alongside the existing ASCII financial table.
- Construction costs are not yet wired into that same live ledger recording (see `memory/tasks/h4_01_revenue_costs.md` for why: `transport-cli` has no live command-execution channel today), though the `StationConstruction` ledger category exists and works wherever a caller does record it.
- The payment rule (`transport_economy::delivery_revenue`) is proved in Lean 4 (`lean/src/Transport/Payment.lean`): non-negative, floors at a minimum, monotone in count and distance, antitone in transit time, and pinned to exact hand-computed values at every transit-decay bucket boundary and at the penalty cap.

## Known Gaps

- `cargo fmt --all --check` reports pre-existing diffs (e.g. `crates/transport-api/examples/terminal_sim.rs`). CI does not run `cargo fmt`.
- `web/pkg` is rebuilt by hand with the `wasm-bindgen` CLI version pinned in `Cargo.lock`; nothing checks it is current.
- `PLAN.md` (phases 0-6) and `specs/003-correctness-and-performance-plan.md` are fully consumed. There is no written plan past Horizon 3 — the next horizon still needs to be chosen.

## Running the Simulation

```bash
# Run headless simulation for 100 ticks with dashboard output:
cargo run -p transport-cli -- --ticks 100

# Run live terminal demo with animated ANSI viewport:
cargo run -p transport-cli -- --demo

# Export Prometheus metrics:
cargo run -p transport-cli -- --prometheus

# Export JSON telemetry:
cargo run -p transport-cli -- --json

# Run all workspace tests:
cargo test --workspace --locked

# Enforce the lint gate exactly as CI does:
cargo clippy --workspace --locked --all-targets -- -D warnings

# Build Lean 4 formal proofs:
cd lean && lake build
```

## Agent Harness

- `python3 tools/check_lean_coverage.py` - fails if any `lean/src/**/*.lean` is not compiled by `lake build` or contains an unproven hole.
- `python3 tools/ctx.py status | task | check | test | slice | symbols | update-task` — token-efficient project status and code slicing. Note: `slice`/`symbols` are regex + brace-counting, **not** AST-based.
- `codebase-memory-mcp` graph: re-indexed 2026-09-13 (3223 nodes, 15441 edges), persisted to `.codebase-memory/graph.db.zst`.
  Re-index with: `codebase-memory-mcp cli index_repository --repo-path <repo> --mode full --persistence true`
- `tools/orchestrator.py`, `tools/nvidia_first.py`, `tools/deep_review.py`, `tools/inventory.py`, `tools/compare_cpp_rust.py` (C++ oracle trace diff).

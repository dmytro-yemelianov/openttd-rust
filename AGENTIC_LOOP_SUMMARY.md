# Coding-Agent Handoff and Simulation Status

Updated 2026-09-13. This file documents the production status of the `openttd-rust` simulation ecosystem.

## Verified Production Baseline

Gates below were re-run on 2026-09-13 at `feat/horizon-3-roads-bridges-aviation`.

- **13 Workspace Crates**:
  - `transport-types`: Fixed-width IDs, arithmetic types, unit primitives, capability tokens, rail/road/bridge-tunnel/aviation vocabularies.
  - `transport-world`: Spatial map storage, entity pools, towns, buildings, industries, stations, trains, road consists, bridges/tunnels, airports.
  - `transport-sim`: Deterministic Capability Microkernel (DCM), 5-phase deterministic tick cycle, ship/rail/road transport slices, A* water and road pathfinding, PBS signaling, AI competitor.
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

- **173/173 Passing Tests**: `cargo test --workspace --locked` passes 100% across all crates.
- **Zero Compiler & Clippy Warnings**: `cargo clippy --workspace --locked --all-targets -- -D warnings` is clean.
- **Formal Verification in Lean 4**: `lake build` completes in 19 jobs with zero errors — `Transport.lean` plus 16 `Transport.*` proof modules (RoadTopology, BridgeTunnel, Aviation, Render, WorldRender, Atlas, Scenario, Dashboard, Tools, RingBuffer, PeepEconomy, JournalIntegrity, PathfindingBudget, TraceEquivalence, IDValidity, PersonLocation).
- **Automated CI/CD**: `.github/workflows/rust.yml` enforces `cargo check`, `cargo clippy -D warnings`, `cargo test` and `lake build` on all pushes and PRs.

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

## Known Gaps

- `lean/src/*.lean` top-level modules (`TileIndex`, `CargoConservation`, `IDValidity`, `OrderListSharing`, `Pathfinding`, `PersonLocation`, `VehicleOrder`, `Main`) are **not** imported by `Transport.lean`, so `lake build` and CI never compile them. `lean/src/TileIndex.lean` still contains 2 `sorry`s; its proven replacement lives in `Transport.lean`. Either delete the legacy files or wire them into the default target.
- `cargo fmt --all --check` reports pre-existing diffs (e.g. `crates/transport-api/examples/terminal_sim.rs`). CI does not run `cargo fmt`.
- `wasm-pack` is not installed locally; `web/pkg` is rebuilt through `wasm-bindgen`.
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

- `python3 tools/ctx.py status | task | check | test | slice | symbols | update-task` — token-efficient project status and code slicing. Note: `slice`/`symbols` are regex + brace-counting, **not** AST-based.
- `codebase-memory-mcp` graph: re-indexed 2026-09-13 (3223 nodes, 15441 edges), persisted to `.codebase-memory/graph.db.zst`.
  Re-index with: `codebase-memory-mcp cli index_repository --repo-path <repo> --mode full --persistence true`
- `tools/orchestrator.py`, `tools/nvidia_first.py`, `tools/deep_review.py`, `tools/inventory.py`, `tools/compare_cpp_rust.py` (C++ oracle trace diff).

# Architecture Map (`memory/architecture.md`)

Updated 2026-09-13. 13 workspace crates.

## Crate Dependency Hierarchy

```
 transport-cli   transport-wasm            (Hosts: terminal, browser)
        \           /
   transport-render / transport-world-render / transport-tools / transport-scenario / transport-dashboard
                      \  (Presentation & authoring, read-only egress)
       transport-api  (Facade / Event Dispatch / Ingress bus)
         /         \
transport-people    transport-orm  (Snapshots & Persistence)
         \         /
        transport-sim      (DCM kernel: 5-phase tick, commands, solvers, drivers)
             |
       transport-world     (Map, Tiles, Entities, Towns, Industries, Rail/Road/Air infra)
             |
       transport-types     (IDs, Units, Enums, Errors, Capabilities)
```

## Crate Responsibilities & Boundaries

| Crate | Responsibility | Key Symbols / Entry Points | Depends On |
|---|---|---|---|
| [`transport-types`](crates/transport-types/) | Fundamental scalar types, newtypes, units, error enum, IDs | `CompanyID`, `VehicleID`, `TileIndex`, `Money`, `Ticks`, `Error` | None |
| [`transport-world`](crates/transport-world/) | Spatial grid, tile storage, entities, definition tables | `Map`, `Tile`, `Company`, `Vehicle`, `Station`, `Engine`, `Cargo` | `transport-types` |
| [`transport-sim`](crates/transport-sim/) | Deterministic tick progression, command queues, order loop | `Simulator`, `World`, `Command`, `CommandResult`, `tick()` | `types`, `world` |
| [`transport-orm`](crates/transport-orm/) | Durable snapshot serialization and state envelopes | `save_snapshot()`, `load_snapshot()`, `Error` | `types`, `world`, `sim` |
| [`transport-people`](crates/transport-people/) | Persistent travelers, journeys, boarding contracts | `PeopleSimulator`, `Person`, `Journey`, `Assignment` | `types`, `world`, `sim` |
| [`transport-api`](crates/transport-api/) | Public facade, external event publication | `Event` | All crates |
| [`transport-render`](crates/transport-render/) | Backend-agnostic presentation: camera, depth sort, software framebuffer | `Camera`, `Scene`, `SoftwareBackend` | `types`, `world`, `sim` |
| [`transport-world-render`](crates/transport-world-render/) | Upstream-faithful tile rendering and sprite dispatch | `tiles::{terrain, water, rail, road, town, industry, airport, bridge_tunnel}` | `render`, `world` |
| [`transport-tools`](crates/transport-tools/) | Interaction controller, dry-run validation, ghost previews, catchment overlays | `Tool`, `Validator`, `Preview` | `sim`, `world` |
| [`transport-scenario`](crates/transport-scenario/) | Procedural map generation, reachability, milestone objectives | `generator` | `world`, `sim` |
| [`transport-dashboard`](crates/transport-dashboard/) | RRD telemetry rings, financial ledger, Prometheus/JSON export | ring buffers, exporters | `sim` |
| [`transport-cli`](crates/transport-cli/) | Runnable binary: ANSI viewport, demo/interactive modes | `App`, `TerminalView` | all |
| [`transport-wasm`](crates/transport-wasm/) | WebAssembly bridge and HTML5 Canvas host | `WasmEngine` | all |

## Upstream Oracle Boundary

- Upstream OpenTTD is located at `../OpenTTD` (referenced in [`upstream.json`](upstream.json)).
- Queries to upstream C++ logic should be routed via `codebase-memory-mcp` using `project_name="OpenTTD"`.
- Do not import C++ files directly into this workspace.

## Deterministic Capability Microkernel (DCM) Implementation

- **Kernel Coordinator ([crates/transport-sim/src/kernel/mod.rs](crates/transport-sim/src/kernel/mod.rs))**:
  - Authoritative coordinator managing the single-source-of-truth `World`, deterministic 5-phase dispatch (`Ingress`, `Solvers`, `Drivers`, `Commit`, `Egress`), and transaction commit.
  - Formally modeled and proven monotonic & deterministic in [lean/src/Transport.lean](lean/src/Transport.lean).
- **Capability Tokens ([crates/transport-types/src/capability.rs](crates/transport-types/src/capability.rs))**:
  - `CapabilityToken::System`, `CapabilityToken::Company(CompanyID)`, `CapabilityToken::Observer`.
  - Staged intents (`KernelIntent`) must present valid capabilities before mutating company funds, vehicle coordinates, or station goods during `Phase::Commit`.
- **Subsystem Drivers ([crates/transport-sim/src/drivers/](crates/transport-sim/src/drivers/))**:
  - `MovementDriver`: Vehicle schedule traversal and single-tile coordinate stepping.
  - `LogisticsDriver`: Station docking, cargo loading, unloading, and capacity limits.
  - `EconomyDriver`: Vehicle running costs and periodic financial balancing.
- **Fault Isolation & Rollback**:
  - Subsystem driver errors abort intent staging without polluting or corrupting authoritative `World` state.
- **High Throughput**:
  - Validated up to **1.65M ticks/s** (small fleets) and **17,200+ ticks/s** (1,000-vehicle fleets) with zero per-tick heap allocations.

## Transport Mode Subsystems

- **Water**: A* over water tiles with turn-cost penalties (`transport-sim/src/solvers/`).
- **Rail**: track bits, PBS signaling and reservations, train consists with physics (`transport-world/src/train.rs`).
- **Road**: `RoadBits` topology, deterministic road A* (`transport-sim/src/solvers/road_path.rs`), bus/truck consists with slope-aware acceleration (`transport-world/src/road.rs`).
- **Air**: airport classes with runway/taxiway/terminal layouts, aircraft movement states (`transport-world/src/aviation.rs`).
- **Crossings**: bridge spans/ramps and tunnel portals with clearance and slope validation (`transport-world/src/bridge_tunnel.rs`).

Each mode has a Lean 4 counterpart under `lean/src/Transport/` (`RoadTopology`, `BridgeTunnel`, `Aviation`, ...) compiled by `lake build`.

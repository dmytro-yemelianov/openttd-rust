# Task 03_water_a_star: Deterministic A* Water Pathfinding with Turn Penalties ([memory/tasks/03_water_a_star.md](memory/tasks/03_water_a_star.md))

## Status: COMPLETED (Phase 3 - Step 2)

## Problem Description
- Plain grid A* without directional awareness produced unnatural zig-zag paths across open water.
- Ships suffered excessive rotation and jerky movement when multiple paths had identical Manhattan distances.
- `TileDirection` in `transport-types` was previously unreferenced.

## Objective & Scope
1. **Directional Awareness & Turn Cost Penalties**:
   - `SearchBuffers` tracks incoming `Option<TileDirection>` per tile.
   - Configurable `turn_penalty` (default: 4, 3x for 180° reversals).
   - Scaled base step cost (10 per orthogonal tile) with admissible Manhattan heuristic ($h \times 10$).
2. **Deterministic Open-Water Smoothing**:
   - Eliminates zig-zagging across open lakes: path from (1, 1) to (8, 8) produces at most 1 turn.
   - Reconstructed paths remain 100% deterministic without memory allocation in hot path.
3. **Budget & Collision Boundaries**:
   - Expansion budget limits strictly preserved.
   - Obstacle avoidance around land barriers maintained.

## Target Files
- [crates/transport-sim/src/solvers/water_path.rs](crates/transport-sim/src/solvers/water_path.rs)
- [crates/transport-sim/tests/test_water_pathfinding.rs](crates/transport-sim/tests/test_water_pathfinding.rs)

## Acceptance Criteria & Tests
- Regression tests added and verified in [crates/transport-sim/tests/test_water_pathfinding.rs](crates/transport-sim/tests/test_water_pathfinding.rs):
  - `test_pathfinder_straight_line_turn_penalty_eliminates_zig_zag`
  - `test_direction_between_and_turn_cost_reversal`
  - `test_pathfinder_circumnavigates_land_obstacle`
  - `test_pathfinder_respects_expansion_budget`
  - `test_pathfinder_identifies_unreachable_target`
  - `test_ship_navigation_circumnavigates_peninsula`
- All verification gates passed cleanly (111/111 tests, zero clippy warnings, 16/16 Lean proofs).

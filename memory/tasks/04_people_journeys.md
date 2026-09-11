# Task 04_people_journeys: Persistent Person Identities, Multi-Leg Journeys & Turnstiles ([memory/tasks/04_people_journeys.md](memory/tasks/04_people_journeys.md))

## Status: COMPLETED (Phase 4 - Step 1)

## Problem Description
- Peeps previously supported single-hop station trips, lacking multi-leg journey transitions across interchange stations.
- Turnstile admission needed strict wallet balance checks to ensure passengers only board if they can afford fare.
- Hot-path heap allocations existed in `PeopleDriver::execute_phase`.

## Objective & Scope
1. **Multi-Leg Journey Progression**:
   - `Peep` multi-leg journey state: `journey_legs: Vec<StationID>` and `current_leg: usize`.
   - Seamless interchange at transfer docks: alighting from vehicle 1 transitions peep to `InStationQueue` for vehicle 2.
   - Final completion only when the final destination leg is reached.
2. **Turnstile Fare Enforcement**:
   - Verifies passenger wallet affordability (`wallet >= fare`) before admission.
   - Non-affording passengers remain queued or rejected without blocking paying passengers.
3. **Hot-Path Optimization**:
   - Replaced temporary allocations in driver tick with reusable scratch buffers (`scratch_alighting`, `scratch_admitted`, `scratch_unadmitted`).
   - Zero heap allocations in driver hot path.

## Target Files
- [crates/transport-people/src/driver.rs](crates/transport-people/src/driver.rs)
- [crates/transport-people/src/peep.rs](crates/transport-people/src/peep.rs)
- [crates/transport-types/src/unit.rs](crates/transport-types/src/unit.rs)
- [crates/transport-people/tests/test_people_journeys.rs](crates/transport-people/tests/test_people_journeys.rs)

## Acceptance Criteria & Tests
- Regression tests added and verified in [crates/transport-people/tests/test_people_journeys.rs](crates/transport-people/tests/test_people_journeys.rs):
  - `test_multi_leg_journey_transfer_and_completion`
  - `test_turnstile_affordability_enforcement`
- All verification gates passed cleanly (113/113 tests, zero clippy warnings, 16/16 Lean proofs).

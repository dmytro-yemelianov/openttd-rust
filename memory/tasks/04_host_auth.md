# Task 04_host_auth: Host Authorization & Manifest Invariants ([memory/tasks/04_host_auth.md](memory/tasks/04_host_auth.md))

## Status: COMPLETED (Phase 4 - Step 2)

## Problem Description
- Intent execution and client commands require strict capability authorization: read-only `Observer` tokens must be barred from mutating state.
- Vehicle manifests require verified invariants (seaworthiness check, crew requirements, strict capacity non-overflow).

## Objective & Scope
1. **Capability Authorization Verification**:
   - `CapabilityToken::can_mutate_company` strictly enforced on company finances and asset creation.
   - `Observer` tokens rejected on mutating intents with `DriverError::Unauthorized(CapabilityToken::Observer)`.
   - Cross-company mutation attempts rejected with `DriverError::Unauthorized(CapabilityToken::Company(...))`.
2. **Vehicle Manifest & Seaworthiness Invariants**:
   - `VehicleManifest::is_seaworthy`: validates presence of certified Captain and capacity compliance.
   - Passenger count cannot exceed `passenger_capacity`.
3. **Deterministic Integration Tests**:
   - Verified unprivileged / observer tokens fail to mutate company funds.
   - Verified seaworthiness gating for vessel operations.

## Target Files
- [crates/transport-types/src/capability.rs](crates/transport-types/src/capability.rs)
- [crates/transport-people/src/manifest.rs](crates/transport-people/src/manifest.rs)
- [crates/transport-sim/src/kernel/mod.rs](crates/transport-sim/src/kernel/mod.rs)
- [crates/transport-people/tests/test_host_auth.rs](crates/transport-people/tests/test_host_auth.rs)

## Acceptance Criteria & Tests
- Regression tests in [crates/transport-people/tests/test_host_auth.rs](crates/transport-people/tests/test_host_auth.rs):
  - `test_capability_authorization_rejects_observer_and_cross_company`
  - `test_manifest_seaworthiness_and_capacity_invariants`
- All verification gates pass (115/115 tests, zero clippy warnings, 16/16 Lean proofs).

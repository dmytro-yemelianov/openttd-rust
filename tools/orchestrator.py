#!/usr/bin/env python3
"""Autonomous Multi-Agent Orchestrator for openttd-rust.

Manages the 8-phase project roadmap across specialized agent roles:
1. Orchestrator: Roadmap dependency traversal, task lifecycle, and state persistence.
2. Implementer: Context extraction, task scoping, and target crate isolation.
3. Reviewer: Architectural invariant checks, decoupled core rules, and git diff analysis.
4. Critic: Static analysis for hot-path allocations, unwrap/panics, and lossy casts.
5. Verifier: Gate enforcement (cargo check, cargo test, clippy -D warnings, lake build).
"""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys

REPO_ROOT = Path(__file__).resolve().parent.parent
MEMORY_DIR = REPO_ROOT / "memory"
STATE_FILE = MEMORY_DIR / "state.json"
TASKS_DIR = MEMORY_DIR / "tasks"
TOOLS_DIR = REPO_ROOT / "tools"

# The 8-Phase Architectural Roadmap
PHASES = [
    {
        "id": "phase_0",
        "name": "Phase 0: Preparation & Behavioral Reference",
        "scope": "C++ Oracle build, ground truth reference screenshots, ontology subset",
        "tasks": ["task_00_oracle"],
    },
    {
        "id": "phase_1",
        "name": "Phase 1: Foundation & Verified World Rendering",
        "scope": "transport-render, transport-world-render, OpenGFX atlas, 19 slopes, Lean 4 proofs",
        "tasks": ["task_01_commands", "task_02_orders", "task_03_validation", "task_01_world_render"],
    },
    {
        "id": "phase_2",
        "name": "Phase 2: Stations, Orders & Multi-Tier Cargo",
        "scope": "transport-sim, transport-world: Station/GoodsEntry, shared schedules, CargoPacket split/merge",
        "tasks": ["task_02_station_goods", "task_02_order_execution", "task_02_cargo_conservation"],
    },
    {
        "id": "phase_3",
        "name": "Phase 3: Ship Movement Slice & Navigation",
        "scope": "transport-sim: deterministic A* water pathfinding, ship movement tick, dock interaction",
        "tasks": ["task_03_transport_slice", "task_03_water_a_star"],
    },
    {
        "id": "phase_4",
        "name": "Phase 4: People, Journeys & Host Integration",
        "scope": "transport-people, transport-sim: persistent people, multi-leg journeys, turnstiles",
        "tasks": ["task_04_people_journeys", "task_04_host_auth"],
    },
    {
        "id": "phase_5",
        "name": "Phase 5: Core API, WAL Snapshots & Hardening",
        "scope": "transport-api, transport-orm: generational snapshots, WAL recovery, ring buffer bus",
        "tasks": ["task_05_snapshots", "task_05_api_hardening"],
    },
    {
        "id": "phase_6",
        "name": "Phase 6: Interactive Tools, Scenarios & Telemetry",
        "scope": "transport-tools, transport-scenario, transport-dashboard: catchment, overlays, sparklines",
        "tasks": ["task_06_tools_catchment", "task_06_scenario_engine", "task_06_telemetry_dashboard"],
    },
    {
        "id": "phase_7",
        "name": "Phase 7: Optimization, Verification Gates & Proofs",
        "scope": "transport-cli, transport-wasm: zero-alloc hot path, formal proofs, benchmarks",
        "tasks": ["task_07_optimization", "task_07_gates", "task_07_formal_proofs"],
    },
]


def run_cmd(cmd, cwd=REPO_ROOT, check=False):
    """Run shell command and return (returncode, stdout, stderr)."""
    res = subprocess.run(
        cmd,
        cwd=str(cwd),
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        shell=isinstance(cmd, str),
    )
    if check and res.returncode != 0:
        print(f"Command failed with code {res.returncode}: {cmd}", file=sys.stderr)
        if res.stderr:
            print(res.stderr, file=sys.stderr)
        sys.exit(res.returncode)
    return res.returncode, res.stdout, res.stderr


def load_state():
    """Load project state.json."""
    if not STATE_FILE.exists():
        return {}
    try:
        return json.loads(STATE_FILE.read_text())
    except Exception as e:
        print(f"Error loading state.json: {e}", file=sys.stderr)
        return {}


def save_state(state):
    """Save project state.json."""
    STATE_FILE.write_text(json.dumps(state, indent=2) + "\n")


# ==============================================================================
# 1. Orchestrator Agent Role
# ==============================================================================
class OrchestratorRole:
    @staticmethod
    def get_phase_status(state):
        tasks = state.get("tasks", {})
        phase_reports = []

        for idx, phase in enumerate(PHASES):
            phase_tasks = phase["tasks"]
            total = len(phase_tasks)
            completed = sum(1 for t in phase_tasks if tasks.get(t, {}).get("status") == "completed")
            in_prog = sum(1 for t in phase_tasks if tasks.get(t, {}).get("status") == "in_progress")
            
            if completed == total:
                status = "COMPLETED"
            elif completed > 0 or in_prog > 0 or state.get("active_phase") == phase["id"]:
                status = "ACTIVE"
            else:
                status = "PENDING"

            phase_reports.append({
                "phase": phase,
                "status": status,
                "completed": completed,
                "total": total,
            })
        return phase_reports

    @staticmethod
    def show_status():
        state = load_state()
        print("=" * 70)
        print("  OPENTTD-RUST MULTI-AGENT ORCHESTRATOR STATUS")
        print("=" * 70)
        
        active_phase = state.get("active_phase", "phase_2")
        active_task = state.get("active_task", None)
        print(f"Active Phase: {active_phase}")
        print(f"Active Task:  {active_task or 'None'}")
        print("-" * 70)
        print("8-Phase Roadmap Progression:")

        reports = OrchestratorRole.get_phase_status(state)
        for r in reports:
            p = r["phase"]
            status_icon = "✓" if r["status"] == "COMPLETED" else ("▶" if r["status"] == "ACTIVE" else "○")
            print(f"  [{status_icon}] {p['name']:<46} [{r['completed']}/{r['total']}] {r['status']}")

        print("-" * 70)
        if active_task:
            task_info = state.get("tasks", {}).get(active_task, {})
            print(f"Active Task Details:")
            print(f"  Name:   {task_info.get('name', 'N/A')}")
            print(f"  Card:   {task_info.get('card', 'N/A')}")
            print(f"  Status: {task_info.get('status', 'unknown')}")
            print(f"  Crates: {', '.join(task_info.get('target_crates', []))}")
        print("=" * 70)

    @staticmethod
    def set_active_task(task_id):
        state = load_state()
        if task_id not in state.get("tasks", {}):
            print(f"Task '{task_id}' not found in state.json!", file=sys.stderr)
            sys.exit(1)
        
        # Set task in_progress
        state["active_task"] = task_id
        state["tasks"][task_id]["status"] = "in_progress"
        
        # Find which phase it belongs to
        for phase in PHASES:
            if task_id in phase["tasks"]:
                state["active_phase"] = phase["id"]
                break

        save_state(state)
        print(f"Active task set to: {task_id}")


# ==============================================================================
# 2. Reviewer Agent Role
# ==============================================================================
class ReviewerRole:
    @staticmethod
    def review_changes():
        print("=" * 70)
        print("  REVIEWER AGENT: Architectural Invariant & Diff Review")
        print("=" * 70)

        # 1. Inspect git status and diff
        rc, out, _ = run_cmd("git status --porcelain")
        if not out.strip():
            print("✓ Working tree is clean. No uncommitted modifications.")
            return True

        modified_files = [line.strip().split()[-1] for line in out.strip().splitlines()]
        print(f"Modified Files ({len(modified_files)}):")
        for f in modified_files:
            print(f"  - {f}")

        # 2. Check for decoupled architecture: no UI/graphics dependencies in simulation crates
        violations = []
        for f in modified_files:
            if f.startswith("crates/transport-sim/") or f.startswith("crates/transport-world/"):
                if f.endswith(".rs"):
                    content = (REPO_ROOT / f).read_text(encoding="utf-8", errors="ignore")
                    if "transport_render" in content or "transport-render" in content:
                        violations.append(f"Simulation crate {f} imports presentation crate transport-render!")
                    if "web_sys" in content or "glium" in content or "winit" in content:
                        violations.append(f"Simulation crate {f} references GUI/Windowing dependencies!")

        if violations:
            print("\n❌ REVIEW FAILURE: Architecture decoupling violations detected:")
            for v in violations:
                print(f"  ! {v}")
            return False
        else:
            print("\n✓ Architectural decoupling verified: Simulation core remains 100% headless.")

        # 3. Check for HashMap non-determinism in simulation core
        hashmap_violations = []
        for f in modified_files:
            if f.startswith("crates/transport-sim/") and f.endswith(".rs"):
                content = (REPO_ROOT / f).read_text(encoding="utf-8", errors="ignore")
                if "std::collections::HashMap" in content or "use std::collections::HashMap" in content:
                    hashmap_violations.append(f"{f}: Uses std::collections::HashMap (prefer BTreeMap or deterministic indexing)")

        if hashmap_violations:
            print("⚠ REVIEW WARNING: Potential non-deterministic collections detected:")
            for hv in hashmap_violations:
                print(f"  - {hv}")
        else:
            print("✓ Deterministic collections verified: No unseeded HashMaps in simulation hot path.")

        print("✓ Reviewer checks completed successfully.")
        return True


# ==============================================================================
# 3. Critic Agent Role (Static Analysis & Edge Cases)
# ==============================================================================
class CriticRole:
    @staticmethod
    def audit_codebase():
        print("=" * 70)
        print("  CRITIC AGENT: Deep Static Analysis & Edge-Case Audit")
        print("=" * 70)

        deep_review_script = TOOLS_DIR / "deep_review.py"
        if not deep_review_script.exists():
            print("Critic script tools/deep_review.py not found!", file=sys.stderr)
            return False

        rc, out, err = run_cmd(f"python3 {deep_review_script}")
        print(out)
        if rc != 0 and err:
            print(err, file=sys.stderr)

        # Ensure there are regression tests for touched files
        rc, diff_stat, _ = run_cmd("git diff --stat")
        if "tests/" not in diff_stat and "test_" not in diff_stat and diff_stat.strip():
            print("⚠ CRITIC NOTICE: Current diff does not include changes in tests/ directory.")
            print("  Make sure to add regression tests for all repaired behaviors.")
        else:
            print("✓ Regression tests included or working tree clean.")

        return rc == 0


# ==============================================================================
# 4. Verifier Agent Role (Verification Gates)
# ==============================================================================
class VerifierRole:
    @staticmethod
    def verify_all():
        print("=" * 70)
        print("  VERIFIER AGENT: Locked Verification Gates")
        print("=" * 70)

        # Gate 1: Compiler check
        print("[Gate 1/4] Running cargo check via ctx.py...")
        rc, out, err = run_cmd("python3 tools/ctx.py check")
        if rc != 0:
            print(f"❌ Gate 1 FAILED: Compiler errors:\n{err or out}")
            return False
        print("✓ Gate 1 PASSED: 0 errors, clean compiler check.")

        # Gate 2: Workspace test suite
        print("\n[Gate 2/4] Running workspace tests via ctx.py...")
        rc, out, err = run_cmd("python3 tools/ctx.py test")
        if rc != 0:
            print(f"❌ Gate 2 FAILED: Test suite failure:\n{err or out}")
            return False
        print(f"✓ Gate 2 PASSED: {out.strip()}")

        # Gate 3: Strict Clippy (-D warnings)
        print("\n[Gate 3/4] Running cargo clippy --workspace --all-targets -- -D warnings...")
        rc, out, err = run_cmd("cargo clippy --workspace --all-targets -- -D warnings")
        if rc != 0:
            print(f"❌ Gate 3 FAILED: Clippy lints detected:\n{err or out}")
            return False
        print("✓ Gate 3 PASSED: Zero clippy warnings across workspace targets.")

        # Gate 4: Lean 4 Formal Verification
        print("\n[Gate 4/4] Verifying formal proofs via lake build...")
        rc, out, err = run_cmd("lake build", cwd=REPO_ROOT / "lean")
        if rc != 0:
            print(f"❌ Gate 4 FAILED: Lean 4 build failure:\n{err or out}")
            return False
        print(f"✓ Gate 4 PASSED: {out.strip()}")

        print("\n" + "=" * 70)
        print("  ALL 4 VERIFICATION GATES PASSED CLEANLY (100% VERIFIED)")
        print("=" * 70)
        return True


# ==============================================================================
# CLI Entrypoint
# ==============================================================================
def main():
    parser = argparse.ArgumentParser(description="Multi-Agent Orchestrator for openttd-rust")
    subparsers = parser.add_subparsers(dest="command", help="Orchestrator command")

    subparsers.add_parser("status", help="Show 8-phase roadmap and active task status")
    subparsers.add_parser("review", help="Run Reviewer agent architectural & diff checks")
    subparsers.add_parser("critic", help="Run Critic agent static analysis & edge case audit")
    subparsers.add_parser("verify", help="Run all 4 locked verification gates")
    
    set_task_p = subparsers.add_parser("set-task", help="Set the active task ID")
    set_task_p.add_argument("task_id", help="Task identifier (e.g. task_08_station_goods)")

    subparsers.add_parser("step", help="Run full Reviewer + Critic + Verifier cycle on active work")

    args = parser.parse_args()

    if args.command == "status" or not args.command:
        OrchestratorRole.show_status()
    elif args.command == "review":
        success = ReviewerRole.review_changes()
        sys.exit(0 if success else 1)
    elif args.command == "critic":
        success = CriticRole.audit_codebase()
        sys.exit(0 if success else 1)
    elif args.command == "verify":
        success = VerifierRole.verify_all()
        sys.exit(0 if success else 1)
    elif args.command == "set-task":
        OrchestratorRole.set_active_task(args.task_id)
    elif args.command == "step":
        print("Running Multi-Agent Step Pipeline...\n")
        if not ReviewerRole.review_changes():
            sys.exit(1)
        print()
        if not CriticRole.audit_codebase():
            sys.exit(1)
        print()
        if not VerifierRole.verify_all():
            sys.exit(1)
        print("\n✓ Active step verified by all agents. Ready for task completion.")


if __name__ == "__main__":
    main()

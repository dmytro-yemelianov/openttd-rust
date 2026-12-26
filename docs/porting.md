# How code is ported from OpenTTD

The method comes from [NetHackED](https://github.com/dmytro-yemelianov/NetHackED), a port of NetHack from C to Rust.
Its one rule: **data and logic come from the C++ source, never from memory, and the real C++ gives the expected values.**

## A slice

1. **Pick** one behaviour a player can see, not one C++ branch. [parity.md](parity.md) lists what nobody has touched.
2. **Read** the C++ through its sheet: `python3 tools/port/cpp_index.py --sheet UpdateStationRating` prints the function
   with file:line, the functions it calls and its random draws. The C++ tree is only read, never edited.
3. **Record** what the real C++ answers: add a case to `tools/port/oracle/driver.cpp` and a line to `traces.tsv`, then run
   `tools/port/oracle/record.sh`. It links the driver to OpenTTD's own object files, so it repeats no upstream logic.
4. **Replay** the trace in a Rust test and see it fail (`crates/transport-world-render/tests/test_openttd_oracle.rs` is
   the pattern: it reports every case that differs).
5. **Port**, keeping the order of the C++ branches and random draws. Cite the function: `/// C++: landscape.cpp ApplyFoundationToSlope`.
6. **Log** each difference that stays in [findings.md](findings.md), then run `python3 tools/port/cpp_index.py --join`.

[memory/safeguards.md](../memory/safeguards.md) still holds: a limit of OpenTTD is not copied blindly. Such a deliberate
difference is a row in findings.md with the status `by design`.

## What counts as proof

| Claim | Needs |
|---|---|
| cited | a `C++:` comment. Says where the code came from, not that it is right |
| checked | a Rust test that replays a trace of that function |
| "matches OpenTTD" in a comment, a document or a release | checked |

A fixture that our own Rust wrote is a regression test. It is not an oracle.

`record.sh` calls any function that needs no running game. Behaviour over many ticks comes from `record_game.sh`: it plays
the real game without a window, with a fixed seed, and an AI (`tools/port/oracle/game/main.nut`) builds, drives and logs
the state at every tick. To record more, add a function there. An AI cannot see everything, but it sees positions, speeds,
cargo, ratings, prices and money.

## Guards

- **Weakened tests.** A commit that removes a test or an assert, ignores a test or changes an expected value names it in
  its message: `Test-change: <test name>: <reason>`. CI and the `commit-msg` hook refuse it otherwise.
- **Code shape.** Functions up to 60 lines, files up to 500; what is over the limit already must not grow. The
  `pre-commit` hook checks the staged files (`tools/port/check_code_shape.py`). It is not a step of CI.
- **Citations.** CI fails when a `C++:` comment names a function that does not exist in that file.
- `tools/port/setup_hooks.sh` turns the hooks on, once per clone. `git commit --no-verify` skips them.
- `tools/port/check_all.sh` runs every step of CI locally, read from the workflow file.

## Moving to another OpenTTD

`upstream.json` pins the commit; both tools refuse any other. To move: change the pin, rebuild OpenTTD, run
`cpp_index.py --build` and `record.sh`. The diff of `tests/oracle/` and `tools/port/cpp-functions.tsv` is the list of what changed. Do nothing else in that pull request.

## Why no AST

The index finds functions by OpenTTD's coding style, not with clang. Compared on five large files (economy, station,
landscape, town, train; 2026-12-26), clang's AST found the same functions except those written inside a class body
(indexed since, without the class name) and lambdas, at 2 to 3 GB of JSON and 8 to 30 seconds per file. If a port ever needs an exact call graph (overloads, virtual
calls), run clang on the one file in question with the command in `build/compile_commands.json`.

## Not taken from NetHackED

Lane worktrees, briefs, cards and cost metrics (made for a dozen parallel agents), the clang call graph, table
extraction and the upstream watch. Take them when a port is large enough to need them.

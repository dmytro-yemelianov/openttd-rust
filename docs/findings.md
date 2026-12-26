# Findings

Each known difference between our Rust and OpenTTD, and each problem of the tools. A row cites C++ and Rust.

**Status:** `open`, `fixed`, `by design` (with the reason), `owner` (a decision is needed). C++ paths are relative to `src/`.

| ID | C++ | Rust | Difference | Status |
|---|---|---|---|---|
| F1 | landscape.cpp ApplyFoundationToSlope | transport-world-render/src/foundation.rs | Inclined foundations gave a saddle (`EW`, `NS`) instead of a ramp; a steep slope was raised by one level, not two | fixed, trace `apply_foundation` |
| F2 | landscape.h InverseRemapCoords | transport-world-render/src/coords.rs | Rounded towards zero, so negative coordinates were one off; OpenTTD rounds down | fixed, trace `inverse_remap_coords` |
| F3 | slope_type.h `SLOPE_STEEP_*` | transport-world-render/src/slope.rs | The steep constants had one raised corner; a steep slope has three | fixed, trace `apply_foundation` |
| F4 | economy.cpp GetTransportedGoodsIncome | transport-economy/src/payment.rs | Another formula, with one price for every cargo | fixed, trace `cargo_income` |
| F5 | core/random_func.cpp Randomizer::Next | transport-scenario/src/generator.rs | Another generator (Xoshiro256**), so no run can draw the same numbers as OpenTTD | owner: trace `random` is recorded |
| F6 | station_base.h `INITIAL_STATION_RATING`, station_cmd.cpp UpdateStationRating | transport-world/src/definitions.rs `tick_decay` | A rating starts at 130, not 175, and only falls with time since the last pickup; OpenTTD updates it every 185 ticks from speed, age, waiting cargo and more | open |
| F7 | landscape.cpp GetPartialPixelZ | none | The height inside a sloped tile is not modelled | open, trace `partial_pixel_z` is recorded |
| F8 | economy.cpp GetTransportedGoodsIncome | transport-economy/src/payment.rs `transported_goods_income` | Huge products saturate; OpenTTD wraps at 32 bits. No NewGRF callback, no inflation | by design |
| F9 | timer/timer_game_tick.h `CARGO_AGING_TICKS` | transport-sim (movement) | Our vehicles cross a tile per tick, many times faster than in OpenTTD, so cargo rarely gets old and lateness hardly costs anything | open |
| F10 | economy.cpp (running costs, prices) | transport-economy/src/tuning.rs | Running costs, maintenance and prices were tuned by hand for the old, 2 to 4 times lower income, so the game is easier until they are ported too | open |
| F11 | none | transport-world/src/road.rs `default_goods_truck` | The goods truck carries cargo 3, which is oil; goods are 4 | open |

## Tools

| ID | Where | Problem | Status |
|---|---|---|---|
| T1 | crates/transport-sim/fixtures/oracle_ship_voyage.json | Was called a "golden reference" of OpenTTD, but it held the income of our own old formula and a ship that crosses a tile every tick. Now named a regression fixture | fixed |
| T2 | tools/port/cpp_index.py | Functions written inside a class body are not indexed | open |
| T3 | tools/port/oracle | Only functions that need no running game can be recorded | open |
| T4 | crates/transport-world-render | No other crate depends on it: the CLI and the web client draw through `transport-render`. The code with slopes, foundations and sprite sorting is tested but never shown | open |

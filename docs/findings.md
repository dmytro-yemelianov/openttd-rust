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
| F9 | vehicle_base.h, ground_vehicle.cpp, ship_cmd.cpp (movement) | transport-world/src/motion.rs, transport-sim/src/driving.rs | Vehicles crossed a tile per tick, 30 to 60 times too fast. Ships, trains and road vehicles now follow the ported rule. Aircraft still fly a tile per tick; a vehicle still stops, unloads and loads at once on arrival | open: aircraft, loading time |
| F10 | economy.cpp (running costs, prices) | transport-world engine tables, transport-economy/src/tuning.rs | Prices, running costs and speeds of ships, trains, wagons and road vehicles, and prices and running costs of aircraft, are now those of OpenTTD (trace `engine_prices`). Building, infrastructure upkeep and depreciation are still our own (trace `build_prices` is recorded, not used). Running costs are charged monthly, not daily | open: building, upkeep, depreciation |
| F11 | none | transport-world/src/road.rs `default_goods_truck` | The goods truck carried cargo 3, which is oil | fixed |
| F12 | timer/timer_game_tick.h `DAY_TICKS` | transport-sim `TICKS_PER_MONTH` | A month was 100 ticks. It is now 30 days of 74 ticks, and a year 365 days; months of 28 to 31 days need a calendar | open: calendar |
| F13 | ground_vehicle.cpp GetAcceleration | transport-world/src/motion.rs | Flat straight driving only: no slopes, curves, braking or bridge limits | open |

## Tools

| ID | Where | Problem | Status |
|---|---|---|---|
| T1 | crates/transport-sim/fixtures/oracle_ship_voyage.json | Was called a "golden reference" of OpenTTD, but it held the income of our own old formula and a ship that crosses a tile every tick. Now named a regression fixture | fixed |
| T2 | tools/port/cpp_index.py | Functions written inside a class body of a header were listed without the class name; they now have it | fixed |
| T3 | tools/port/oracle | `record.sh` records only functions that need no running game. `record_game.sh` plays a real game and records drives and prices | fixed |
| T4 | crates/transport-world-render | No other crate depends on it: the CLI and the web client draw through `transport-render`. The code with slopes, foundations and sprite sorting is tested but never shown | open |

# Core Data Model (`memory/data_model.md`)

Updated 2026-09-13. Check here before reading `.rs` files.

## Identifiers (`crates/transport-types/src/id.rs`)
All IDs are newtypes with `pub const INVALID = Self(MAX)`:
- Core: `CompanyID(u32)`, `VehicleID(u32)`, `StationID(u32)`, `EngineID(u32)`
- Orders/cargo: `OrderListID(u32)`, `OrderIndex(u16)`, `CargoType(u16)`, `CargoPacketID(u32)`
- People: `PersonID(u64)`, `JourneyID(u64)`, `AssignmentID(u64)`
- Settlement: `TownID(u32)`, `BuildingID(u32)`, `IndustryID(u32)`
- Infrastructure: `BridgeID(u32)`, `TunnelID(u32)`, `AirportID(u32)`

Allocation goes through checked accessors on `World` (`next_company_id_checked`,
`next_station_id_checked`, `next_vehicle_id_checked`, `next_order_list_id_checked`,
`next_bridge_id_checked`, `next_tunnel_id_checked`, `next_airport_id_checked`) which
return `CommandFailure` on exhaustion instead of panicking.

## Fundamental Units (`crates/transport-types/src/unit.rs`)
- `TileIndex(u32)`: Map tile index (offset = `y * width + x`).
- `Coord { x: i32, y: i32 }`: 2D map coordinate.
- `Ticks(u64)`: Absolute simulation tick counter.
- `Money(i64)`: Currency amount (checked math required by safeguards).
- `Distance(u32)`, `CargoAmount(u32)`, `Payment(i64)`.

## Type Modules (`crates/transport-types/src/`)
`id`, `unit`, `enum_`, `error`, `capability`, `service`, `rail` (Track, RailType,
SignalType), `road` (RoadBits, RoadType, RoadStopType), `bridge_tunnel` (BridgeType,
TransportMode), `aviation` (AirportType, AircraftType).

## World Modules (`crates/transport-world/src/`)
`map`, `entities`, `definitions`, `town`, `industry`, `train`, `road`,
`bridge_tunnel`, `aviation`.

## Key Simulation Entities
- `Map { size: MapSize, tiles: Vec<Tile> }`; `Tile { base: TileBase (16B), extension: TileExtension (4B) }` = 20 bytes.
- `Company { id, name, money, color }`
- `Vehicle { id, company_id, engine_id, kind: VehicleKind, position: TileIndex, sub_tile_position: (i16,i16), velocity: i16, current_order: Option<OrderIndex>, state: VehicleState, cargo: Vec<(CargoType, CargoAmount)>, orders: OrderListID, next_waypoint: Option<TileIndex> }`
- `Station` holds per-cargo `GoodsEntry { cargo_type, amount, rating, income_since_last_visit, delivered_since_last_visit, time_since_pickup, status }` (status bitflags: `0x01` accepted, `0x02` ever_supplied).
- Mode-specific consists: `train::TrainConsist`, `road::RoadVehicleConsist`, `aviation::AircraftConsist`.
- Infrastructure: `BridgeSpan`, `Tunnel`, `Airport`.

## World (`crates/transport-sim/src/lib.rs`)
Entity maps: `companies`, `vehicles`, `stations`, `engines`, `cargo_types`,
`order_lists`, `towns`, `buildings`, `industries`, `train_consists`,
`road_vehicles`, `bridges`, `tunnels`, `airports`, `aircraft`.
Clock/context: `map`, `tick: Ticks`, `current_company_id`, `money_scale`.
Derived spatial indices (`#[serde(skip)]`, rebuilt on load): `tile_to_station`,
`tile_to_industry`, `tile_to_bridge`, `tile_to_tunnel`, `tile_to_airport`.

## Commands (`Command` enum)
- Company/station/vehicle: `CreateCompany`, `BuildStation`, `PurchaseVehicle`
- Orders: `CreateOrderList`, `AddOrderToList`, `DeleteOrderFromList`, `CloneOrderList`
- Cargo: `LoadCargo`, `UnloadCargo`
- Rail: `BuildRail`, `RemoveRail`, `BuildSignal`, `AttachWagon`
- Road: `BuildRoad`, `RemoveRoad`, `BuildRoadStop`
- Crossings: `BuildBridge`, `RemoveBridge`, `BuildTunnel`, `RemoveTunnel`
- Air: `BuildAirport`, `DemolishAirport`, `PurchaseAircraft`

## CommandResult / CommandFailure
`CommandResult` returns created entity IDs on success. `CommandFailure` is a typed
enum — `Unsupported`, `*IdExhausted` (Company/Station/Vehicle/OrderList/Bridge/Tunnel/Airport),
`*NotFound` (Company/Station/Vehicle/Airport/OrderList), `OrderIndexOutOfBounds`,
`InsufficientFunds`, `OutOfBounds`, `TileOccupied`, `InvalidPlacement`,
`IncompatibleAircraft`, `CapacityExceeded`, `NoCargoAvailable`.
**A failing command never mutates `World`.**

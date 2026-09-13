//! # Transport simulation core
//!
//! This crate contains the simulation logic:
//! - World state (map, entities, definitions)
//! - Command processing
//! - Simulation ticks (movement, loading/unloading, economy, etc.)

pub mod cargo;
pub mod drivers;
pub mod kernel;
pub mod oracle;
pub mod revenue;
pub mod running_costs;
pub mod solvers;

pub use cargo::*;
pub use drivers::*;
pub use kernel::*;
pub use oracle::*;
pub use revenue::{cargo_delivery_revenue, manhattan_distance};
pub use running_costs::periodic_running_costs;
pub use solvers::*;

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use transport_types::enum_::{OrderType, VehicleState};
use transport_types::unit::{CargoAmount, Money, Ticks};
use transport_types::{
    BridgeID, BuildingID, CargoType, CompanyID, EngineID, IndustryID, OrderIndex, OrderListID,
    RoadBits, RoadStopType, RoadType, StationID, TileIndex, TownID, TunnelID, VehicleID,
};
use transport_world::map::{Map, MapSize};
use transport_world::{definitions::*, entities::*, industry::*, road::*, town::*};

/// Simulation tick duration of a standard economic accounting month
pub const TICKS_PER_MONTH: u32 = 100;

/// Command queue entry for the simulation agentic loop
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandEntry {
    pub command: Command,
    pub source: String, // Who/what submitted this command
    pub priority: u8,   // Priority level (higher = processed first)
}

impl CommandEntry {
    pub fn new(command: Command, source: String, priority: u8) -> Self {
        Self {
            command,
            source,
            priority,
        }
    }
}

/// A command that has been submitted to the queue with a monotonic submission ID
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QueuedCommand {
    pub submission_id: u64,
    pub entry: CommandEntry,
}

/// A strongly-typed successful outcome of command processing
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub enum CommandSuccess {
    CompanyCreated(CompanyID),
    StationBuilt(StationID),
    VehiclePurchased(VehicleID),
    VehicleSold {
        vehicle_id: VehicleID,
        proceeds: Money,
    },
    OrderListCreated(OrderListID),
    OrderAdded,
    OrderDeleted,
    OrderListCloned(OrderListID),
    CargoLoaded {
        transferred: transport_types::unit::CargoAmount,
    },
    CargoUnloaded {
        transferred: transport_types::unit::CargoAmount,
        revenue: Money,
    },
    RailBuilt {
        tile: TileIndex,
        track: transport_types::Track,
    },
    RailRemoved {
        tile: TileIndex,
        track: transport_types::Track,
    },
    SignalBuilt {
        tile: TileIndex,
        signal: transport_types::SignalType,
    },
    WagonAttached(VehicleID),
    RoadBuilt {
        tile: TileIndex,
        road_bits: RoadBits,
    },
    RoadRemoved {
        tile: TileIndex,
        road_bits: RoadBits,
    },
    RoadStopBuilt {
        tile: TileIndex,
        station_id: StationID,
        stop_type: RoadStopType,
    },
    BridgeBuilt {
        bridge_id: transport_types::BridgeID,
        length: u16,
    },
    BridgeRemoved {
        bridge_id: transport_types::BridgeID,
    },
    TunnelBuilt {
        tunnel_id: transport_types::TunnelID,
        length: u16,
    },
    TunnelRemoved {
        tunnel_id: transport_types::TunnelID,
    },
    AirportBuilt {
        airport_id: transport_types::AirportID,
        station_id: StationID,
    },
    AirportRemoved {
        airport_id: transport_types::AirportID,
    },
    AircraftPurchased(VehicleID),
    Done,
}

/// A strongly-typed failure outcome of command processing
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub enum CommandFailure {
    Unsupported(String),
    CompanyIdExhausted,
    StationIdExhausted,
    VehicleIdExhausted,
    OrderListIdExhausted,
    BridgeIdExhausted,
    TunnelIdExhausted,
    AirportIdExhausted,
    CompanyNotFound(CompanyID),
    StationNotFound(StationID),
    VehicleNotFound(VehicleID),
    AirportNotFound(transport_types::AirportID),
    OrderListNotFound(OrderListID),
    OrderIndexOutOfBounds { index: OrderIndex, count: u16 },
    InsufficientFunds { required: Money, available: Money },
    OutOfBounds(TileIndex),
    TileOccupied(TileIndex),
    InvalidPlacement(String),
    IncompatibleAircraft {
        aircraft: transport_types::AircraftType,
        airport: transport_types::AirportType,
    },
    CapacityExceeded,
    NoCargoAvailable,
}

/// The result of processing a command
#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub enum CommandResult {
    Success(CommandSuccess),
    Failure(CommandFailure),
}

impl CommandResult {
    pub fn is_success(&self) -> bool {
        matches!(self, CommandResult::Success(_))
    }

    pub fn is_failure(&self) -> bool {
        matches!(self, CommandResult::Failure(_))
    }
}

/// Errors that can occur when enqueuing a command
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum EnqueueError {
    SequenceExhausted,
}

/// Error indicating that company ID generation has exhausted valid IDs
#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub enum CompanyIdExhausted {
    Exhausted,
}

/// The stored outcome of processing a queued command
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CommandOutcome {
    pub result: CommandResult,
    #[serde(default)]
    pub execution_order: u64,
    pub tick: Ticks,
}

/// The main world state of the simulation
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct World {
    pub map: Map,
    pub companies: HashMap<CompanyID, Company>,
    pub vehicles: HashMap<VehicleID, Vehicle>,
    pub stations: HashMap<StationID, Station>,
    pub engines: HashMap<EngineID, Engine>,
    pub cargo_types: HashMap<CargoType, Cargo>,
    pub order_lists: HashMap<OrderListID, Vec<OrderType>>, // Simplified: list of order types
    pub current_company_id: CompanyID,
    pub tick: Ticks,
    pub money_scale: u32, // For inflation, etc.
    pub towns: HashMap<TownID, Town>,
    pub buildings: HashMap<BuildingID, Building>,
    #[serde(default)]
    pub industries: HashMap<IndustryID, Industry>,
    #[serde(default)]
    pub train_consists: HashMap<VehicleID, transport_world::train::TrainConsist>,
    #[serde(default)]
    pub road_vehicles: HashMap<VehicleID, RoadVehicleConsist>,
    /// Derived spatial lookup mapping tile indices to station IDs
    #[serde(skip)]
    pub tile_to_station: HashMap<TileIndex, StationID>,
    /// Derived spatial lookup mapping tile indices to industry IDs
    #[serde(skip)]
    pub tile_to_industry: HashMap<TileIndex, IndustryID>,
    #[serde(default)]
    pub bridges: HashMap<BridgeID, transport_world::BridgeSpan>,
    #[serde(default)]
    pub tunnels: HashMap<TunnelID, transport_world::Tunnel>,
    /// Derived spatial lookup mapping tile indices to bridge IDs
    #[serde(skip)]
    pub tile_to_bridge: HashMap<TileIndex, BridgeID>,
    /// Derived spatial lookup mapping tile indices to tunnel IDs
    #[serde(skip)]
    pub tile_to_tunnel: HashMap<TileIndex, TunnelID>,
    #[serde(default)]
    pub airports: HashMap<transport_types::AirportID, transport_world::Airport>,
    #[serde(default)]
    pub aircraft: HashMap<VehicleID, transport_world::AircraftConsist>,
    /// Derived spatial lookup mapping tile indices to airport IDs
    #[serde(skip)]
    pub tile_to_airport: HashMap<TileIndex, transport_types::AirportID>,
    #[serde(default)]
    pub next_cargo_packet_id: transport_types::CargoPacketID,
    // TODO: more fields (economy, climate, etc.)
}

impl World {
    pub fn new(map_size: MapSize) -> Self {
        let mut engines = HashMap::new();
        engines.insert(
            EngineID(1),
            Engine::new(
                EngineID(1),
                "Coastal Cargo Vessel".to_string(),
                transport_types::enum_::VehicleKind::Ship,
                200,
                100,
                50,
                transport_types::unit::Speed(10.0),
                Money(5000), // cost
                Money(20),   // running cost
                vec![
                    transport_types::enum_::CargoClass::Bulk,
                    transport_types::enum_::CargoClass::Passenger,
                ],
                1930,
                None,
            ),
        );
        engines.insert(
            EngineID(101),
            Engine::new(
                EngineID(101),
                "MPS Regal Bus".to_string(),
                transport_types::enum_::VehicleKind::RoadVehicle,
                180,
                35,
                12,
                transport_types::unit::Speed(70.0),
                Money(4500),
                Money(80),
                vec![transport_types::enum_::CargoClass::Passenger],
                1950,
                None,
            ),
        );
        engines.insert(
            EngineID(102),
            Engine::new(
                EngineID(102),
                "Thornycroft Coal Truck".to_string(),
                transport_types::enum_::VehicleKind::RoadVehicle,
                240,
                25,
                14,
                transport_types::unit::Speed(65.0),
                Money(5000),
                Money(95),
                vec![transport_types::enum_::CargoClass::Bulk],
                1950,
                None,
            ),
        );
        engines.insert(
            EngineID(103),
            Engine::new(
                EngineID(103),
                "Leyland Box Truck".to_string(),
                transport_types::enum_::VehicleKind::RoadVehicle,
                250,
                20,
                13,
                transport_types::unit::Speed(75.0),
                Money(5200),
                Money(90),
                vec![transport_types::enum_::CargoClass::Bulk],
                1955,
                None,
            ),
        );
        let mut cargo_types = HashMap::new();
        cargo_types.insert(
            CargoType(0),
            Cargo::new(
                CargoType(0),
                "Passengers".to_string(),
                transport_types::enum_::CargoClass::Passenger,
            ),
        );
        cargo_types.insert(
            CargoType(1),
            Cargo::new(
                CargoType(1),
                "Coal".to_string(),
                transport_types::enum_::CargoClass::Bulk,
            ),
        );
        cargo_types.insert(
            CargoType(4),
            Cargo::new(
                CargoType(4),
                "Goods".to_string(),
                transport_types::enum_::CargoClass::Bulk,
            ),
        );

        Self {
            map: Map::new(map_size),
            companies: HashMap::new(),
            vehicles: HashMap::new(),
            train_consists: HashMap::new(),
            road_vehicles: HashMap::new(),
            stations: HashMap::new(),
            engines,
            cargo_types,
            order_lists: HashMap::new(),
            current_company_id: CompanyID::INVALID, // Will be set when first company is created
            tick: Ticks(0),
            money_scale: 100, // 1.00 scale
            towns: HashMap::new(),
            buildings: HashMap::new(),
            industries: HashMap::new(),
            bridges: HashMap::new(),
            tunnels: HashMap::new(),
            tile_to_station: HashMap::new(),
            tile_to_industry: HashMap::new(),
            tile_to_bridge: HashMap::new(),
            tile_to_tunnel: HashMap::new(),
            airports: HashMap::new(),
            aircraft: HashMap::new(),
            tile_to_airport: HashMap::new(),
            next_cargo_packet_id: transport_types::CargoPacketID(0),
        }
    }

    /// Get a company by ID
    pub fn get_company(&self, id: &CompanyID) -> Option<&Company> {
        self.companies.get(id)
    }

    /// Get a mutable company by ID
    pub fn get_company_mut(&mut self, id: &CompanyID) -> Option<&mut Company> {
        self.companies.get_mut(id)
    }

    /// Advance the tick counter (called by the simulator's agentic loop)
    pub fn advance_tick(&mut self) {
        self.tick.0 += 1;
    }

    /// Get a station by ID
    pub fn get_station(&self, id: &StationID) -> Option<&Station> {
        self.stations.get(id)
    }

    /// Rebuild derived spatial index mapping tiles to stations, industries, bridges, and tunnels
    pub fn rebuild_derived_indexes(&mut self) {
        self.tile_to_station.clear();
        for (station_id, station) in &self.stations {
            for tile in &station.tiles {
                self.tile_to_station.insert(*tile, *station_id);
            }
        }
        self.tile_to_industry.clear();
        for (industry_id, industry) in &self.industries {
            for tile in industry.tiles() {
                self.tile_to_industry.insert(tile, *industry_id);
            }
        }
        self.tile_to_bridge.clear();
        for (bridge_id, bridge) in &self.bridges {
            for tile in bridge.all_tiles() {
                self.tile_to_bridge.insert(tile, *bridge_id);
            }
        }
        self.tile_to_tunnel.clear();
        for (tunnel_id, tunnel) in &self.tunnels {
            for tile in tunnel.all_tiles() {
                self.tile_to_tunnel.insert(tile, *tunnel_id);
            }
        }
        self.tile_to_airport.clear();
        for (airport_id, airport) in &self.airports {
            for tile in &airport.tiles {
                self.tile_to_airport.insert(*tile, *airport_id);
            }
        }
    }

    /// Get bridge at specific tile (using derived spatial lookup)
    pub fn get_bridge_at_tile(&self, tile: &TileIndex) -> Option<&transport_world::BridgeSpan> {
        self.tile_to_bridge
            .get(tile)
            .and_then(|id| self.bridges.get(id))
    }

    /// Get tunnel at specific tile (using derived spatial lookup)
    pub fn get_tunnel_at_tile(&self, tile: &TileIndex) -> Option<&transport_world::Tunnel> {
        self.tile_to_tunnel
            .get(tile)
            .and_then(|id| self.tunnels.get(id))
    }

    /// Add an industry to the world and index its footprint tiles
    pub fn add_industry(&mut self, industry: Industry) {
        let id = industry.id;
        let ind_type = industry.industry_type;
        let loc = industry.location;
        for tile in industry.tiles() {
            self.tile_to_industry.insert(tile, id);
            if let Some(t) = self.map.get_mut(tile) {
                let dx = (tile.x.saturating_sub(loc.x)) as u8;
                let dy = (tile.y.saturating_sub(loc.y)) as u8;
                let info = transport_world::IndustryTileInfo::new(ind_type, dx, dy, Some(id));
                t.base.kind = transport_types::enum_::TileKind::Industry;
                t.extension.data = info.encode();
            }
        }
        self.industries.insert(id, industry);
    }

    /// Get industry at specific tile (using derived spatial lookup)
    pub fn get_industry_at_tile(&self, tile: &TileIndex) -> Option<&Industry> {
        self.tile_to_industry
            .get(tile)
            .and_then(|id| self.industries.get(id))
    }

    /// Find all stations whose catchment (Chebyshev radius 3) overlaps the given industry footprint
    pub fn stations_covering_industry(&self, industry: &Industry) -> Vec<StationID> {
        let mut covering = Vec::new();
        let ind_tiles = industry.tiles();
        for (&sid, station) in &self.stations {
            let mut overlaps = false;
            for s_tile in &station.tiles {
                for i_tile in &ind_tiles {
                    let dx = (s_tile.x as i32 - i_tile.x as i32).abs();
                    let dy = (s_tile.y as i32 - i_tile.y as i32).abs();
                    if dx <= 3 && dy <= 3 {
                        overlaps = true;
                        break;
                    }
                }
                if overlaps {
                    break;
                }
            }
            if overlaps {
                covering.push(sid);
            }
        }
        covering
    }

    /// Find all industries within catchment (Chebyshev radius 3) of the given station
    pub fn industries_covered_by_station(&self, station: &Station) -> Vec<IndustryID> {
        let mut covered = Vec::new();
        for (&iid, industry) in &self.industries {
            let ind_tiles = industry.tiles();
            let mut overlaps = false;
            for s_tile in &station.tiles {
                for i_tile in &ind_tiles {
                    let dx = (s_tile.x as i32 - i_tile.x as i32).abs();
                    let dy = (s_tile.y as i32 - i_tile.y as i32).abs();
                    if dx <= 3 && dy <= 3 {
                        overlaps = true;
                        break;
                    }
                }
                if overlaps {
                    break;
                }
            }
            if overlaps {
                covered.push(iid);
            }
        }
        covered
    }

    /// Find all towns within catchment (Chebyshev radius 4) of the given station
    pub fn towns_covered_by_station(&self, station: &Station) -> Vec<TownID> {
        let mut covered = Vec::new();
        for (&tid, town) in &self.towns {
            let mut overlaps = false;
            for s_tile in &station.tiles {
                let dx = (s_tile.x as i32 - town.center.x as i32).abs();
                let dy = (s_tile.y as i32 - town.center.y as i32).abs();
                if dx <= 4 && dy <= 4 {
                    overlaps = true;
                    break;
                }
            }
            if overlaps {
                covered.push(tid);
            }
        }
        covered
    }

    /// Get station at specific tile (using derived spatial lookup or road stop metadata)
    pub fn get_station_at_tile(&self, tile: &TileIndex) -> Option<&Station> {
        if let Some(id) = self.tile_to_station.get(tile) {
            return self.stations.get(id);
        }
        if let Some(road_info) = self.map.get_road_info(*tile) {
            if let Some(sid) = road_info.station_id {
                return self.stations.get(&sid);
            }
        }
        None
    }

    /// Allocate the next cargo packet ID. Packets are ephemeral and bounded by
    /// vehicle capacity, so exhaustion wraps to 0 rather than failing a
    /// command; IDs are identity only and are never used as map keys.
    pub fn next_cargo_packet_id(&mut self) -> transport_types::CargoPacketID {
        let id = self.next_cargo_packet_id;
        self.next_cargo_packet_id = transport_types::CargoPacketID(id.0.wrapping_add(1));
        id
    }

    /// Generate the next VehicleID using checked arithmetic, derived from the
    /// highest existing `VehicleID` rather than `self.vehicles.len()`.
    ///
    /// This lives on `World` (not `Simulator`) specifically so it is
    /// reachable from anywhere holding a `&World` -- including
    /// `KernelContext::world` in `ApiSubsystemDriver::execute_command`
    /// (`transport-api`), not only `Simulator::process_command_unified`.
    /// Both `Command::PurchaseVehicle` handlers must call this rather than
    /// allocate by length: `Command::SellVehicle` (Task 5) removes vehicles
    /// from `self.vehicles`, so a length-based scheme reuses an ID still
    /// held by another live vehicle and silently overwrites it on the next
    /// purchase.
    pub fn next_vehicle_id_checked(&self) -> Result<VehicleID, CommandFailure> {
        let max_id = self.vehicles.keys().map(|id| id.0).max();
        let next_val = match max_id {
            None => 0,
            Some(v) => v.checked_add(1).ok_or(CommandFailure::VehicleIdExhausted)?,
        };
        if next_val == VehicleID::INVALID.0 {
            return Err(CommandFailure::VehicleIdExhausted);
        }
        Ok(VehicleID(next_val))
    }

    /// Generate the next CompanyID using checked arithmetic.
    /// Never returns CompanyID::INVALID and never overwrites an existing company.
    ///
    /// Lives on `World` for the same reason as `next_vehicle_id_checked`:
    /// reachable from `KernelContext::world` in
    /// `ApiSubsystemDriver::execute_command` (`transport-api`), which
    /// otherwise had no way to reach the checked allocator and allocated
    /// `CompanyID` from `self.companies.len() + 1` instead (Task 7d). No
    /// command removes a `Company` today, but a future bankruptcy command
    /// would reuse that same length-based hole `SellVehicle` opened for
    /// `VehicleID`, so this is fixed proactively.
    pub fn next_company_id_checked(&self) -> Result<CompanyID, CompanyIdExhausted> {
        let max_id = self.companies.keys().map(|id| id.0).max();
        let next_val = match max_id {
            None => 0,
            Some(v) => v.checked_add(1).ok_or(CompanyIdExhausted::Exhausted)?,
        };
        if next_val == CompanyID::INVALID.0 {
            return Err(CompanyIdExhausted::Exhausted);
        }
        Ok(CompanyID(next_val))
    }

    /// Generate the next StationID using checked arithmetic, derived from the
    /// highest existing `StationID` rather than `self.stations.len()`.
    ///
    /// Lives on `World` for the same reason as `next_vehicle_id_checked`:
    /// reachable from `KernelContext::world` in
    /// `ApiSubsystemDriver::execute_command` (`transport-api`), which
    /// otherwise had no way to reach the checked allocator and allocated
    /// `StationID` from `self.stations.len() + 1` instead (Task 7d,
    /// CRITICAL: `Command::DemolishAirport` removes stations from this same
    /// map, so that length-based scheme could collide with, and silently
    /// overwrite via `insert`, a still-live station).
    pub fn next_station_id_checked(&self) -> Result<StationID, CommandFailure> {
        let max_id = self.stations.keys().map(|id| id.0).max();
        let next_val = match max_id {
            None => 0,
            Some(v) => v.checked_add(1).ok_or(CommandFailure::StationIdExhausted)?,
        };
        if next_val == StationID::INVALID.0 {
            return Err(CommandFailure::StationIdExhausted);
        }
        Ok(StationID(next_val))
    }

    /// Generate the next OrderListID using checked arithmetic.
    ///
    /// Lives on `World` for the same reason as `next_vehicle_id_checked`:
    /// reachable from `KernelContext::world` in
    /// `ApiSubsystemDriver::execute_command` (`transport-api`), which
    /// otherwise had no way to reach the checked allocator and allocated
    /// `OrderListID` from `self.order_lists.len() + 1` instead (Task 7d).
    pub fn next_order_list_id_checked(&self) -> Result<OrderListID, CommandFailure> {
        let max_id = self.order_lists.keys().map(|id| id.0).max();
        let next_val = match max_id {
            None => 0,
            Some(v) => v
                .checked_add(1)
                .ok_or(CommandFailure::OrderListIdExhausted)?,
        };
        if next_val == OrderListID::INVALID.0 {
            return Err(CommandFailure::OrderListIdExhausted);
        }
        Ok(OrderListID(next_val))
    }
}

/// Commands that can be issued to the simulation
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Create a new company
    CreateCompany {
        name: String,
        money: Money,
        color: u32,
    },
    /// Build a station (dock)
    BuildStation {
        company_id: CompanyID,
        name: String,
        tiles: Vec<TileIndex>,
    },
    /// Purchase a vehicle
    PurchaseVehicle {
        company_id: CompanyID,
        engine_id: EngineID,
        kind: transport_types::enum_::VehicleKind,
        position: TileIndex,
        order_list_id: OrderListID,
    },
    /// Sell a vehicle back for its resale value
    SellVehicle {
        company_id: CompanyID,
        vehicle_id: VehicleID,
    },
    /// Create an order list
    CreateOrderList {},
    /// Add an order to an order list
    AddOrderToList {
        order_list_id: OrderListID,
        order: OrderType,
    },
    /// Delete an order from an order list
    DeleteOrderFromList {
        order_list_id: OrderListID,
        order_index: OrderIndex,
    },
    /// Clone an existing order list
    CloneOrderList {
        source_id: OrderListID,
    },
    /// Load cargo at a station
    LoadCargo {
        vehicle_id: VehicleID,
        station_id: StationID,
        cargo_type: CargoType,
        amount: transport_types::unit::CargoAmount,
    },
    /// Unload cargo at a station
    UnloadCargo {
        vehicle_id: VehicleID,
        station_id: StationID,
        cargo_type: CargoType,
        amount: transport_types::unit::CargoAmount,
    },
    /// Build rail track on a tile
    BuildRail {
        company_id: CompanyID,
        tile: TileIndex,
        track: transport_types::Track,
        rail_type: transport_types::RailType,
    },
    /// Remove rail track from a tile
    RemoveRail {
        company_id: CompanyID,
        tile: TileIndex,
        track: transport_types::Track,
    },
    /// Build or configure a signal on a rail tile
    BuildSignal {
        company_id: CompanyID,
        tile: TileIndex,
        signal: transport_types::SignalType,
        one_way: bool,
    },
    /// Attach a trailing wagon to an existing train consist
    AttachWagon {
        company_id: CompanyID,
        vehicle_id: VehicleID,
        wagon_def: transport_world::train::TrainWagonDef,
    },
    /// Build road network segments on a tile
    BuildRoad {
        company_id: CompanyID,
        tile: TileIndex,
        road_bits: RoadBits,
        road_type: RoadType,
    },
    /// Remove road network segments from a tile
    RemoveRoad {
        company_id: CompanyID,
        tile: TileIndex,
        road_bits: RoadBits,
    },
    /// Build a multi-modal road stop (bus terminal or freight bay) on a road tile
    BuildRoadStop {
        company_id: CompanyID,
        tile: TileIndex,
        stop_type: RoadStopType,
    },
    /// Build an elevated bridge across water, valleys, or terrain
    BuildBridge {
        company_id: CompanyID,
        start_tile: TileIndex,
        end_tile: TileIndex,
        transport_mode: transport_types::TransportMode,
        bridge_type: transport_types::BridgeType,
    },
    /// Demolish an existing bridge
    RemoveBridge {
        company_id: CompanyID,
        tile: TileIndex,
    },
    /// Build a subterranean tunnel through elevated terrain
    BuildTunnel {
        company_id: CompanyID,
        start_tile: TileIndex,
        end_tile: Option<TileIndex>,
        transport_mode: transport_types::TransportMode,
    },
    /// Demolish an existing tunnel
    RemoveTunnel {
        company_id: CompanyID,
        tile: TileIndex,
    },
    /// Build a multi-tile airport facility
    BuildAirport {
        company_id: CompanyID,
        top_left: TileIndex,
        airport_type: transport_types::AirportType,
    },
    /// Demolish an existing airport
    DemolishAirport {
        company_id: CompanyID,
        airport_id: transport_types::AirportID,
    },
    /// Purchase an aircraft for an airport
    PurchaseAircraft {
        company_id: CompanyID,
        airport_id: transport_types::AirportID,
        aircraft_type: transport_types::AircraftType,
    },
}

impl Command {
    /// Returns the static variant name of the command
    pub fn name(&self) -> &'static str {
        match self {
            Command::CreateCompany { .. } => "CreateCompany",
            Command::BuildStation { .. } => "BuildStation",
            Command::PurchaseVehicle { .. } => "PurchaseVehicle",
            Command::SellVehicle { .. } => "SellVehicle",
            Command::CreateOrderList { .. } => "CreateOrderList",
            Command::AddOrderToList { .. } => "AddOrderToList",
            Command::DeleteOrderFromList { .. } => "DeleteOrderFromList",
            Command::CloneOrderList { .. } => "CloneOrderList",
            Command::LoadCargo { .. } => "LoadCargo",
            Command::UnloadCargo { .. } => "UnloadCargo",
            Command::BuildRail { .. } => "BuildRail",
            Command::RemoveRail { .. } => "RemoveRail",
            Command::BuildSignal { .. } => "BuildSignal",
            Command::AttachWagon { .. } => "AttachWagon",
            Command::BuildRoad { .. } => "BuildRoad",
            Command::RemoveRoad { .. } => "RemoveRoad",
            Command::BuildRoadStop { .. } => "BuildRoadStop",
            Command::BuildBridge { .. } => "BuildBridge",
            Command::RemoveBridge { .. } => "RemoveBridge",
            Command::BuildTunnel { .. } => "BuildTunnel",
            Command::RemoveTunnel { .. } => "RemoveTunnel",
            Command::BuildAirport { .. } => "BuildAirport",
            Command::DemolishAirport { .. } => "DemolishAirport",
            Command::PurchaseAircraft { .. } => "PurchaseAircraft",
        }
    }
}

/// The simulator that processes commands and advances the world
/// This is the "agentic loop" - the main iteration loop of the simulation
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Simulator {
    pub world: World,
    /// Command queue for the agentic loop (FIFO for equal priorities, priority-sorted)
    pub command_queue: VecDeque<QueuedCommand>,
    /// Next submission ID to assign to queued commands
    #[serde(default)]
    pub next_submission_id: u64,
    /// Outcomes of processed queued commands, keyed by submission ID
    #[serde(default)]
    pub outcomes: HashMap<u64, CommandOutcome>,
    /// Next execution order number to assign
    #[serde(default)]
    pub execution_order_next: u64,
    /// Pre-allocated reusable buffer for deterministic vehicle iteration (zero per-tick allocations)
    #[serde(skip)]
    pub vehicle_order_buffer: Vec<VehicleID>,
}

impl Simulator {
    pub fn new(map_size: MapSize) -> Self {
        Self::with_world(World::new(map_size))
    }

    pub fn with_world(world: World) -> Self {
        Self {
            world,
            command_queue: VecDeque::new(),
            next_submission_id: 0,
            outcomes: HashMap::new(),
            execution_order_next: 0,
            vehicle_order_buffer: Vec::new(),
        }
    }

    /// Add a command to the queue with a monotonically increasing submission ID.
    /// Commands are inserted in priority order (higher priority first).
    /// Equal-priority commands maintain strict FIFO arrival order.
    /// Returns the assigned submission ID or an error if sequence is exhausted.
    pub fn enqueue_command(
        &mut self,
        command: Command,
        source: String,
        priority: u8,
    ) -> Result<u64, EnqueueError> {
        let submission_id = self.next_submission_id;
        self.next_submission_id = self
            .next_submission_id
            .checked_add(1)
            .ok_or(EnqueueError::SequenceExhausted)?;

        let queued_cmd = QueuedCommand {
            submission_id,
            entry: CommandEntry::new(command, source, priority),
        };

        // Strict FIFO for equal priority: find first element with lower priority
        let insert_pos = self
            .command_queue
            .iter()
            .position(|e| e.entry.priority < priority)
            .unwrap_or(self.command_queue.len());

        self.command_queue.insert(insert_pos, queued_cmd);
        Ok(submission_id)
    }

    /// Process a command immediately using the authoritative unified handler.
    pub fn process_command(&mut self, command: Command) -> CommandResult {
        self.process_command_unified(&command)
    }

    /// Drain outcomes of processed queued commands.
    /// Returns an iterator yielding (submission_id, outcome) pairs and removes them from the store.
    pub fn drain_outcomes(&mut self) -> impl Iterator<Item = (u64, CommandOutcome)> + '_ {
        self.outcomes.drain()
    }

    /// Core agentic loop: advance the simulation by one tick
    ///
    /// This is the main iteration loop:
    /// 1. Process pending commands from the queue
    /// 2. Advance all vehicles according to their orders
    /// 3. Handle cargo loading/unloading at stations
    /// 4. Process person boarding/alighting
    /// 5. Emit simulation events for observability
    /// 6. Advance the tick counter
    pub fn tick(&mut self) {
        // Step 1: Process pending commands from the queue using unified handler
        while let Some(queued_cmd) = self.command_queue.pop_front() {
            let result = self.process_command_unified(&queued_cmd.entry.command);
            self.outcomes.insert(
                queued_cmd.submission_id,
                CommandOutcome {
                    result,
                    execution_order: self.execution_order_next,
                    tick: self.world.tick,
                },
            );
            self.execution_order_next = self
                .execution_order_next
                .checked_add(1)
                .expect("Execution order sequence exhausted");
        }

        // Step 2: Advance all vehicles according to their orders (deterministic order, zero-alloc buffer)
        self.vehicle_order_buffer.clear();
        self.vehicle_order_buffer
            .extend(self.world.vehicles.keys().copied());
        self.vehicle_order_buffer.sort_unstable();
        for i in 0..self.vehicle_order_buffer.len() {
            let vehicle_id = self.vehicle_order_buffer[i];
            self.advance_vehicle_orders(vehicle_id);
        }

        // Step 3: Handle cargo loading/unloading at stations (reuses sorted vehicle buffer)
        if let Err(e) = self.handle_cargo_transfer() {
            eprintln!("Cargo transfer error: {e:?}");
        }

        // Step 4: Process person boarding/alighting
        if let Err(e) = self.process_person_transport() {
            eprintln!("Person transport error: {e:?}");
        }

        // Step 5: Advance tick counter
        self.world.advance_tick();

        // Step 6: Charge periodic running costs, then process monthly
        // industry and town economic cycles. Both are anchored to the same
        // post-`advance_tick` period boundary (`tick > 0 && tick %
        // TICKS_PER_MONTH == 0`) that the industry cycle already uses, so
        // running costs land in step with the rest of the periodic economy
        // rather than on some other arbitrary phase of the tick.
        if self.world.tick.0 % TICKS_PER_MONTH == 0 {
            self.charge_running_costs();
            self.charge_infrastructure_maintenance();
            self.process_monthly_industry_cycle();
        }
    }

    /// Periodic running costs for every vehicle in the world.
    ///
    /// Delegates to the shared [`running_costs::periodic_running_costs`],
    /// the single source of truth also used by `EconomyDriver::execute_phase`
    /// (`drivers/economy.rs`, the other live tick path, run through
    /// `Microkernel`): both call it with the *advanced* tick counter, so an
    /// identical fleet is charged an identical TOTAL regardless of which
    /// path ticks it, not merely the same amount per individual charge.
    fn charge_running_costs(&mut self) {
        for (company_id, amount) in running_costs::periodic_running_costs(&self.world, self.world.tick)
        {
            if let Some(company) = self.world.companies.get_mut(&company_id) {
                company.money = company.money.saturating_sub(amount);
            }
        }
    }

    /// Periodic infrastructure maintenance for every company in the world.
    ///
    /// Task 6: delegates to the shared
    /// [`running_costs::periodic_infrastructure_maintenance`], the single
    /// source of truth also used by `EconomyDriver::execute_phase`
    /// (`drivers/economy.rs`, the other live tick path, run through
    /// `Microkernel`) -- the same shared-helper discipline
    /// `charge_running_costs` above uses, so a company is billed an
    /// identical TOTAL for what it owns regardless of which path ticks it.
    fn charge_infrastructure_maintenance(&mut self) {
        for (company_id, amount) in
            running_costs::periodic_infrastructure_maintenance(&self.world, self.world.tick)
        {
            if let Some(company) = self.world.companies.get_mut(&company_id) {
                company.money = company.money.saturating_sub(amount);
            }
        }
    }

    /// Unified command handler for both immediate and queued commands.
    /// Unsupported commands and failed commands mutate ZERO world state.
    pub fn process_command_unified(&mut self, command: &Command) -> CommandResult {
        match command {
            Command::CreateCompany { name, money, color } => match self.world.next_company_id_checked() {
                Ok(id) => {
                    let company = Company::new(id, name.clone(), *money, *color);
                    self.world.companies.insert(id, company);
                    if self.world.current_company_id == CompanyID::INVALID {
                        self.world.current_company_id = id;
                    }
                    CommandResult::Success(CommandSuccess::CompanyCreated(id))
                }
                Err(CompanyIdExhausted::Exhausted) => {
                    CommandResult::Failure(CommandFailure::CompanyIdExhausted)
                }
            },
            Command::BuildStation {
                company_id,
                name,
                tiles,
            } => {
                if !self.world.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if tiles.is_empty() {
                    return CommandResult::Failure(CommandFailure::InvalidPlacement(
                        "Station must contain at least one tile".to_string(),
                    ));
                }
                for t in tiles {
                    if !self.world.map.size().is_valid_index(*t) {
                        return CommandResult::Failure(CommandFailure::OutOfBounds(*t));
                    }
                    if self.world.tile_to_station.contains_key(t)
                        || self.world.map.station_at(*t).is_some()
                    {
                        return CommandResult::Failure(CommandFailure::TileOccupied(*t));
                    }
                }
                let cost = Money(
                    transport_economy::costs::construction_cost(
                        transport_economy::costs::ConstructionKind::Station,
                    )
                    .0
                    .saturating_mul(tiles.len() as i64),
                );
                let company = match self.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(
                            *company_id,
                        ))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }
                company.money = match company.money.sub_checked(cost) {
                    Ok(m) => m,
                    Err(_) => {
                        return CommandResult::Failure(CommandFailure::InsufficientFunds {
                            required: cost,
                            available: company.money,
                        })
                    }
                };
                let station_id = match self.world.next_station_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                let mut station = Station::new(station_id, name.clone(), tiles.clone());
                station.company_id = Some(*company_id);
                station.operator_rating = 100;
                for cargo_id in self.world.cargo_types.keys() {
                    station.goods.push(GoodsEntry::new(*cargo_id));
                }
                for t in tiles {
                    let _ = self
                        .world
                        .map
                        .set_station_at(*t, station_id, Some(*company_id));
                    self.world.tile_to_station.insert(*t, station_id);
                }
                self.world.stations.insert(station_id, station);
                CommandResult::Success(CommandSuccess::StationBuilt(station_id))
            }
            Command::PurchaseVehicle {
                company_id,
                engine_id,
                kind,
                position,
                order_list_id,
            } => {
                if !self.world.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if !self.world.order_lists.contains_key(order_list_id) {
                    return CommandResult::Failure(CommandFailure::OrderListNotFound(
                        *order_list_id,
                    ));
                }
                if !self.world.map.size().is_valid_index(*position) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*position));
                }
                // Cost AND running-cost basis, from the concrete
                // engine/def this vehicle will actually be built with --
                // NOT a blind `world.engines.get(engine_id)` lookup for
                // every kind. `world.engines` only ever held Ship and
                // RoadVehicle entries; a `Train` purchase always instantiates
                // `TrainEngineDef::default_steam()` below regardless of
                // `engine_id` (trains have no model-selection wiring yet), so
                // it must be charged and dated from THAT def (cost 8000,
                // running_cost 120) -- not from whatever `world.engines`
                // happens to hold at the numeric `engine_id` the caller
                // passed (`EngineID(1)` collides with the Ship entry there:
                // cost 5000, running_cost 20). Ship and RoadVehicle keep the
                // `world.engines` lookup unchanged: `RoadVehicleDef`'s
                // defaults (101/102/103) already match it exactly, and Ship
                // has no dedicated def at all.
                let train_def = if *kind == transport_types::enum_::VehicleKind::Train {
                    Some(transport_world::train::TrainEngineDef::default_steam())
                } else {
                    None
                };
                let (cost, running_cost_basis) = match &train_def {
                    Some(def) => (def.cost, def.running_cost),
                    None => (
                        self.world
                            .engines
                            .get(engine_id)
                            .map(|e| e.cost)
                            .unwrap_or(Money(5000)),
                        self.world
                            .engines
                            .get(engine_id)
                            .map(|e| e.running_cost)
                            .unwrap_or(Money::ZERO),
                    ),
                };
                let company = match self.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(
                            *company_id,
                        ))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }
                company.money = match company.money.sub_checked(cost) {
                    Ok(m) => m,
                    Err(_) => {
                        return CommandResult::Failure(CommandFailure::InsufficientFunds {
                            required: cost,
                            available: company.money,
                        })
                    }
                };
                let vehicle_id = match self.world.next_vehicle_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                let mut vehicle = Vehicle::new(
                    vehicle_id,
                    *company_id,
                    *engine_id,
                    *kind,
                    *position,
                    *order_list_id,
                );
                vehicle.built_at = self.world.tick;
                vehicle.purchase_price = cost;
                vehicle.running_cost_basis = running_cost_basis;
                self.world.vehicles.insert(vehicle_id, vehicle);

                if let Some(def) = train_def {
                    let track = self
                        .world
                        .map
                        .get_rail_tracks(*position)
                        .map(|tb| {
                            if tb.contains(transport_types::Track::X) {
                                transport_types::Track::X
                            } else if tb.contains(transport_types::Track::Y) {
                                transport_types::Track::Y
                            } else {
                                transport_types::Track::X
                            }
                        })
                        .unwrap_or(transport_types::Track::X);
                    let consist =
                        transport_world::train::TrainConsist::new(vehicle_id, def, *position, track);
                    self.world.train_consists.insert(vehicle_id, consist);
                }

                if *kind == transport_types::enum_::VehicleKind::RoadVehicle {
                    let def = if engine_id.0 == 102 {
                        transport_world::road::RoadVehicleDef::default_truck()
                    } else if engine_id.0 == 103 {
                        transport_world::road::RoadVehicleDef::default_goods_truck()
                    } else {
                        transport_world::road::RoadVehicleDef::default_bus()
                    };
                    let consist = transport_world::road::RoadVehicleConsist::new(vehicle_id, def);
                    self.world.road_vehicles.insert(vehicle_id, consist);
                }

                CommandResult::Success(CommandSuccess::VehiclePurchased(vehicle_id))
            }
            Command::SellVehicle {
                company_id,
                vehicle_id,
            } => {
                let vehicle = match self.world.vehicles.get(vehicle_id) {
                    Some(v) => v.clone(),
                    None => {
                        return CommandResult::Failure(CommandFailure::VehicleNotFound(*vehicle_id))
                    }
                };
                if vehicle.company_id != *company_id {
                    return CommandResult::Failure(CommandFailure::InvalidPlacement(format!(
                        "vehicle {vehicle_id:?} is not owned by company {company_id:?}"
                    )));
                }
                let purchase_price = running_costs::vehicle_purchase_price(&self.world, &vehicle);
                let age = running_costs::age_periods(self.world.tick, vehicle.built_at);
                let proceeds = transport_economy::costs::resale_value(purchase_price, age);

                let company = match self.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(
                            *company_id,
                        ))
                    }
                };
                company.money = company.money.saturating_add(proceeds);

                // Remove the vehicle from every collection keyed on `VehicleID`.
                self.world.vehicles.remove(vehicle_id);
                self.world.train_consists.remove(vehicle_id);
                self.world.road_vehicles.remove(vehicle_id);
                self.world.aircraft.remove(vehicle_id);

                // Release any airport runway/gate reservation this vehicle
                // held. `Airport::runway_reserved`/`gate_occupied` slots are
                // cleared only by `release_runway`/`release_gate`, which
                // require this exact `VehicleID` -- so without this, selling
                // an aircraft that is parked at a gate (true of every
                // aircraft immediately after `PurchaseAircraft`, which
                // reserves a gate on creation) or holding a runway
                // reservation mid-flight would leave that slot permanently
                // stuck: nothing can ever again call release with a
                // `VehicleID` that no longer exists in `world.aircraft`, so
                // the slot would refuse every future aircraft forever.
                for airport in self.world.airports.values_mut() {
                    for slot in airport.runway_reserved.iter_mut() {
                        if *slot == Some(*vehicle_id) {
                            *slot = None;
                        }
                    }
                    for slot in airport.gate_occupied.iter_mut() {
                        if *slot == Some(*vehicle_id) {
                            *slot = None;
                        }
                    }
                }

                CommandResult::Success(CommandSuccess::VehicleSold {
                    vehicle_id: *vehicle_id,
                    proceeds,
                })
            }
            Command::CreateOrderList {} => {
                let id = match self.world.next_order_list_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                self.world.order_lists.insert(id, Vec::new());
                CommandResult::Success(CommandSuccess::OrderListCreated(id))
            }
            Command::AddOrderToList {
                order_list_id,
                order,
            } => {
                let list = match self.world.order_lists.get_mut(order_list_id) {
                    Some(l) => l,
                    None => {
                        return CommandResult::Failure(CommandFailure::OrderListNotFound(
                            *order_list_id,
                        ))
                    }
                };
                list.push(order.clone());
                CommandResult::Success(CommandSuccess::OrderAdded)
            }
            Command::DeleteOrderFromList {
                order_list_id,
                order_index,
            } => {
                let list = match self.world.order_lists.get_mut(order_list_id) {
                    Some(l) => l,
                    None => {
                        return CommandResult::Failure(CommandFailure::OrderListNotFound(
                            *order_list_id,
                        ))
                    }
                };
                let idx = order_index.0 as usize;
                if idx >= list.len() {
                    return CommandResult::Failure(CommandFailure::OrderIndexOutOfBounds {
                        index: *order_index,
                        count: list.len() as u16,
                    });
                }
                list.remove(idx);

                // Update referencing vehicles
                for v in self.world.vehicles.values_mut() {
                    if v.orders == *order_list_id {
                        if let Some(curr) = v.current_order {
                            if list.is_empty() {
                                v.current_order = None;
                                v.state = VehicleState::Idle;
                            } else if (curr.0 as usize) >= list.len() {
                                v.current_order = Some(OrderIndex(0));
                            }
                        }
                    }
                }
                CommandResult::Success(CommandSuccess::OrderDeleted)
            }
            Command::CloneOrderList { source_id } => {
                let source_orders = match self.world.order_lists.get(source_id) {
                    Some(l) => l.clone(),
                    None => {
                        return CommandResult::Failure(CommandFailure::OrderListNotFound(*source_id))
                    }
                };
                let new_id = match self.world.next_order_list_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                self.world.order_lists.insert(new_id, source_orders);
                CommandResult::Success(CommandSuccess::OrderListCloned(new_id))
            }
            Command::LoadCargo {
                vehicle_id,
                station_id,
                cargo_type,
                amount,
            } => {
                let vehicle_position = match self.world.vehicles.get(vehicle_id) {
                    Some(v) => v.position,
                    None => {
                        return CommandResult::Failure(CommandFailure::VehicleNotFound(*vehicle_id))
                    }
                };
                let transfer = {
                    let station = match self.world.stations.get_mut(station_id) {
                        Some(s) => s,
                        None => {
                            return CommandResult::Failure(CommandFailure::StationNotFound(
                                *station_id,
                            ))
                        }
                    };
                    if !station.tiles.contains(&vehicle_position) {
                        return CommandResult::Failure(CommandFailure::InvalidPlacement(
                            "Vehicle is not positioned at station".to_string(),
                        ));
                    }
                    let goods = match station
                        .goods
                        .iter_mut()
                        .find(|g| g.cargo_type == *cargo_type)
                    {
                        Some(g) => g,
                        None => return CommandResult::Failure(CommandFailure::NoCargoAvailable),
                    };
                    let transfer = std::cmp::min(goods.amount.0, amount.0);
                    if transfer == 0 {
                        return CommandResult::Failure(CommandFailure::NoCargoAvailable);
                    }
                    goods.amount.0 -= transfer;
                    transfer
                };

                // Every failure path above has already returned, so the station
                // side of the transfer is committed and `transfer > 0`. Allocate
                // the packet id (needs the whole `self.world`, so it cannot be
                // done while `vehicle`/`station` are borrowed) and record
                // provenance alongside the aggregate, exactly as the driver and
                // `handle_cargo_transfer` do.
                let packet_id = self.world.next_cargo_packet_id();
                let tick = self.world.tick;
                let vehicle =
                    self.world.vehicles.get_mut(vehicle_id).expect(
                        "vehicle existed moments ago in this same synchronous command handler",
                    );
                vehicle
                    .packets
                    .push(transport_world::cargo_packet::CargoPacket::new(
                        packet_id,
                        *cargo_type,
                        transfer,
                        *station_id,
                        tick,
                    ));
                if let Some(entry) = vehicle.cargo.iter_mut().find(|(c, _)| *c == *cargo_type) {
                    entry.1 .0 += transfer;
                } else {
                    vehicle.cargo.push((*cargo_type, CargoAmount(transfer)));
                }
                CommandResult::Success(CommandSuccess::CargoLoaded {
                    transferred: CargoAmount(transfer),
                })
            }
            Command::UnloadCargo {
                vehicle_id,
                station_id,
                cargo_type,
                amount,
            } => {
                let vehicle_position = match self.world.vehicles.get(vehicle_id) {
                    Some(v) => v.position,
                    None => {
                        return CommandResult::Failure(CommandFailure::VehicleNotFound(*vehicle_id))
                    }
                };
                let station_tiles_contain_vehicle = match self.world.stations.get(station_id) {
                    Some(s) => s.tiles.contains(&vehicle_position),
                    None => {
                        return CommandResult::Failure(CommandFailure::StationNotFound(*station_id))
                    }
                };
                if !station_tiles_contain_vehicle {
                    return CommandResult::Failure(CommandFailure::InvalidPlacement(
                        "Vehicle is not positioned at station".to_string(),
                    ));
                }
                let transfer = match self
                    .world
                    .vehicles
                    .get(vehicle_id)
                    .and_then(|v| v.cargo.iter().find(|(c, _)| *c == *cargo_type))
                {
                    Some((_, a)) => std::cmp::min(a.0, amount.0),
                    None => return CommandResult::Failure(CommandFailure::NoCargoAvailable),
                };
                if transfer == 0 {
                    return CommandResult::Failure(CommandFailure::NoCargoAvailable);
                }

                // Every failure path above has already returned, so `transfer >
                // 0` and nothing has been mutated yet. Allocate the packet id a
                // split might need (needs the whole `self.world`, so it cannot
                // be done while `vehicle` is borrowed) before touching the
                // vehicle or station.
                let packet_split_id = self.world.next_cargo_packet_id();

                let vehicle =
                    self.world.vehicles.get_mut(vehicle_id).expect(
                        "vehicle existed moments ago in this same synchronous command handler",
                    );
                if let Some(cargo_entry) = vehicle.cargo.iter_mut().find(|(c, _)| *c == *cargo_type)
                {
                    cargo_entry.1 .0 -= transfer;
                }
                // Keep packet provenance in step with the aggregate: drop the
                // same amount of this cargo type from `packets`, oldest packet
                // first, so `packets` never overstates what the vehicle is
                // actually carrying. The packets removed here are exactly the
                // cargo being delivered, so their provenance drives the
                // revenue calculation below -- the same rule every other
                // unload path uses.
                let taken_packets = vehicle
                    .packets
                    .take_up_to_by_type(*cargo_type, transfer, || packet_split_id);
                let company_id = vehicle.company_id;

                let station =
                    self.world.stations.get_mut(station_id).expect(
                        "station existed moments ago in this same synchronous command handler",
                    );
                if let Some(g) = station
                    .goods
                    .iter_mut()
                    .find(|g| g.cargo_type == *cargo_type)
                {
                    g.delivered_since_last_visit.0 += transfer;
                } else {
                    let mut g = GoodsEntry::new(*cargo_type);
                    g.delivered_since_last_visit = CargoAmount(transfer);
                    station.goods.push(g);
                }
                let revenue = crate::revenue::cargo_delivery_revenue(
                    &taken_packets,
                    *cargo_type,
                    CargoAmount(transfer),
                    vehicle_position,
                    self.world.tick,
                    &self.world.stations,
                    &self.world.cargo_types,
                );
                if let Some(company) = self.world.companies.get_mut(&company_id) {
                    company.money = company.money.saturating_add(revenue);
                }
                CommandResult::Success(CommandSuccess::CargoUnloaded {
                    transferred: CargoAmount(transfer),
                    revenue,
                })
            }
            Command::BuildRail {
                company_id,
                tile,
                track,
                rail_type,
            } => {
                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::RailTile,
                );
                let company = match self.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }
                match self
                    .world
                    .map
                    .build_rail(*tile, *track, *rail_type, Some(*company_id))
                {
                    Ok(()) => {
                        let company = self.world.companies.get_mut(company_id).unwrap();
                        company.money = company.money.sub_checked(cost).unwrap_or(Money(0));
                        CommandResult::Success(CommandSuccess::RailBuilt {
                            tile: *tile,
                            track: *track,
                        })
                    }
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::RemoveRail {
                company_id,
                tile,
                track,
            } => {
                if !self.world.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                match self.world.map.remove_rail(*tile, *track) {
                    Ok(()) => CommandResult::Success(CommandSuccess::RailRemoved {
                        tile: *tile,
                        track: *track,
                    }),
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::BuildSignal {
                company_id,
                tile,
                signal,
                one_way,
            } => {
                let cost = Money(50);
                let company = match self.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }
                match self.world.map.build_signal(*tile, *signal, *one_way) {
                    Ok(()) => {
                        let company = self.world.companies.get_mut(company_id).unwrap();
                        company.money = company.money.sub_checked(cost).unwrap_or(Money(0));
                        CommandResult::Success(CommandSuccess::SignalBuilt {
                            tile: *tile,
                            signal: *signal,
                        })
                    }
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::AttachWagon {
                company_id,
                vehicle_id,
                wagon_def,
            } => {
                // Task 7d, Defect 2: validate the company AND the target
                // consist exist before checking affordability or charging.
                // The previous order debited `wagon_def.cost` first and only
                // then confirmed `vehicle_id` names a live `TrainConsist`, so
                // attaching a wagon to an unknown/non-train vehicle was a
                // paid no-op -- a `Failure` that still mutated state, which
                // `memory/safeguards.md` section 4 forbids.
                if !self.world.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if !self.world.train_consists.contains_key(vehicle_id) {
                    return CommandResult::Failure(CommandFailure::VehicleNotFound(*vehicle_id));
                }
                let company = self.world.companies.get(company_id).unwrap();
                if company.money.0 < wagon_def.cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: wagon_def.cost,
                        available: company.money,
                    });
                }
                let company = self.world.companies.get_mut(company_id).unwrap();
                company.money = match company.money.sub_checked(wagon_def.cost) {
                    Ok(m) => m,
                    Err(_) => {
                        return CommandResult::Failure(CommandFailure::InsufficientFunds {
                            required: wagon_def.cost,
                            available: company.money,
                        })
                    }
                };
                let consist = self.world.train_consists.get_mut(vehicle_id).unwrap();
                let (last_pos, last_track) = consist
                    .wagons
                    .last()
                    .map(|w| (w.position, w.track))
                    .unwrap_or_else(|| {
                        let pos = self
                            .world
                            .vehicles
                            .get(vehicle_id)
                            .map(|v| v.position)
                            .unwrap_or(TileIndex::new(0, 0));
                        (pos, consist.current_track)
                    });
                consist.wagons.push(transport_world::train::TrainWagon::new(
                    wagon_def.clone(),
                    last_pos,
                    last_track,
                ));
                CommandResult::Success(CommandSuccess::WagonAttached(*vehicle_id))
            }
            Command::BuildRoad {
                company_id,
                tile,
                road_bits,
                road_type,
            } => {
                let cost = Money(
                    transport_economy::costs::construction_cost(
                        transport_economy::costs::ConstructionKind::RoadTile,
                    )
                    .0
                    .saturating_mul(road_bits.count() as i64),
                );
                let company = match self.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }
                match self
                    .world
                    .map
                    .build_road(*tile, *road_bits, *road_type, Some(*company_id))
                {
                    Ok(()) => {
                        let company = self.world.companies.get_mut(company_id).unwrap();
                        company.money = company.money.sub_checked(cost).unwrap_or(Money(0));
                        let current_bits = self.world.map.get_road_bits(*tile).unwrap_or(*road_bits);
                        CommandResult::Success(CommandSuccess::RoadBuilt {
                            tile: *tile,
                            road_bits: current_bits,
                        })
                    }
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::RemoveRoad {
                company_id,
                tile,
                road_bits,
            } => {
                if !self.world.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                match self.world.map.remove_road(*tile, *road_bits) {
                    Ok(()) => {
                        let remaining_bits = self.world.map.get_road_bits(*tile).unwrap_or(RoadBits::empty());
                        CommandResult::Success(CommandSuccess::RoadRemoved {
                            tile: *tile,
                            road_bits: remaining_bits,
                        })
                    }
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::BuildRoadStop {
                company_id,
                tile,
                stop_type,
            } => {
                let cost = Money(250);
                let company = match self.world.companies.get(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }

                // Find every existing station owned by the company with a
                // tile within range, and deterministically pick the lowest
                // `StationID` among them (Task 7d, Defect 4:
                // `memory/safeguards.md` section 1 forbids letting `HashMap`
                // iteration order -- which varies between `HashMap`
                // instances -- decide which station a new stop attaches to;
                // this must produce the same answer as
                // `ApiSubsystemDriver::execute_command`'s copy of this same
                // search in `transport-api`).
                let mut nearby_candidates: Vec<StationID> = self
                    .world
                    .stations
                    .iter()
                    .filter(|(_, station)| {
                        station.company_id == Some(*company_id)
                            && station.tiles.iter().any(|s_tile| {
                                let dx = (s_tile.x as i32 - tile.x as i32).abs();
                                let dy = (s_tile.y as i32 - tile.y as i32).abs();
                                dx <= 2 && dy <= 2
                            })
                    })
                    .map(|(&sid, _)| sid)
                    .collect();
                nearby_candidates.sort_by_key(|sid| sid.0);
                let existing_station_id = nearby_candidates.first().copied();

                // Task 7d, Defect 3: nothing above this point writes to
                // `self.world.stations` or `self.world.companies` -- not even
                // for a brand-new station's id, which `next_station_id_checked`
                // only computes, never allocates by side effect. Whether we
                // attach to `existing_station_id` or need a fresh one is
                // decided here, but the actual `Station` mutation/insertion is
                // deferred until `Map::build_road_stop` below confirms the
                // placement is valid, so a rejected placement (e.g. the tile
                // is not Road/Clear/Grass) leaves every existing station's
                // tile list untouched and creates no new station.
                let (station_id, is_new_station) = match existing_station_id {
                    Some(sid) => (sid, false),
                    None => {
                        let sid = match self.world.next_station_id_checked() {
                            Ok(id) => id,
                            Err(f) => return CommandResult::Failure(f),
                        };
                        (sid, true)
                    }
                };

                match self.world.map.build_road_stop(*tile, *stop_type, station_id, Some(*company_id)) {
                    Ok(()) => {
                        if is_new_station {
                            let stop_name = match stop_type {
                                RoadStopType::BusStop => format!("Bus Stop #{}", station_id.0),
                                RoadStopType::TruckBay => format!("Truck Bay #{}", station_id.0),
                                _ => format!("Road Stop #{}", station_id.0),
                            };
                            let mut station = Station::new(station_id, stop_name, vec![*tile]);
                            station.company_id = Some(*company_id);
                            self.world.stations.insert(station_id, station);
                        } else if let Some(st) = self.world.stations.get_mut(&station_id) {
                            if !st.tiles.contains(tile) {
                                st.tiles.push(*tile);
                            }
                        }
                        self.world.tile_to_station.insert(*tile, station_id);
                        let company = self.world.companies.get_mut(company_id).unwrap();
                        company.money = company.money.sub_checked(cost).unwrap_or(Money(0));
                        CommandResult::Success(CommandSuccess::RoadStopBuilt {
                            tile: *tile,
                            station_id,
                            stop_type: *stop_type,
                        })
                    }
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::BuildBridge {
                company_id,
                start_tile,
                end_tile,
                transport_mode,
                bridge_type,
            } => {
                let company = match self.world.companies.get(company_id) {
                    Some(c) => c,
                    None => return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id)),
                };
                if !self.world.map.size().is_valid_index(*start_tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*start_tile));
                }
                if !self.world.map.size().is_valid_index(*end_tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*end_tile));
                }
                let start_tile_val = self.world.map.get(*start_tile).unwrap();
                let end_tile_val = self.world.map.get(*end_tile).unwrap();
                let start_h_raw = start_tile_val.base.height;
                let end_h_raw = end_tile_val.base.height;
                if start_h_raw != end_h_raw {
                    return CommandResult::Failure(CommandFailure::InvalidPlacement(
                        "Bridge ramp elevations must match".to_string(),
                    ));
                }
                let start_h = start_h_raw.clamp(0, 127) as u8;

                let bridge_id = match self.next_bridge_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };

                let span = match transport_world::BridgeSpan::new(
                    bridge_id,
                    *company_id,
                    *transport_mode,
                    *bridge_type,
                    *start_tile,
                    *end_tile,
                    start_h,
                ) {
                    Ok(s) => s,
                    Err(e) => return CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string())),
                };

                let all_tiles = span.all_tiles();
                for t in &all_tiles {
                    if !self.world.map.size().is_valid_index(*t) {
                        return CommandResult::Failure(CommandFailure::OutOfBounds(*t));
                    }
                    if self.world.tile_to_bridge.contains_key(t) || self.world.tile_to_tunnel.contains_key(t) {
                        return CommandResult::Failure(CommandFailure::TileOccupied(*t));
                    }
                    let tv = self.world.map.get(*t).unwrap();
                    if *t == span.start_tile || *t == span.end_tile {
                        if matches!(tv.base.kind, transport_types::enum_::TileKind::Water | transport_types::enum_::TileKind::Station | transport_types::enum_::TileKind::Industry) {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Bridge ramp cannot be placed on water, station, or industry".to_string(),
                            ));
                        }
                    } else {
                        if tv.base.height > start_h_raw {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Terrain height exceeds bridge deck elevation".to_string(),
                            ));
                        }
                        if matches!(tv.base.kind, transport_types::enum_::TileKind::Station | transport_types::enum_::TileKind::Industry) {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Bridge cannot span across station or industry".to_string(),
                            ));
                        }
                    }
                }

                let total_tiles = all_tiles.len() as u32;
                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::Bridge {
                        length: total_tiles,
                        bridge_type: *bridge_type,
                    },
                );
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }

                let comp = self.world.companies.get_mut(company_id).unwrap();
                comp.money = comp.money.sub_checked(cost).unwrap_or(Money(0));

                for t in &all_tiles {
                    let piece = if *t == span.start_tile {
                        transport_types::BridgePiece::RampStart
                    } else if *t == span.end_tile {
                        transport_types::BridgePiece::RampEnd
                    } else {
                        transport_types::BridgePiece::Middle
                    };
                    let info = transport_types::TunnelBridgeTileInfo::new_bridge(
                        *transport_mode,
                        span.axis,
                        piece,
                        *bridge_type,
                        Some(bridge_id),
                        start_h,
                    );
                    if let Some(tile_mut) = self.world.map.get_mut(*t) {
                        tile_mut.base.kind = transport_types::enum_::TileKind::TunnelBridge;
                        tile_mut.extension.data = info.encode();
                    }
                    self.world.tile_to_bridge.insert(*t, bridge_id);
                }
                let span_len = span.length;
                self.world.bridges.insert(bridge_id, span);

                CommandResult::Success(CommandSuccess::BridgeBuilt {
                    bridge_id,
                    length: span_len,
                })
            }
            Command::RemoveBridge { company_id, tile } => {
                if !self.world.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if !self.world.map.size().is_valid_index(*tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*tile));
                }
                let bridge_id = match self.world.tile_to_bridge.get(tile) {
                    Some(id) => *id,
                    None => return CommandResult::Failure(CommandFailure::InvalidPlacement("No bridge at tile".to_string())),
                };
                let span = match self.world.bridges.get(&bridge_id) {
                    Some(s) => s.clone(),
                    None => return CommandResult::Failure(CommandFailure::InvalidPlacement("Bridge span not found".to_string())),
                };

                for veh in self.world.vehicles.values() {
                    if span.all_tiles().contains(&veh.position) {
                        return CommandResult::Failure(CommandFailure::TileOccupied(veh.position));
                    }
                }

                let removal_cost = Money(150);
                let company = self.world.companies.get_mut(company_id).unwrap();
                if company.money.0 < removal_cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: removal_cost,
                        available: company.money,
                    });
                }
                company.money = company.money.sub_checked(removal_cost).unwrap_or(Money(0));

                for t in span.all_tiles() {
                    self.world.tile_to_bridge.remove(&t);
                    if let Some(tile_mut) = self.world.map.get_mut(t) {
                        if tile_mut.base.height == 0 {
                            tile_mut.base.kind = transport_types::enum_::TileKind::Water;
                        } else {
                            tile_mut.base.kind = transport_types::enum_::TileKind::Clear;
                        }
                        tile_mut.extension.data = 0;
                    }
                }
                self.world.bridges.remove(&bridge_id);

                CommandResult::Success(CommandSuccess::BridgeRemoved { bridge_id })
            }
            Command::BuildTunnel {
                company_id,
                start_tile,
                end_tile,
                transport_mode,
            } => {
                let company = match self.world.companies.get(company_id) {
                    Some(c) => c,
                    None => return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id)),
                };
                if !self.world.map.size().is_valid_index(*start_tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*start_tile));
                }
                let start_tile_val = self.world.map.get(*start_tile).unwrap();
                let start_h_raw = start_tile_val.base.height;
                let start_h = start_h_raw.clamp(0, 127) as u8;

                let resolved_end_tile = match end_tile {
                    Some(et) => *et,
                    None => {
                        let dirs = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)];
                        let mut found = None;
                        for (dx, dy) in dirs {
                            let mut cur_x = start_tile.x as i32 + dx;
                            let mut cur_y = start_tile.y as i32 + dy;
                            let mut step = 0;
                            while cur_x >= 0
                                && cur_y >= 0
                                && (cur_x as u16) < self.world.map.size().width
                                && (cur_y as u16) < self.world.map.size().height
                                && step < 32
                            {
                                step += 1;
                                let cand_tile = TileIndex::new(cur_x as u16, cur_y as u16);
                                if let Some(ct_val) = self.world.map.get(cand_tile) {
                                    if step >= 2 && ct_val.base.height == start_h_raw {
                                        found = Some(cand_tile);
                                        break;
                                    }
                                    if ct_val.base.height < start_h_raw {
                                        break;
                                    }
                                }
                                cur_x += dx;
                                cur_y += dy;
                            }
                            if found.is_some() {
                                break;
                            }
                        }
                        match found {
                            Some(et) => et,
                            None => return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Could not find opposing tunnel portal with matching elevation".to_string(),
                            )),
                        }
                    }
                };

                if !self.world.map.size().is_valid_index(resolved_end_tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(resolved_end_tile));
                }
                let end_tile_val = self.world.map.get(resolved_end_tile).unwrap();
                if end_tile_val.base.height != start_h_raw {
                    return CommandResult::Failure(CommandFailure::InvalidPlacement(
                        "Tunnel portal elevations must match".to_string(),
                    ));
                }

                let tunnel_id = match self.next_tunnel_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };

                let tunnel = match transport_world::Tunnel::new(
                    tunnel_id,
                    *company_id,
                    *transport_mode,
                    *start_tile,
                    resolved_end_tile,
                    start_h,
                ) {
                    Ok(t) => t,
                    Err(e) => return CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string())),
                };

                let all_tiles = tunnel.all_tiles();
                for t in &all_tiles {
                    if !self.world.map.size().is_valid_index(*t) {
                        return CommandResult::Failure(CommandFailure::OutOfBounds(*t));
                    }
                    if self.world.tile_to_bridge.contains_key(t) || self.world.tile_to_tunnel.contains_key(t) {
                        return CommandResult::Failure(CommandFailure::TileOccupied(*t));
                    }
                    let tv = self.world.map.get(*t).unwrap();
                    if *t == tunnel.start_portal || *t == tunnel.end_portal {
                        if matches!(tv.base.kind, transport_types::enum_::TileKind::Water | transport_types::enum_::TileKind::Station | transport_types::enum_::TileKind::Industry) {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Tunnel portal cannot be placed on water, station, or industry".to_string(),
                            ));
                        }
                    } else if tv.base.height < start_h_raw {
                        return CommandResult::Failure(CommandFailure::InvalidPlacement(
                            "Intermediate terrain elevation lower than tunnel bore".to_string(),
                        ));
                    }
                }

                let total_tiles = all_tiles.len() as u32;
                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::Tunnel {
                        length: total_tiles,
                    },
                );
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }

                let comp = self.world.companies.get_mut(company_id).unwrap();
                comp.money = comp.money.sub_checked(cost).unwrap_or(Money(0));

                for t in &all_tiles {
                    let info = if *t == tunnel.start_portal {
                        transport_types::TunnelBridgeTileInfo::new_tunnel(
                            *transport_mode,
                            tunnel.axis,
                            transport_types::TunnelPortal::Entrance,
                            Some(tunnel_id),
                            start_h,
                        )
                    } else if *t == tunnel.end_portal {
                        transport_types::TunnelBridgeTileInfo::new_tunnel(
                            *transport_mode,
                            tunnel.axis,
                            transport_types::TunnelPortal::Exit,
                            Some(tunnel_id),
                            start_h,
                        )
                    } else {
                        transport_types::TunnelBridgeTileInfo {
                            is_tunnel: true,
                            transport_mode: *transport_mode,
                            axis: tunnel.axis,
                            piece: transport_types::TunnelBridgePiece::Bridge(
                                transport_types::BridgePiece::Middle,
                            ),
                            bridge_type: transport_types::BridgeType::Wooden,
                            span_id: Some(tunnel_id.0),
                            height: start_h,
                        }
                    };

                    if let Some(tile_mut) = self.world.map.get_mut(*t) {
                        tile_mut.base.kind = transport_types::enum_::TileKind::TunnelBridge;
                        tile_mut.extension.data = info.encode();
                    }
                    self.world.tile_to_tunnel.insert(*t, tunnel_id);
                }
                let tunnel_len = tunnel.length;
                self.world.tunnels.insert(tunnel_id, tunnel);

                CommandResult::Success(CommandSuccess::TunnelBuilt {
                    tunnel_id,
                    length: tunnel_len,
                })
            }
            Command::RemoveTunnel { company_id, tile } => {
                if !self.world.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if !self.world.map.size().is_valid_index(*tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*tile));
                }
                let tunnel_id = match self.world.tile_to_tunnel.get(tile) {
                    Some(id) => *id,
                    None => return CommandResult::Failure(CommandFailure::InvalidPlacement("No tunnel at tile".to_string())),
                };
                let tunnel = match self.world.tunnels.get(&tunnel_id) {
                    Some(t) => t.clone(),
                    None => return CommandResult::Failure(CommandFailure::InvalidPlacement("Tunnel not found".to_string())),
                };

                for veh in self.world.vehicles.values() {
                    if tunnel.all_tiles().contains(&veh.position) {
                        return CommandResult::Failure(CommandFailure::TileOccupied(veh.position));
                    }
                }

                let removal_cost = Money(250);
                let company = self.world.companies.get_mut(company_id).unwrap();
                if company.money.0 < removal_cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: removal_cost,
                        available: company.money,
                    });
                }
                company.money = company.money.sub_checked(removal_cost).unwrap_or(Money(0));

                for t in tunnel.all_tiles() {
                    self.world.tile_to_tunnel.remove(&t);
                    if let Some(tile_mut) = self.world.map.get_mut(t) {
                        tile_mut.base.kind = transport_types::enum_::TileKind::Clear;
                        tile_mut.extension.data = 0;
                    }
                }
                self.world.tunnels.remove(&tunnel_id);

                CommandResult::Success(CommandSuccess::TunnelRemoved { tunnel_id })
            }
            Command::BuildAirport {
                company_id,
                top_left,
                airport_type,
            } => {
                let company = match self.world.companies.get(company_id) {
                    Some(c) => c,
                    None => return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id)),
                };
                let (width, height) = airport_type.dimensions();
                for dy in 0..height {
                    for dx in 0..width {
                        let t = TileIndex::new(top_left.x + dx, top_left.y + dy);
                        if !self.world.map.size().is_valid_index(t) {
                            return CommandResult::Failure(CommandFailure::OutOfBounds(t));
                        }
                    }
                }

                let ref_tile = self.world.map.get(*top_left).unwrap();
                let base_height = ref_tile.base.height;

                for dy in 0..height {
                    for dx in 0..width {
                        let t = TileIndex::new(top_left.x + dx, top_left.y + dy);
                        if self.world.tile_to_airport.contains_key(&t)
                            || self.world.tile_to_station.contains_key(&t)
                            || self.world.tile_to_bridge.contains_key(&t)
                            || self.world.tile_to_tunnel.contains_key(&t)
                            || self.world.tile_to_industry.contains_key(&t)
                        {
                            return CommandResult::Failure(CommandFailure::TileOccupied(t));
                        }
                        let tv = self.world.map.get(t).unwrap();
                        if tv.base.height != base_height {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Airport requires level terrain".to_string(),
                            ));
                        }
                        if matches!(
                            tv.base.kind,
                            transport_types::enum_::TileKind::Water
                                | transport_types::enum_::TileKind::Station
                                | transport_types::enum_::TileKind::Industry
                                | transport_types::enum_::TileKind::TunnelBridge
                                | transport_types::enum_::TileKind::Rail
                                | transport_types::enum_::TileKind::Road
                        ) {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Airport footprint cannot overlap existing infrastructure or water".to_string(),
                            ));
                        }
                    }
                }

                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::Airport {
                        airport_type: *airport_type,
                    },
                );
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }

                let airport_id = match self.next_airport_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                let station_id = match self.world.next_station_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };

                let comp = self.world.companies.get_mut(company_id).unwrap();
                comp.money = comp.money.sub_checked(cost).unwrap_or(Money(0));

                let airport = transport_world::Airport::new(
                    airport_id,
                    station_id,
                    Some(*company_id),
                    *airport_type,
                    *top_left,
                );

                let mut station = Station::new(
                    station_id,
                    format!("{airport_type:?} Airport"),
                    airport.tiles.clone(),
                );
                station.company_id = Some(*company_id);
                station.operator_rating = 130;
                for cargo_id in self.world.cargo_types.keys() {
                    station.goods.push(GoodsEntry::new(*cargo_id));
                }

                for t in &airport.tiles {
                    if let Some(info) = airport.tile_info_at(*t) {
                        if let Some(tile_mut) = self.world.map.get_mut(*t) {
                            tile_mut.base.kind = transport_types::enum_::TileKind::Airport;
                            tile_mut.base.owner = Some(*company_id);
                            tile_mut.extension.data = info.encode();
                        }
                    }
                    self.world.tile_to_station.insert(*t, station_id);
                    self.world.tile_to_airport.insert(*t, airport_id);
                }

                self.world.stations.insert(station_id, station);
                self.world.airports.insert(airport_id, airport);

                CommandResult::Success(CommandSuccess::AirportBuilt {
                    airport_id,
                    station_id,
                })
            }
            Command::DemolishAirport {
                company_id,
                airport_id,
            } => {
                if !self.world.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                let airport = match self.world.airports.get(airport_id) {
                    Some(a) => a.clone(),
                    None => return CommandResult::Failure(CommandFailure::AirportNotFound(*airport_id)),
                };

                for veh in self.world.vehicles.values() {
                    if airport.tiles.contains(&veh.position) {
                        return CommandResult::Failure(CommandFailure::TileOccupied(veh.position));
                    }
                }
                for ac in self.world.aircraft.values() {
                    if ac.origin_airport == Some(*airport_id) || ac.destination_airport == Some(*airport_id) {
                        return CommandResult::Failure(CommandFailure::InvalidPlacement(
                            "Airport has active fleet assignments".to_string(),
                        ));
                    }
                }

                let removal_cost = Money(1_000);
                let company = self.world.companies.get_mut(company_id).unwrap();
                if company.money.0 < removal_cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: removal_cost,
                        available: company.money,
                    });
                }
                company.money = company.money.sub_checked(removal_cost).unwrap_or(Money(0));

                for t in &airport.tiles {
                    self.world.tile_to_airport.remove(t);
                    self.world.tile_to_station.remove(t);
                    if let Some(tile_mut) = self.world.map.get_mut(*t) {
                        tile_mut.base.kind = transport_types::enum_::TileKind::Clear;
                        tile_mut.base.owner = None;
                        tile_mut.extension.data = 0;
                    }
                }
                self.world.stations.remove(&airport.station_id);
                self.world.airports.remove(airport_id);

                CommandResult::Success(CommandSuccess::AirportRemoved {
                    airport_id: *airport_id,
                })
            }
            Command::PurchaseAircraft {
                company_id,
                airport_id,
                aircraft_type,
            } => {
                let company = match self.world.companies.get(company_id) {
                    Some(c) => c,
                    None => return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id)),
                };
                let (gate_idx, spawn_pos) = {
                    let airport = match self.world.airports.get(airport_id) {
                        Some(a) => a,
                        None => return CommandResult::Failure(CommandFailure::AirportNotFound(*airport_id)),
                    };

                    if !aircraft_type.can_land_at(airport.airport_type) {
                        return CommandResult::Failure(CommandFailure::IncompatibleAircraft {
                            aircraft: *aircraft_type,
                            airport: airport.airport_type,
                        });
                    }

                    let g_idx = match airport.find_available_gate() {
                        Some(idx) => idx,
                        None => return CommandResult::Failure(CommandFailure::CapacityExceeded),
                    };
                    let pos = airport.gate_tile(g_idx).unwrap_or(airport.top_left);
                    (g_idx, pos)
                };

                let cost = aircraft_type.base_cost();
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }

                let vehicle_id = match self.world.next_vehicle_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                let order_list_id = match self.world.next_order_list_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };

                let comp = self.world.companies.get_mut(company_id).unwrap();
                comp.money = comp.money.sub_checked(cost).unwrap_or(Money(0));

                let def = match aircraft_type {
                    transport_types::AircraftType::SmallPropeller => {
                        transport_world::AircraftDef::default_propeller()
                    }
                    transport_types::AircraftType::PassengerJetliner => {
                        transport_world::AircraftDef::default_jetliner()
                    }
                    transport_types::AircraftType::Helicopter => {
                        transport_world::AircraftDef::default_helicopter()
                    }
                };

                let airport_mut = self.world.airports.get_mut(airport_id).unwrap();
                airport_mut.reserve_gate(gate_idx, vehicle_id);

                let mut consist = transport_world::AircraftConsist::new(vehicle_id, def.clone());
                consist.origin_airport = Some(*airport_id);
                consist.assigned_gate = Some(gate_idx as u8);
                consist.flight_state = transport_types::AircraftFlightState::ParkedAtGate {
                    gate_idx: gate_idx as u8,
                };

                let vehicle = Vehicle {
                    id: vehicle_id,
                    company_id: *company_id,
                    engine_id: def.engine_id,
                    kind: transport_types::enum_::VehicleKind::Aircraft,
                    position: spawn_pos,
                    velocity: 0,
                    sub_tile_position: (8, 8),
                    current_order: None,
                    state: VehicleState::Idle,
                    cargo: Vec::new(),
                    packets: transport_world::cargo_packet::CargoPacketQueue::new(),
                    orders: order_list_id,
                    next_waypoint: None,
                    built_at: self.world.tick,
                    // From the SAME `AircraftDef` this consist was just
                    // built with -- NOT `world.engines`, which has never had
                    // an entry for any aircraft `EngineID` (10/11/12): that
                    // gap is exactly why resale and running costs for
                    // aircraft were broken before this field existed.
                    purchase_price: def.cost,
                    running_cost_basis: def.running_cost,
                };

                self.world.order_lists.insert(order_list_id, Vec::new());
                self.world.vehicles.insert(vehicle_id, vehicle);
                self.world.aircraft.insert(vehicle_id, consist);

                CommandResult::Success(CommandSuccess::AircraftPurchased(vehicle_id))
            }
        }
    }

    /// Generate the next BridgeID using checked arithmetic.
    pub fn next_bridge_id_checked(&self) -> Result<BridgeID, CommandFailure> {
        let max_id = self.world.bridges.keys().map(|id| id.0).max();
        let next_val = match max_id {
            None => 0,
            Some(v) => v.checked_add(1).ok_or(CommandFailure::BridgeIdExhausted)?,
        };
        if next_val == BridgeID::INVALID.0 {
            return Err(CommandFailure::BridgeIdExhausted);
        }
        Ok(BridgeID(next_val))
    }

    /// Generate the next TunnelID using checked arithmetic.
    pub fn next_tunnel_id_checked(&self) -> Result<TunnelID, CommandFailure> {
        let max_id = self.world.tunnels.keys().map(|id| id.0).max();
        let next_val = match max_id {
            None => 0,
            Some(v) => v.checked_add(1).ok_or(CommandFailure::TunnelIdExhausted)?,
        };
        if next_val == TunnelID::INVALID.0 {
            return Err(CommandFailure::TunnelIdExhausted);
        }
        Ok(TunnelID(next_val))
    }

    /// Generate the next AirportID using checked arithmetic.
    pub fn next_airport_id_checked(&self) -> Result<transport_types::AirportID, CommandFailure> {
        let max_id = self.world.airports.keys().map(|id| id.0).max();
        let next_val = match max_id {
            None => 0,
            Some(v) => v.checked_add(1).ok_or(CommandFailure::AirportIdExhausted)?,
        };
        if next_val == transport_types::AirportID::INVALID.0 {
            return Err(CommandFailure::AirportIdExhausted);
        }
        Ok(transport_types::AirportID(next_val))
    }

    #[deprecated(note = "Use next_company_id_checked instead to avoid ID exhaustion issues")]
    pub fn next_company_id(&mut self) -> CompanyID {
        self.world.next_company_id_checked().unwrap_or(CompanyID(0))
    }

    /// Advance flight state machine for an aircraft vehicle
    pub fn advance_aircraft_flight(&mut self, vehicle_id: VehicleID) {
        let (orders_id, vehicle_pos, vehicle_state, current_order_opt) = {
            let v = match self.world.vehicles.get(&vehicle_id) {
                Some(v) => v,
                None => return,
            };
            (v.orders, v.position, v.state, v.current_order)
        };

        let orders = match self.world.order_lists.get(&orders_id) {
            Some(list) if !list.is_empty() => list.clone(),
            _ => {
                if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                    v.current_order = None;
                    v.state = VehicleState::Idle;
                }
                return;
            }
        };

        let orders_len = orders.len();
        let current_idx = match current_order_opt {
            Some(idx) if (idx.0 as usize) < orders_len => idx.0 as usize,
            _ => {
                if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                    v.current_order = Some(OrderIndex(0));
                    v.state = VehicleState::Idle;
                }
                0
            }
        };

        let order = &orders[current_idx];
        let dest_station_id = match order {
            OrderType::GoToStation { station_id, .. } => *station_id,
            OrderType::WaitTime(ticks) => {
                let (next_order, next_state) = match vehicle_state {
                    VehicleState::Waiting(rem) => {
                        if rem <= 1 {
                            (Some(OrderIndex(((current_idx + 1) % orders_len) as u16)), VehicleState::Idle)
                        } else {
                            (current_order_opt, VehicleState::Waiting(rem - 1))
                        }
                    }
                    _ => {
                        if *ticks <= 1 {
                            (Some(OrderIndex(((current_idx + 1) % orders_len) as u16)), VehicleState::Idle)
                        } else {
                            (current_order_opt, VehicleState::Waiting(*ticks - 1))
                        }
                    }
                };
                if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                    v.current_order = next_order;
                    v.state = next_state;
                }
                return;
            }
            _ => return,
        };

        let dest_airport_id = self
            .world
            .airports
            .iter()
            .find(|(_, a)| a.station_id == dest_station_id)
            .map(|(id, _)| *id);

        let dest_apt = match dest_airport_id.and_then(|id| self.world.airports.get(&id).cloned()) {
            Some(a) => a,
            None => {
                if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                    v.current_order = Some(OrderIndex(((current_idx + 1) % orders_len) as u16));
                    v.state = VehicleState::Idle;
                }
                return;
            }
        };

        let (is_vtol, flight_state) = {
            let c = match self.world.aircraft.get_mut(&vehicle_id) {
                Some(c) => c,
                None => return,
            };
            c.destination_airport = Some(dest_apt.id);
            (
                c.def.aircraft_type == transport_types::AircraftType::Helicopter,
                c.flight_state,
            )
        };

        match flight_state {
            transport_types::AircraftFlightState::ParkedAtGate { gate_idx } => {
                let is_at_dest = dest_apt.tiles.contains(&vehicle_pos);
                if is_at_dest {
                    if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                        v.current_order = Some(OrderIndex(((current_idx + 1) % orders_len) as u16));
                        v.state = VehicleState::Loading;
                    }
                    if let Some(c) = self.world.aircraft.get_mut(&vehicle_id) {
                        c.speed_kmh = 0;
                        c.target_speed_kmh = 0;
                    }
                    return;
                }

                let dep_apt_id = self.world.tile_to_airport.get(&vehicle_pos).copied();
                if let Some(dep_id) = dep_apt_id {
                    let (can_depart, rw_slot) = {
                        let dep_apt = self.world.airports.get_mut(&dep_id).unwrap();
                        if is_vtol {
                            dep_apt.release_gate(gate_idx as usize, vehicle_id);
                            (true, None)
                        } else if let Some(rw_idx) = dep_apt.find_available_runway() {
                            dep_apt.reserve_runway(rw_idx, vehicle_id);
                            dep_apt.release_gate(gate_idx as usize, vehicle_id);
                            (true, Some(rw_idx as u8))
                        } else {
                            (false, None)
                        }
                    };

                    if can_depart {
                        let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                        c.assigned_gate = None;
                        if is_vtol {
                            c.altitude_z = 8;
                            c.target_speed_kmh = c.def.max_speed_kmh;
                            c.flight_state = transport_types::AircraftFlightState::Climbing { target_altitude: 32 };
                        } else {
                            c.assigned_runway = rw_slot;
                            c.target_speed_kmh = 40;
                            c.flight_state = transport_types::AircraftFlightState::TaxiingToRunway {
                                target_runway: rw_slot.unwrap_or(0),
                            };
                        }
                        if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                            v.state = VehicleState::Traveling;
                        }
                    } else if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                        v.state = VehicleState::Waiting(1);
                    }
                }
            }
            transport_types::AircraftFlightState::TaxiingToRunway { target_runway } => {
                let dep_apt_id = self.world.tile_to_airport.get(&vehicle_pos).copied();
                if let Some(dep_id) = dep_apt_id {
                    let threshold = self.world.airports.get(&dep_id).and_then(|a| a.runway_threshold(target_runway as usize));
                    if let Some(thresh) = threshold {
                        if vehicle_pos == thresh {
                            let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                            c.target_speed_kmh = c.def.max_speed_kmh / 2;
                            c.flight_state = transport_types::AircraftFlightState::TakeoffRun { runway_idx: target_runway };
                        } else {
                            let next = step_towards(vehicle_pos, thresh, &self.world.map);
                            if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                                v.position = next;
                            }
                        }
                    }
                }
            }
            transport_types::AircraftFlightState::TakeoffRun { runway_idx } => {
                let dep_apt_id = self.world.tile_to_airport.get(&vehicle_pos).copied();
                if let Some(dep_id) = dep_apt_id {
                    let end_pos = self.world.airports.get(&dep_id).and_then(|a| a.runway_end(runway_idx as usize));
                    if let Some(end) = end_pos {
                        let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                        c.step_speed(0.033);
                        if vehicle_pos == end {
                            let dep_apt = self.world.airports.get_mut(&dep_id).unwrap();
                            dep_apt.release_runway(runway_idx as usize, vehicle_id);
                            let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                            c.assigned_runway = None;
                            c.altitude_z = 10;
                            c.target_speed_kmh = c.def.max_speed_kmh;
                            c.flight_state = transport_types::AircraftFlightState::Climbing { target_altitude: 48 };
                        } else {
                            let next = step_towards(vehicle_pos, end, &self.world.map);
                            if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                                v.position = next;
                            }
                        }
                    }
                }
            }
            transport_types::AircraftFlightState::Climbing { target_altitude } => {
                let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                c.step_speed(0.033);
                c.altitude_z = (c.altitude_z + 8).min(target_altitude);
                let next = step_towards(vehicle_pos, dest_apt.top_left, &self.world.map);
                if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                    v.position = next;
                }
                if c.altitude_z >= target_altitude {
                    c.flight_state = transport_types::AircraftFlightState::Cruising { altitude: target_altitude };
                }
            }
            transport_types::AircraftFlightState::Cruising { altitude: _ } => {
                let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                c.step_speed(0.033);
                let dist = (vehicle_pos.x as i32 - dest_apt.top_left.x as i32).abs().max(
                    (vehicle_pos.y as i32 - dest_apt.top_left.y as i32).abs()
                );
                if dist <= 3 {
                    if is_vtol {
                        c.flight_state = transport_types::AircraftFlightState::DescentApproach { target_runway: 0 };
                        c.target_speed_kmh = 60;
                    } else {
                        let dest_apt_mut = self.world.airports.get_mut(&dest_apt.id).unwrap();
                        if let Some(rw_idx) = dest_apt_mut.find_available_runway() {
                            dest_apt_mut.reserve_runway(rw_idx, vehicle_id);
                            let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                            c.assigned_runway = Some(rw_idx as u8);
                            c.target_speed_kmh = c.def.max_speed_kmh / 3;
                            c.flight_state = transport_types::AircraftFlightState::DescentApproach {
                                target_runway: rw_idx as u8,
                            };
                        } else {
                            let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                            c.altitude_z = 32;
                            c.flight_state = transport_types::AircraftFlightState::HoldingPattern {
                                altitude: 32,
                                orbits: 1,
                            };
                        }
                    }
                } else {
                    let next = step_towards(vehicle_pos, dest_apt.top_left, &self.world.map);
                    if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                        v.position = next;
                    }
                }
            }
            transport_types::AircraftFlightState::HoldingPattern { altitude: _, orbits } => {
                let dest_apt_mut = self.world.airports.get_mut(&dest_apt.id).unwrap();
                if let Some(rw_idx) = dest_apt_mut.find_available_runway() {
                    dest_apt_mut.reserve_runway(rw_idx, vehicle_id);
                    let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                    c.assigned_runway = Some(rw_idx as u8);
                    c.target_speed_kmh = c.def.max_speed_kmh / 3;
                    c.flight_state = transport_types::AircraftFlightState::DescentApproach {
                        target_runway: rw_idx as u8,
                    };
                } else {
                    let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                    c.flight_state = transport_types::AircraftFlightState::HoldingPattern {
                        altitude: 32,
                        orbits: orbits.saturating_add(1),
                    };
                }
            }
            transport_types::AircraftFlightState::DescentApproach { target_runway } => {
                let target_pos = if is_vtol {
                    dest_apt.gate_tile(0).unwrap_or(dest_apt.top_left)
                } else {
                    dest_apt.runway_threshold(target_runway as usize).unwrap_or(dest_apt.top_left)
                };

                let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                c.step_speed(0.033);
                c.altitude_z = c.altitude_z.saturating_sub(8);
                let next = step_towards(vehicle_pos, target_pos, &self.world.map);
                if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                    v.position = next;
                }

                if next == target_pos && c.altitude_z == 0 {
                    if is_vtol {
                        let dest_apt_mut = self.world.airports.get_mut(&dest_apt.id).unwrap();
                        dest_apt_mut.reserve_gate(0, vehicle_id);
                        let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                        c.assigned_gate = Some(0);
                        c.flight_state = transport_types::AircraftFlightState::ParkedAtGate { gate_idx: 0 };
                        c.speed_kmh = 0;
                        c.target_speed_kmh = 0;
                        if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                            v.current_order = Some(OrderIndex(((current_idx + 1) % orders_len) as u16));
                            v.state = VehicleState::Loading;
                        }
                    } else {
                        let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                        c.flight_state = transport_types::AircraftFlightState::Touchdown { runway_idx: target_runway };
                        c.target_speed_kmh = 30;
                    }
                }
            }
            transport_types::AircraftFlightState::Touchdown { runway_idx } => {
                let end_pos = dest_apt.runway_end(runway_idx as usize).unwrap_or(dest_apt.top_left);
                let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                c.step_speed(0.033);
                if vehicle_pos == end_pos {
                    let dest_apt_mut = self.world.airports.get_mut(&dest_apt.id).unwrap();
                    dest_apt_mut.release_runway(runway_idx as usize, vehicle_id);
                    let gate_opt = dest_apt_mut.find_available_gate();
                    let gate_idx = gate_opt.unwrap_or(0);
                    dest_apt_mut.reserve_gate(gate_idx, vehicle_id);

                    let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                    c.assigned_runway = None;
                    c.assigned_gate = Some(gate_idx as u8);
                    c.flight_state = transport_types::AircraftFlightState::TaxiingToGate {
                        target_gate: gate_idx as u8,
                    };
                    c.target_speed_kmh = 30;
                } else {
                    let next = step_towards(vehicle_pos, end_pos, &self.world.map);
                    if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                        v.position = next;
                    }
                }
            }
            transport_types::AircraftFlightState::TaxiingToGate { target_gate } => {
                let target_gate_tile = dest_apt.gate_tile(target_gate as usize).unwrap_or(dest_apt.top_left);
                if vehicle_pos == target_gate_tile {
                    let c = self.world.aircraft.get_mut(&vehicle_id).unwrap();
                    c.flight_state = transport_types::AircraftFlightState::ParkedAtGate {
                        gate_idx: target_gate,
                    };
                    c.speed_kmh = 0;
                    c.target_speed_kmh = 0;
                    if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                        v.current_order = Some(OrderIndex(((current_idx + 1) % orders_len) as u16));
                        v.state = VehicleState::Loading;
                    }
                } else {
                    let next = step_towards(vehicle_pos, target_gate_tile, &self.world.map);
                    if let Some(v) = self.world.vehicles.get_mut(&vehicle_id) {
                        v.position = next;
                    }
                }
            }
            transport_types::AircraftFlightState::InHangar => {}
        }
    }

    /// Advance vehicle order progression deterministically without arbitrary thresholds.
    pub fn advance_vehicle_orders(&mut self, vehicle_id: VehicleID) {
        let is_aircraft = self
            .world
            .vehicles
            .get(&vehicle_id)
            .map(|v| v.kind == transport_types::enum_::VehicleKind::Aircraft)
            .unwrap_or(false);
        if is_aircraft {
            self.advance_aircraft_flight(vehicle_id);
            return;
        }

        let vehicle = match self.world.vehicles.get_mut(&vehicle_id) {
            Some(v) => v,
            None => return,
        };

        let orders = match self.world.order_lists.get(&vehicle.orders) {
            Some(list) if !list.is_empty() => list,
            _ => {
                // Empty schedule or invalid list reference: vehicle stays safely idle
                vehicle.current_order = None;
                vehicle.state = VehicleState::Idle;
                return;
            }
        };

        let current_idx = match vehicle.current_order {
            Some(idx) if (idx.0 as usize) < orders.len() => idx.0 as usize,
            _ => {
                // Initialize to the first order
                vehicle.current_order = Some(OrderIndex(0));
                vehicle.state = VehicleState::Idle;
                0
            }
        };

        match &orders[current_idx] {
            OrderType::WaitTime(ticks) => {
                match vehicle.state {
                    VehicleState::Waiting(rem) => {
                        if rem <= 1 {
                            // Waiting completed -> advance to next order (with wrap-around)
                            let next_idx = (current_idx + 1) % orders.len();
                            vehicle.current_order = Some(OrderIndex(next_idx as u16));
                            vehicle.state = VehicleState::Idle;
                        } else {
                            vehicle.state = VehicleState::Waiting(rem - 1);
                        }
                    }
                    _ => {
                        if *ticks <= 1 {
                            // Completed immediately on this tick
                            let next_idx = (current_idx + 1) % orders.len();
                            vehicle.current_order = Some(OrderIndex(next_idx as u16));
                            vehicle.state = VehicleState::Idle;
                        } else {
                            vehicle.state = VehicleState::Waiting(*ticks - 1);
                        }
                    }
                }
            }
            OrderType::GoToStation { station_id, .. } => {
                let station_opt = self.world.stations.get(station_id);
                let (is_at_station, target_tile) = match station_opt {
                    Some(s) => (
                        s.tiles.contains(&vehicle.position),
                        s.tiles.first().copied(),
                    ),
                    None => {
                        // Destination station deleted/invalid: gracefully advance order to avoid permanent vehicle freeze
                        let next_idx = (current_idx + 1) % orders.len();
                        vehicle.current_order = Some(OrderIndex(next_idx as u16));
                        vehicle.state = VehicleState::Idle;
                        return;
                    }
                };

                if is_at_station {
                    let next_idx = (current_idx + 1) % orders.len();
                    vehicle.current_order = Some(OrderIndex(next_idx as u16));
                    vehicle.state = VehicleState::Loading;
                } else if let Some(target) = target_tile {
                    vehicle.state = VehicleState::Traveling;
                    let prev_pos = vehicle.position;
                    let next_pos = step_vehicle_towards(vehicle.kind, vehicle.position, target, &self.world.map);
                    vehicle.position = next_pos;
                    if let Some(consist) = self.world.train_consists.get_mut(&vehicle_id) {
                        let mut p_pos = prev_pos;
                        let mut p_track = consist.current_track;
                        for wagon in &mut consist.wagons {
                            let temp_pos = wagon.position;
                            let temp_track = wagon.track;
                            wagon.position = p_pos;
                            wagon.track = p_track;
                            p_pos = temp_pos;
                            p_track = temp_track;
                        }
                    }
                    if let Some(consist) = self.world.road_vehicles.get_mut(&vehicle_id) {
                        let cargo_amount: u32 = vehicle.cargo.iter().map(|(_, a)| a.0).sum();
                        consist.target_speed_kmh = consist.def.max_speed_kmh;
                        consist.step_speed(cargo_amount, 0.033, 0);
                    }
                    let arrived = self
                        .world
                        .stations
                        .get(station_id)
                        .map(|s| s.tiles.contains(&vehicle.position))
                        .unwrap_or(false);
                    if arrived {
                        let next_idx = (current_idx + 1) % orders.len();
                        vehicle.current_order = Some(OrderIndex(next_idx as u16));
                        vehicle.state = VehicleState::Loading;
                        if let Some(consist) = self.world.road_vehicles.get_mut(&vehicle_id) {
                            consist.target_speed_kmh = 0;
                            consist.speed_kmh = 0;
                        }
                    }
                }
            }
            OrderType::GoToTile { x, y } => {
                let target = TileIndex::new(*x as u16, *y as u16);
                if vehicle.position == target {
                    let next_idx = (current_idx + 1) % orders.len();
                    vehicle.current_order = Some(OrderIndex(next_idx as u16));
                    vehicle.state = VehicleState::Idle;
                    if let Some(consist) = self.world.road_vehicles.get_mut(&vehicle_id) {
                        consist.target_speed_kmh = 0;
                        consist.speed_kmh = 0;
                    }
                } else {
                    vehicle.state = VehicleState::Traveling;
                    let prev_pos = vehicle.position;
                    let next_pos = step_vehicle_towards(vehicle.kind, vehicle.position, target, &self.world.map);
                    vehicle.position = next_pos;
                    if let Some(consist) = self.world.train_consists.get_mut(&vehicle_id) {
                        let mut p_pos = prev_pos;
                        let mut p_track = consist.current_track;
                        for wagon in &mut consist.wagons {
                            let temp_pos = wagon.position;
                            let temp_track = wagon.track;
                            wagon.position = p_pos;
                            wagon.track = p_track;
                            p_pos = temp_pos;
                            p_track = temp_track;
                        }
                    }
                    if let Some(consist) = self.world.road_vehicles.get_mut(&vehicle_id) {
                        let cargo_amount: u32 = vehicle.cargo.iter().map(|(_, a)| a.0).sum();
                        consist.target_speed_kmh = consist.def.max_speed_kmh;
                        consist.step_speed(cargo_amount, 0.033, 0);
                    }
                    if vehicle.position == target {
                        let next_idx = (current_idx + 1) % orders.len();
                        vehicle.current_order = Some(OrderIndex(next_idx as u16));
                        vehicle.state = VehicleState::Idle;
                        if let Some(consist) = self.world.road_vehicles.get_mut(&vehicle_id) {
                            consist.target_speed_kmh = 0;
                            consist.speed_kmh = 0;
                        }
                    }
                }
            }
            OrderType::NoOrder => {
                vehicle.current_order = None;
                vehicle.state = VehicleState::Idle;
            }
            _ => {
                // Remaining order types
            }
        }
    }

    /// Handle cargo loading/unloading between vehicles and stations (deterministic order, zero-alloc)
    fn handle_cargo_transfer(&mut self) -> Result<(), String> {
        for i in 0..self.vehicle_order_buffer.len() {
            let vehicle_id = self.vehicle_order_buffer[i];
            let (is_loading, pos, company_id) = match self.world.vehicles.get(&vehicle_id) {
                Some(v) => (v.state == VehicleState::Loading, v.position, v.company_id),
                None => continue,
            };
            if !is_loading {
                continue;
            }

            let station_id = match self.world.get_station_at_tile(&pos) {
                Some(s) => s.id,
                None => continue,
            };

            // 1. Unload any cargo on the vehicle. `cargo` stays authoritative
            // for what is actually delivered (revenue, station goods): some
            // call sites set it directly without a matching packet (tests
            // that pre-seed a vehicle's hold, older command handlers), so
            // trusting `packets` alone here would silently drop cargo nobody
            // ever packet-tracked. `packets` is drained in the same pass and
            // its real per-packet provenance (source station, load tick)
            // drives the revenue calculation below.
            let mut unloaded = Vec::new();
            let mut drained_packets = Vec::new();
            if let Some(vehicle) = self.world.vehicles.get_mut(&vehicle_id) {
                for (cargo_type, amount) in vehicle.cargo.drain(..) {
                    if amount.0 > 0 {
                        unloaded.push((cargo_type, amount));
                    }
                }
                drained_packets = vehicle.packets.drain();
            }
            for (cargo_type, amount) in unloaded {
                if let Some(station) = self.world.stations.get_mut(&station_id) {
                    if let Some(g) = station
                        .goods
                        .iter_mut()
                        .find(|g| g.cargo_type == cargo_type)
                    {
                        g.delivered_since_last_visit.0 += amount.0;
                    } else {
                        let mut g = GoodsEntry::new(cargo_type);
                        g.delivered_since_last_visit = amount;
                        station.goods.push(g);
                    }
                }

                // Deliver cargo to covered industries accepting it
                if let Some(station) = self.world.stations.get(&station_id) {
                    let covered_industries = self.world.industries_covered_by_station(station);
                    for iid in covered_industries {
                        if let Some(ind) = self.world.industries.get_mut(&iid) {
                            if ind.accepts_cargo(cargo_type) {
                                ind.receive_cargo(cargo_type, amount);
                            }
                        }
                    }

                    // If delivered to a station covering a town and cargo is GOODS, boost town freight
                    if cargo_type == CargoType::GOODS {
                        let covered_towns = self.world.towns_covered_by_station(station);
                        for tid in covered_towns {
                            if let Some(town) = self.world.towns.get_mut(&tid) {
                                town.goods_delivered_this_month = town
                                    .goods_delivered_this_month
                                    .saturating_add(amount.0);
                            }
                        }
                    }
                }

                // Revenue depends on how far this cargo came and how long it
                // took: computed per packet from the vehicle's real
                // provenance, with a floor-rate fallback for any units that
                // arrived without a matching packet. Uses the same rule as
                // `LogisticsDriver` so an identical delivery always pays an
                // identical amount.
                let revenue = crate::revenue::cargo_delivery_revenue(
                    &drained_packets,
                    cargo_type,
                    amount,
                    pos,
                    self.world.tick,
                    &self.world.stations,
                    &self.world.cargo_types,
                );
                if let Some(company) = self.world.companies.get_mut(&company_id) {
                    company.money = company.money.saturating_add(revenue);
                }
            }

            // 2. Load available cargo from station into vehicle (up to capacity)
            let capacity = 50u32;
            let current_load: u32 = self
                .world
                .vehicles
                .get(&vehicle_id)
                .map(|v| v.cargo.iter().map(|(_, a)| a.0).sum())
                .unwrap_or(0);
            let available_cap = capacity.saturating_sub(current_load);
            if available_cap > 0 {
                // Find (at most) one goods entry to draw from, updating the
                // station's waiting amount here while `station` is borrowed.
                // The packet allocation and vehicle mutation happen
                // afterwards so we never hold a borrow of `self.world.stations`
                // at the same time as a call that needs the whole `self.world`
                // (`next_cargo_packet_id`) or a borrow of `self.world.vehicles`.
                let transferred = self
                    .world
                    .stations
                    .get_mut(&station_id)
                    .and_then(|station| {
                        station.goods.iter_mut().find_map(|goods| {
                            if goods.amount.0 > 0 {
                                let transfer = std::cmp::min(goods.amount.0, available_cap);
                                goods.amount.0 -= transfer;
                                Some((goods.cargo_type, transfer))
                            } else {
                                None
                            }
                        })
                    });

                if let Some((cargo_type, transfer)) = transferred {
                    let packet_id = self.world.next_cargo_packet_id();
                    let tick = self.world.tick;
                    if let Some(vehicle) = self.world.vehicles.get_mut(&vehicle_id) {
                        vehicle
                            .packets
                            .push(transport_world::cargo_packet::CargoPacket::new(
                                packet_id, cargo_type, transfer, station_id, tick,
                            ));
                        if let Some(e) = vehicle.cargo.iter_mut().find(|(c, _)| *c == cargo_type) {
                            e.1 .0 += transfer;
                        } else {
                            vehicle.cargo.push((cargo_type, CargoAmount(transfer)));
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Process person boarding/alighting from vehicles
    fn process_person_transport(&mut self) -> Result<(), String> {
        // For each person aboard a vehicle, check their journey progress
        // TODO: Implement person transport logic
        Ok(())
    }

    /// Process monthly industry production, station catchment distribution,
    /// secondary raw material conversion, and town growth pulses.
    pub fn process_monthly_industry_cycle(&mut self) {
        // Deterministic industry iteration order
        let mut ind_ids: Vec<IndustryID> = self.world.industries.keys().copied().collect();
        ind_ids.sort_unstable();

        for iid in ind_ids {
            let covering_stations = match self.world.industries.get(&iid) {
                Some(ind) => self.world.stations_covering_industry(ind),
                None => continue,
            };
            let generated = match self.world.industries.get_mut(&iid) {
                Some(ind) => ind.process_cycle(),
                None => continue,
            };

            let mut total_transported = 0u32;

            if !covering_stations.is_empty() && !generated.is_empty() {
                // Distribute generated cargo among covering stations according to station rating
                for (cargo_type, amount) in generated {
                    if amount.0 == 0 {
                        continue;
                    }
                    let share_per_station = amount.0 / covering_stations.len() as u32;
                    let remainder = amount.0 % covering_stations.len() as u32;

                    for (idx, &sid) in covering_stations.iter().enumerate() {
                        let station_share = if idx == 0 {
                            share_per_station + remainder
                        } else {
                            share_per_station
                        };

                        if station_share > 0 {
                            if let Some(station) = self.world.stations.get_mut(&sid) {
                                let rating = station
                                    .get_goods(cargo_type)
                                    .map(|g| g.rating)
                                    .unwrap_or(130);
                                let captured = ((station_share as u64 * rating as u64) / 255) as u32;
                                if captured > 0 {
                                    station.add_waiting_cargo(cargo_type, CargoAmount(captured));
                                    total_transported = total_transported.saturating_add(captured);
                                }
                            }
                        }
                    }
                }
            }

            // Update production rate fluctuation based on transported volume
            if let Some(ind) = self.world.industries.get_mut(&iid) {
                ind.update_production_fluctuation(total_transported.min(u16::MAX as u32) as u16);
            }
        }

        // Evaluate town monthly growth pulses
        let mut town_ids: Vec<TownID> = self.world.towns.keys().copied().collect();
        town_ids.sort_unstable();

        let mut next_building_id = BuildingID(
            self.world.buildings.keys().map(|b| b.0).max().unwrap_or(0) + 1,
        );

        for tid in &town_ids {
            let mut town = match self.world.towns.remove(tid) {
                Some(t) => t,
                None => continue,
            };

            if let Some(new_building) = town.evaluate_growth(
                &mut self.world.map,
                next_building_id,
                &self.world.buildings,
            ) {
                self.world.buildings.insert(next_building_id, new_building);
                next_building_id = BuildingID(next_building_id.0 + 1);
            }

            self.world.towns.insert(*tid, town);
        }

        // Generate passenger demand from towns to stations within catchment
        for tid in &town_ids {
            if let Some(town) = self.world.towns.get(tid) {
                let mut covering_stations = Vec::new();
                for (&sid, station) in &self.world.stations {
                    for s_tile in &station.tiles {
                        let dx = (s_tile.x as i32 - town.center.x as i32).abs();
                        let dy = (s_tile.y as i32 - town.center.y as i32).abs();
                        if dx <= 4 && dy <= 4 {
                            covering_stations.push(sid);
                            break;
                        }
                    }
                }
                if !covering_stations.is_empty() {
                    let pass_amount = (town.census_population / 8).max(15);
                    let share = pass_amount / covering_stations.len() as u32;
                    if share > 0 {
                        for sid in covering_stations {
                            if let Some(station) = self.world.stations.get_mut(&sid) {
                                station.add_waiting_cargo(CargoType::PASSENGERS, CargoAmount(share));
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Discrete step towards target coordinate taking vehicle mode into account (roads for road vehicles)
pub fn step_vehicle_towards(
    kind: transport_types::enum_::VehicleKind,
    from: TileIndex,
    to: TileIndex,
    map: &Map,
) -> TileIndex {
    if kind == transport_types::enum_::VehicleKind::RoadVehicle {
        if let Some(info) = map.get_road_info(from) {
            if !info.road_bits.is_empty() {
                let solver = crate::solvers::road_path::RoadPathSolver::default();
                if let crate::solvers::road_path::RoadPathResult::Found(path) =
                    solver.find_path(map, from, to)
                {
                    if path.len() >= 2 {
                        return path[1];
                    }
                }
            }
        }
    }
    step_towards(from, to, map)
}

/// Discrete single-tile step towards target coordinate within map bounds
pub fn step_towards(from: TileIndex, to: TileIndex, map: &Map) -> TileIndex {
    let dx = (to.x as i32) - (from.x as i32);
    let dy = (to.y as i32) - (from.y as i32);
    if dx != 0 {
        let next_x = if dx > 0 { from.x + 1 } else { from.x - 1 };
        let cand = TileIndex::new(next_x, from.y);
        if map.size().is_valid_index(cand) {
            return cand;
        }
    }
    if dy != 0 {
        let next_y = if dy > 0 { from.y + 1 } else { from.y - 1 };
        let cand = TileIndex::new(from.x, next_y);
        if map.size().is_valid_index(cand) {
            return cand;
        }
    }
    from
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_failed_command_leaves_world_unmutated() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        let failed_cmd = Command::BuildStation {
            company_id: CompanyID(99), // non-existent company
            name: "Test Dock".to_string(),
            tiles: vec![TileIndex::new(0, 0)],
        };

        // Immediate path
        let result = sim.process_command(failed_cmd.clone());
        assert_eq!(
            result,
            CommandResult::Failure(CommandFailure::CompanyNotFound(CompanyID(99)))
        );
        assert_eq!(sim.world.companies.len(), 0);
        assert_eq!(sim.world.stations.len(), 0);

        // Queued path
        let sub_id = sim
            .enqueue_command(failed_cmd, "test".to_string(), 1)
            .unwrap();
        sim.tick();

        let outcomes: Vec<_> = sim.drain_outcomes().collect();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0].0, sub_id);
        assert_eq!(
            outcomes[0].1.result,
            CommandResult::Failure(CommandFailure::CompanyNotFound(CompanyID(99)))
        );
        assert_eq!(sim.world.companies.len(), 0);
        assert_eq!(sim.world.stations.len(), 0);
    }

    #[test]
    fn test_immediate_and_queued_equivalence() {
        let mut sim_imm = Simulator::new(MapSize::new(10, 10));
        let mut sim_queued = Simulator::new(MapSize::new(10, 10));

        let cmd = Command::CreateCompany {
            name: "Transport Co".to_string(),
            money: Money(50000),
            color: 0x00FF00,
        };

        let imm_res = sim_imm.process_command(cmd.clone());
        let sub_id = sim_queued
            .enqueue_command(cmd, "test".to_string(), 5)
            .unwrap();
        sim_queued.tick();

        let outcomes: Vec<_> = sim_queued.drain_outcomes().collect();
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0].0, sub_id);
        assert_eq!(imm_res, outcomes[0].1.result);

        assert_eq!(sim_imm.world.companies.len(), 1);
        assert_eq!(sim_queued.world.companies.len(), 1);
        let id_imm = sim_imm.world.current_company_id;
        let id_queued = sim_queued.world.current_company_id;
        assert_eq!(id_imm, id_queued);
        assert_eq!(
            sim_imm.world.get_company(&id_imm),
            sim_queued.world.get_company(&id_queued)
        );
    }

    #[test]
    fn test_created_company_id_returned() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        let cmd = Command::CreateCompany {
            name: "First Co".to_string(),
            money: Money(10000),
            color: 0xFF0000,
        };

        let res = sim.process_command(cmd);
        match res {
            CommandResult::Success(CommandSuccess::CompanyCreated(id)) => {
                assert_eq!(id, CompanyID(0));
                assert_eq!(sim.world.companies.get(&id).unwrap().name, "First Co");
            }
            other => panic!("Expected CompanyCreated, got {other:?}"),
        }
    }

    #[test]
    fn test_priority_and_fifo_order() {
        let mut sim = Simulator::new(MapSize::new(10, 10));

        // Submit low priority, high priority, and equal priority
        let id_low = sim
            .enqueue_command(
                Command::CreateCompany {
                    name: "Low".to_string(),
                    money: Money(1),
                    color: 1,
                },
                "test".to_string(),
                1,
            )
            .unwrap();

        let id_high = sim
            .enqueue_command(
                Command::CreateCompany {
                    name: "High".to_string(),
                    money: Money(2),
                    color: 2,
                },
                "test".to_string(),
                10,
            )
            .unwrap();

        let id_high_second = sim
            .enqueue_command(
                Command::CreateCompany {
                    name: "High2".to_string(),
                    money: Money(3),
                    color: 3,
                },
                "test".to_string(),
                10,
            )
            .unwrap();

        assert_eq!(sim.command_queue[0].submission_id, id_high);
        assert_eq!(sim.command_queue[1].submission_id, id_high_second);
        assert_eq!(sim.command_queue[2].submission_id, id_low);

        sim.tick();

        let mut outcomes: Vec<_> = sim.drain_outcomes().collect();
        outcomes.sort_by_key(|o| o.1.execution_order);

        assert_eq!(outcomes[0].0, id_high);
        assert_eq!(outcomes[0].1.execution_order, 0);

        assert_eq!(outcomes[1].0, id_high_second);
        assert_eq!(outcomes[1].1.execution_order, 1);

        assert_eq!(outcomes[2].0, id_low);
        assert_eq!(outcomes[2].1.execution_order, 2);
    }

    #[test]
    fn test_outcomes_drain_exactly_once() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        sim.enqueue_command(
            Command::CreateCompany {
                name: "DrainTest".to_string(),
                money: Money(100),
                color: 1,
            },
            "test".to_string(),
            1,
        )
        .unwrap();

        sim.tick();
        let first_drain: Vec<_> = sim.drain_outcomes().collect();
        assert_eq!(first_drain.len(), 1);

        let second_drain: Vec<_> = sim.drain_outcomes().collect();
        assert_eq!(second_drain.len(), 0);
    }

    #[test]
    fn test_company_id_exhaustion_handled() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        // Force world to near exhaustion
        let near_max_id = CompanyID(CompanyID::INVALID.0 - 1);
        sim.world.companies.insert(
            near_max_id,
            Company::new(near_max_id, "MaxCo".to_string(), Money(1), 1),
        );

        let res = sim.process_command(Command::CreateCompany {
            name: "OverflowCo".to_string(),
            money: Money(1),
            color: 2,
        });

        assert_eq!(
            res,
            CommandResult::Failure(CommandFailure::CompanyIdExhausted)
        );
        assert_eq!(sim.world.companies.len(), 1);
    }

    #[test]
    fn test_empty_order_list_stays_idle() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        let list_id = OrderListID(1);
        sim.world.order_lists.insert(list_id, Vec::new());

        let vehicle_id = VehicleID(1);
        let vehicle = Vehicle::new(
            vehicle_id,
            CompanyID(0),
            EngineID(0),
            transport_types::enum_::VehicleKind::Ship,
            TileIndex::new(0, 0),
            list_id,
        );
        sim.world.vehicles.insert(vehicle_id, vehicle);

        sim.tick();

        let v = sim.world.vehicles.get(&vehicle_id).unwrap();
        assert_eq!(v.current_order, None);
        assert_eq!(v.state, VehicleState::Idle);
    }

    #[test]
    fn test_wait_time_order_progression() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        let list_id = OrderListID(1);
        sim.world
            .order_lists
            .insert(list_id, vec![OrderType::WaitTime(3), OrderType::NoOrder]);

        let vehicle_id = VehicleID(1);
        let vehicle = Vehicle::new(
            vehicle_id,
            CompanyID(0),
            EngineID(0),
            transport_types::enum_::VehicleKind::Ship,
            TileIndex::new(0, 0),
            list_id,
        );
        sim.world.vehicles.insert(vehicle_id, vehicle);

        // Tick 1: enters wait state
        sim.tick();
        let v = sim.world.vehicles.get(&vehicle_id).unwrap();
        assert_eq!(v.current_order, Some(OrderIndex(0)));
        assert_eq!(v.state, VehicleState::Waiting(2));

        // Tick 2: continues wait
        sim.tick();
        let v = sim.world.vehicles.get(&vehicle_id).unwrap();
        assert_eq!(v.current_order, Some(OrderIndex(0)));
        assert_eq!(v.state, VehicleState::Waiting(1));

        // Tick 3: wait finishes -> advances to order 1 (NoOrder)
        sim.tick();
        let v = sim.world.vehicles.get(&vehicle_id).unwrap();
        assert_eq!(v.current_order, Some(OrderIndex(1)));

        // Tick 4: executes NoOrder -> becomes Idle with current_order None
        sim.tick();
        let v = sim.world.vehicles.get(&vehicle_id).unwrap();
        assert_eq!(v.current_order, None);
        assert_eq!(v.state, VehicleState::Idle);
    }

    #[test]
    fn test_orders_with_ids_above_999() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        // OrderListID well above legacy 999 threshold
        let list_id = OrderListID(5000);
        sim.world.order_lists.insert(
            list_id,
            vec![OrderType::WaitTime(1), OrderType::WaitTime(1)],
        );

        let vehicle_id = VehicleID(10000);
        let vehicle = Vehicle::new(
            vehicle_id,
            CompanyID(0),
            EngineID(0),
            transport_types::enum_::VehicleKind::Ship,
            TileIndex::new(0, 0),
            list_id,
        );
        sim.world.vehicles.insert(vehicle_id, vehicle);

        // Tick 1: completes 1-tick wait and transitions to order 1
        sim.tick();
        let v = sim.world.vehicles.get(&vehicle_id).unwrap();
        assert_eq!(v.current_order, Some(OrderIndex(1)));

        // Tick 2: completes second 1-tick wait and wraps to order 0
        sim.tick();
        let v = sim.world.vehicles.get(&vehicle_id).unwrap();
        assert_eq!(v.current_order, Some(OrderIndex(0)));
    }

    #[test]
    fn test_deterministic_vehicle_processing_order() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        let list_id = OrderListID(1);
        sim.world
            .order_lists
            .insert(list_id, vec![OrderType::WaitTime(10)]);

        // Insert in non-sorted order
        for id in [VehicleID(40), VehicleID(2), VehicleID(15), VehicleID(1)] {
            sim.world.vehicles.insert(
                id,
                Vehicle::new(
                    id,
                    CompanyID(0),
                    EngineID(0),
                    transport_types::enum_::VehicleKind::Ship,
                    TileIndex::new(0, 0),
                    list_id,
                ),
            );
        }

        sim.tick();
        // All vehicles must have been processed into Waiting(9)
        for id in [VehicleID(1), VehicleID(2), VehicleID(15), VehicleID(40)] {
            let v = sim.world.vehicles.get(&id).unwrap();
            assert_eq!(v.state, VehicleState::Waiting(9));
        }
    }

    #[test]
    fn test_end_to_end_ship_transport_slice() {
        let mut sim = Simulator::new(MapSize::new(10, 10));

        // 1. Create company with $20,000
        let comp_res = sim.process_command(Command::CreateCompany {
            name: "Harbor Express".to_string(),
            money: Money(20000),
            color: 0x0000FF,
        });
        let company_id = match comp_res {
            CommandResult::Success(CommandSuccess::CompanyCreated(id)) => id,
            _ => panic!("Expected company created"),
        };

        // 2. Build Dock A at (2, 2)
        let dock_a_res = sim.process_command(Command::BuildStation {
            company_id,
            name: "Port Alpha".to_string(),
            tiles: vec![TileIndex::new(2, 2)],
        });
        let dock_a_id = match dock_a_res {
            CommandResult::Success(CommandSuccess::StationBuilt(id)) => id,
            _ => panic!("Expected station built"),
        };

        // 3. Build Dock B at (6, 2)
        let dock_b_res = sim.process_command(Command::BuildStation {
            company_id,
            name: "Port Beta".to_string(),
            tiles: vec![TileIndex::new(6, 2)],
        });
        let dock_b_id = match dock_b_res {
            CommandResult::Success(CommandSuccess::StationBuilt(id)) => id,
            _ => panic!("Expected station built"),
        };

        // Station indexing: map and world must agree on station locations
        assert_eq!(
            sim.world.map.station_at(TileIndex::new(2, 2)),
            Some(dock_a_id)
        );
        assert_eq!(
            sim.world.map.station_at(TileIndex::new(6, 2)),
            Some(dock_b_id)
        );
        assert_eq!(
            sim.world
                .get_station_at_tile(&TileIndex::new(2, 2))
                .map(|s| s.id),
            Some(dock_a_id)
        );
        assert_eq!(
            sim.world
                .get_station_at_tile(&TileIndex::new(6, 2))
                .map(|s| s.id),
            Some(dock_b_id)
        );

        // Stock Dock A with 30 units of Grain (CargoType 1)
        let initial_cargo = 30u32;
        let station_a = sim.world.stations.get_mut(&dock_a_id).unwrap();
        if let Some(goods) = station_a
            .goods
            .iter_mut()
            .find(|g| g.cargo_type == CargoType(1))
        {
            goods.amount = CargoAmount(initial_cargo);
        } else {
            let mut g = GoodsEntry::new(CargoType(1));
            g.amount = CargoAmount(initial_cargo);
            station_a.goods.push(g);
        }

        // 4. Create OrderList: GoToStation(B), then GoToStation(A)
        let list_res = sim.process_command(Command::CreateOrderList {});
        let order_list_id = match list_res {
            CommandResult::Success(CommandSuccess::OrderListCreated(id)) => id,
            _ => panic!("Expected order list created"),
        };
        sim.process_command(Command::AddOrderToList {
            order_list_id,
            order: OrderType::GoToStation {
                station_id: dock_a_id,
                conditions: None,
            },
        });
        sim.process_command(Command::AddOrderToList {
            order_list_id,
            order: OrderType::GoToStation {
                station_id: dock_b_id,
                conditions: None,
            },
        });

        // 5. Purchase Ship at Dock A (2, 2)
        let balance_before_ship = sim.world.companies.get(&company_id).unwrap().money;
        let ship_res = sim.process_command(Command::PurchaseVehicle {
            company_id,
            engine_id: EngineID(1),
            kind: transport_types::enum_::VehicleKind::Ship,
            position: TileIndex::new(2, 2),
            order_list_id,
        });
        let vehicle_id = match ship_res {
            CommandResult::Success(CommandSuccess::VehiclePurchased(id)) => id,
            _ => panic!("Expected ship purchased"),
        };
        let balance_after_ship = sim.world.companies.get(&company_id).unwrap().money;
        assert_eq!(balance_before_ship.0 - balance_after_ship.0, 5000);

        // 6. First tick at Dock A: vehicle should transition to Loading and load the 30 units of grain
        sim.tick();
        let ship = sim.world.vehicles.get(&vehicle_id).unwrap();
        let ship_cargo: u32 = ship.cargo.iter().map(|(_, a)| a.0).sum();
        let dock_a_waiting = sim
            .world
            .stations
            .get(&dock_a_id)
            .unwrap()
            .goods
            .iter()
            .find(|g| g.cargo_type == CargoType(1))
            .unwrap()
            .amount
            .0;
        assert_eq!(ship_cargo, 30);
        assert_eq!(dock_a_waiting, 0);

        // Advance simulation until ship arrives at Dock B
        for _ in 0..10 {
            sim.tick();
            if sim.world.vehicles.get(&vehicle_id).unwrap().position == TileIndex::new(6, 2) {
                break;
            }
        }
        let ship_at_dest = sim.world.vehicles.get(&vehicle_id).unwrap();
        assert_eq!(ship_at_dest.position, TileIndex::new(6, 2));

        // Advance 1 more tick to process cargo delivery and unloading
        sim.tick();

        // 7. Verify delivery, company revenue, and cargo conservation
        let dock_b_delivered = sim
            .world
            .stations
            .get(&dock_b_id)
            .unwrap()
            .goods
            .iter()
            .find(|g| g.cargo_type == CargoType(1))
            .map(|g| g.delivered_since_last_visit.0)
            .unwrap_or(0);
        assert_eq!(
            dock_b_delivered, 30,
            "All 30 units must be delivered at Dock B"
        );

        // Company must receive real distance/time-based delivery revenue,
        // not the old flat `30 * 10 = $300` stub. The ship covered the 4
        // tiles between Dock A (2,2) and Dock B (6,2) in 4 ticks (loaded on
        // tick 0, delivered on tick 4; 1 tile per tick in this model), so
        // both distance and transit time are 4.
        let expected_revenue = transport_economy::delivery_revenue(
            30,
            4,
            4,
            transport_economy::CargoPaymentParams {
                payment_factor: 0,
                payment_factor_percentage: 0,
                penalty_factor: 0,
            },
        );
        let final_balance = sim.world.companies.get(&company_id).unwrap().money;
        assert_eq!(final_balance.0, balance_after_ship.0 + expected_revenue.0);

        // Cargo Conservation Invariant: total cargo units never created or destroyed
        let waiting_total: u32 = sim
            .world
            .stations
            .values()
            .flat_map(|s| &s.goods)
            .map(|g| g.amount.0)
            .sum();
        let on_vehicle_total: u32 = sim
            .world
            .vehicles
            .values()
            .flat_map(|v| &v.cargo)
            .map(|(_, a)| a.0)
            .sum();
        let delivered_total: u32 = sim
            .world
            .stations
            .values()
            .flat_map(|s| &s.goods)
            .map(|g| g.delivered_since_last_visit.0)
            .sum();
        assert_eq!(
            waiting_total + on_vehicle_total + delivered_total,
            initial_cargo
        );
    }

    #[test]
    fn test_station_tile_overlap_prevention() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        let company_res = sim.process_command(Command::CreateCompany {
            name: "Port Authority".to_string(),
            money: Money(10000),
            color: 0xFF0000,
        });
        let company_id = match company_res {
            CommandResult::Success(CommandSuccess::CompanyCreated(id)) => id,
            _ => panic!("Expected company created"),
        };

        // Build first station at (3, 3)
        let res1 = sim.process_command(Command::BuildStation {
            company_id,
            name: "First Dock".to_string(),
            tiles: vec![TileIndex::new(3, 3)],
        });
        assert!(res1.is_success());

        // Attempt to build second station overlapping (3, 3)
        let res2 = sim.process_command(Command::BuildStation {
            company_id,
            name: "Overlapping Dock".to_string(),
            tiles: vec![TileIndex::new(3, 3)],
        });
        assert_eq!(
            res2,
            CommandResult::Failure(CommandFailure::TileOccupied(TileIndex::new(3, 3)))
        );
        assert_eq!(sim.world.stations.len(), 1);
    }

    #[test]
    fn test_insufficient_funds_rejection() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        let company_res = sim.process_command(Command::CreateCompany {
            name: "Broke Shipping".to_string(),
            money: Money(500), // only $500 available
            color: 0x00FF00,
        });
        let company_id = match company_res {
            CommandResult::Success(CommandSuccess::CompanyCreated(id)) => id,
            _ => panic!("Expected company created"),
        };

        // Station costs $1000 per tile -> must fail with InsufficientFunds
        let res = sim.process_command(Command::BuildStation {
            company_id,
            name: "Expensive Dock".to_string(),
            tiles: vec![TileIndex::new(1, 1)],
        });
        assert_eq!(
            res,
            CommandResult::Failure(CommandFailure::InsufficientFunds {
                required: Money(1000),
                available: Money(500),
            })
        );
        assert_eq!(sim.world.stations.len(), 0);
        assert_eq!(
            sim.world.companies.get(&company_id).unwrap().money,
            Money(500)
        );
    }

    #[test]
    fn test_shared_order_list_multi_vehicle_sync() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        let list_id = match sim.process_command(Command::CreateOrderList {}) {
            CommandResult::Success(CommandSuccess::OrderListCreated(id)) => id,
            _ => panic!("Expected order list created"),
        };

        sim.process_command(Command::AddOrderToList {
            order_list_id: list_id,
            order: OrderType::WaitTime(5),
        });
        sim.process_command(Command::AddOrderToList {
            order_list_id: list_id,
            order: OrderType::WaitTime(10),
        });

        // Spawn two vehicles sharing list_id
        let v1 = Vehicle::new(VehicleID(1), CompanyID(0), EngineID(0), transport_types::enum_::VehicleKind::Ship, TileIndex::new(0, 0), list_id);
        let v2 = Vehicle::new(VehicleID(2), CompanyID(0), EngineID(0), transport_types::enum_::VehicleKind::Ship, TileIndex::new(1, 1), list_id);
        sim.world.vehicles.insert(VehicleID(1), v1);
        sim.world.vehicles.insert(VehicleID(2), v2);

        sim.tick();
        // Both vehicles execute Order 0 (WaitTime(5))
        assert_eq!(sim.world.vehicles.get(&VehicleID(1)).unwrap().current_order, Some(OrderIndex(0)));
        assert_eq!(sim.world.vehicles.get(&VehicleID(2)).unwrap().current_order, Some(OrderIndex(0)));

        // Delete order 0 -> both vehicles clamp to order 0 which is now WaitTime(10)
        let del_res = sim.process_command(Command::DeleteOrderFromList {
            order_list_id: list_id,
            order_index: OrderIndex(0),
        });
        assert_eq!(del_res, CommandResult::Success(CommandSuccess::OrderDeleted));

        assert_eq!(sim.world.order_lists.get(&list_id).unwrap().len(), 1);
        assert_eq!(sim.world.order_lists.get(&list_id).unwrap()[0], OrderType::WaitTime(10));
    }

    #[test]
    fn test_order_progression_when_station_deleted() {
        let mut sim = Simulator::new(MapSize::new(10, 10));
        let list_id = OrderListID(1);
        let station_id = StationID(99); // nonexistent/deleted station
        sim.world.order_lists.insert(list_id, vec![
            OrderType::GoToStation { station_id, conditions: None },
            OrderType::WaitTime(2),
        ]);

        let v = Vehicle::new(VehicleID(1), CompanyID(0), EngineID(0), transport_types::enum_::VehicleKind::Ship, TileIndex::new(0, 0), list_id);
        sim.world.vehicles.insert(VehicleID(1), v);

        // Tick 1: attempts to go to nonexistent station -> gracefully skips to next order (WaitTime(2))
        sim.tick();
        let veh = sim.world.vehicles.get(&VehicleID(1)).unwrap();
        assert_eq!(veh.current_order, Some(OrderIndex(1)));
        assert_eq!(veh.state, VehicleState::Idle);
    }
}

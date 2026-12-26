pub use crate::definitions::{GoodsEntry, Station};
use serde::{Deserialize, Serialize};
use transport_types::enum_::{VehicleKind, VehicleState};
use transport_types::unit::{CargoAmount, Money, Ticks};
use transport_types::{
    CargoType, CompanyID, EngineID, OrderIndex, OrderListID, TileIndex, VehicleID,
};

/// A transport company
#[derive(Debug, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Company {
    pub id: CompanyID,
    pub name: String,
    pub money: Money,
    pub color: u32, // RGB color
                    // TODO: more fields as needed
}

impl Company {
    pub fn new(id: CompanyID, name: String, money: Money, color: u32) -> Self {
        Self {
            id,
            name,
            money,
            color,
        }
    }
}

/// A vehicle in the simulation
#[derive(Debug, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Vehicle {
    pub id: VehicleID,
    pub company_id: CompanyID,
    pub engine_id: EngineID, // Reference to engine definition
    pub kind: VehicleKind,
    pub position: TileIndex, // Current tile position
    pub velocity: i16,       // In tiles per tick? Actually, we might need sub-tile position.
    // For simplicity, we'll use tile position and assume movement between tiles takes multiple ticks.
    // We'll need a more detailed position for movement within a tile.
    // Let's use a separate position within the tile for now.
    pub sub_tile_position: (i16, i16), // Offset within the tile (0..15 for each axis, assuming 16x16 sub-tiles)
    pub current_order: Option<OrderIndex>, // Index in the order list
    #[serde(default)]
    pub state: VehicleState, // Execution state of vehicle in order schedule
    pub cargo: Vec<(CargoType, CargoAmount)>, // Cargo carried
    /// Provenance for the cargo in `cargo`: which station each parcel came
    /// from and when it was loaded. Revenue needs both. Invariant: `packets`
    /// accounts for exactly the cargo in `cargo` (`packets.totals() ==
    /// cargo`, as multisets over cargo type). Every mutation site that
    /// changes `cargo` -- `Command::LoadCargo`/`Command::UnloadCargo`, the
    /// logistics driver's load/unload, and `Simulator::handle_cargo_transfer`
    /// -- maintains both together: loading pushes a matching packet,
    /// unloading removes the same amount of that cargo type from `packets`
    /// (oldest packet first). The one way to break the invariant is to
    /// construct a `Vehicle` or mutate `cargo` directly, bypassing every
    /// mutation site above (some test fixtures do this to seed a vehicle's
    /// hold); that is not a supported way to give a vehicle cargo.
    #[serde(default)]
    pub packets: crate::cargo_packet::CargoPacketQueue,
    pub orders: OrderListID,           // The order list this vehicle is following
    /// Speed and progress over the current tile.
    #[serde(default)]
    pub motion: crate::motion::Motion,
    #[serde(default)]
    pub next_waypoint: Option<TileIndex>, // Next navigation waypoint planned by solvers
    /// Tick at which this vehicle was purchased. Drives the running cost age
    /// surcharge and, from P2, depreciation.
    #[serde(default)]
    pub built_at: Ticks,
    /// Price paid for this vehicle at purchase time -- the ONE authoritative
    /// basis `SellVehicle` depreciates for resale, on both dispatch paths
    /// (`Simulator::process_command_unified` and
    /// `ApiSubsystemDriver::execute_command`). Recorded from the concrete
    /// engine/def actually instantiated for this vehicle (a `TrainEngineDef`,
    /// `RoadVehicleDef` or `AircraftDef`, or -- for `Ship`, which has no
    /// per-mode def -- the generic `world.engines` entry), NOT re-derived
    /// from `world.engines.get(engine_id)` at sale time: that table only
    /// ever held Ship and RoadVehicle entries, so a Train or Aircraft engine
    /// id (which numerically collides with an unrelated `world.engines`
    /// entry, or matches nothing at all) silently priced resale at
    /// `Money::ZERO`.
    ///
    /// `#[serde(default)]` for snapshots serialized before this field
    /// existed: those deserialize to `Money::ZERO`. Since nothing in this
    /// simulation is free to build (`transport_economy::costs
    /// ::construction_cost`'s invariant applies just as much to vehicles),
    /// `Money::ZERO` unambiguously means "this snapshot predates the fix";
    /// callers (`transport_sim::running_costs::vehicle_purchase_price`) fall
    /// back to the old `world.engines` lookup for exactly those vehicles,
    /// reproducing the pre-fix (Train/Aircraft-broken) numbers for
    /// pre-migration saves rather than fabricating a value.
    #[serde(default)]
    pub purchase_price: Money,
    /// Per-period running-cost basis for this vehicle: the concrete engine/
    /// def's declared `running_cost` at purchase time. Same rationale, same
    /// legacy-snapshot fallback (via
    /// `transport_sim::running_costs::vehicle_running_cost_basis`), and same
    /// "why not just re-look-up `world.engines`" reasoning as
    /// `purchase_price` above.
    #[serde(default)]
    pub running_cost_basis: Money,
}

impl Vehicle {
    pub fn new(
        id: VehicleID,
        company_id: CompanyID,
        engine_id: EngineID,
        kind: VehicleKind,
        position: TileIndex,
        orders: OrderListID,
    ) -> Self {
        Self {
            id,
            company_id,
            engine_id,
            kind,
            position,
            velocity: 0,
            motion: Default::default(),
            sub_tile_position: (0, 0),
            current_order: None,
            state: VehicleState::Idle,
            cargo: Vec::new(),
            packets: crate::cargo_packet::CargoPacketQueue::new(),
            orders,
            next_waypoint: None,
            built_at: Ticks::ZERO,
            // Callers that purchase a vehicle through a real command set
            // these explicitly right after construction (mirroring how
            // `built_at` is already set post-construction); `Money::ZERO`
            // here is the documented "unset" sentinel these two fields'
            // doc comments describe.
            purchase_price: Money::ZERO,
            running_cost_basis: Money::ZERO,
        }
    }
}

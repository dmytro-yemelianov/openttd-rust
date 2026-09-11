pub mod driver;
pub mod ingress;
pub mod ring;

pub use driver::ApiSubsystemDriver;
pub use ingress::{
    ClientCommand, CommandQueue, IngressError, OverflowPolicy, DEFAULT_MAX_QUEUE_CAPACITY,
    MAX_INGRESS_PER_TICK,
};
pub use ring::{EventRingBuffer, ReadResult, RingConsumer};

use serde::{Deserialize, Serialize};
use transport_types::{
    CargoAmount, CargoType, CompanyID, EngineID, Money, PersonID, RailType, SignalType, StationID,
    Ticks, TileIndex, Track, VehicleID,
};

/// Events that can be emitted by the simulation and subscribed to by projection pipelines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Event {
    /// A new company was founded
    CompanyCreated {
        company_id: CompanyID,
        name: String,
        money: Money,
        color: u32,
        tick: Ticks,
    },
    /// A new station was constructed
    StationBuilt {
        station_id: StationID,
        company_id: CompanyID,
        name: String,
        tiles: Vec<TileIndex>,
        tick: Ticks,
    },
    /// A vehicle was purchased
    VehiclePurchased {
        vehicle_id: VehicleID,
        company_id: CompanyID,
        engine_id: EngineID,
        position: TileIndex,
        tick: Ticks,
    },
    /// A vehicle has moved to a new tile
    VehicleMoved {
        vehicle_id: VehicleID,
        old_tile: TileIndex,
        new_tile: TileIndex,
        tick: Ticks,
    },
    /// Cargo has been loaded at a station
    CargoLoaded {
        vehicle_id: VehicleID,
        station_id: StationID,
        cargo_type: CargoType,
        amount: CargoAmount,
        tick: Ticks,
    },
    /// Cargo has been unloaded at a station
    CargoUnloaded {
        vehicle_id: VehicleID,
        station_id: StationID,
        cargo_type: CargoType,
        amount: CargoAmount,
        tick: Ticks,
    },
    /// A person has created a boarding request
    BoardingRequestCreated {
        request_id: u64,
        person_id: PersonID,
        vehicle_id: VehicleID,
        station_id: StationID,
        tick: Ticks,
    },
    /// A boarding request has been approved
    BoardingRequestApproved {
        request_id: u64,
        evidence_id: u64,
        tick: Ticks,
    },
    /// A boarding request has been denied
    BoardingRequestDenied { request_id: u64, tick: Ticks },
    /// A person has boarded a vehicle
    PersonBoarded {
        person_id: PersonID,
        vehicle_id: VehicleID,
        tick: Ticks,
    },
    /// A person has alighted from a vehicle
    PersonAlighted {
        person_id: PersonID,
        vehicle_id: VehicleID,
        tick: Ticks,
    },
    /// Rail track was built
    RailBuilt {
        company_id: CompanyID,
        tile: TileIndex,
        track: Track,
        rail_type: RailType,
        tick: Ticks,
    },
    /// Rail track was removed
    RailRemoved {
        company_id: CompanyID,
        tile: TileIndex,
        track: Track,
        tick: Ticks,
    },
    /// Signal was built or modified
    SignalBuilt {
        company_id: CompanyID,
        tile: TileIndex,
        signal: SignalType,
        one_way: bool,
        tick: Ticks,
    },
}

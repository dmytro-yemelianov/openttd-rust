use serde::{Deserialize, Serialize};
use super::event::KernelEvent;
use crate::Command;
use transport_types::enum_::VehicleState;
use transport_types::{
    CargoAmount, CargoPacketID, CargoType, CompanyID, Money, OrderIndex, StationID, TileIndex,
    Track, VehicleID,
};
use transport_world::cargo_packet::CargoPacketQueue;
use transport_world::definitions::GoodsEntry;

/// Transactional intent submitted by a driver to be validated and committed during Phase::Commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum KernelIntent {
    /// Credit revenue to a company treasury
    CreditRevenue {
        company_id: CompanyID,
        amount: Money,
    },
    /// Deduct expense/cost from a company treasury
    DeductCost {
        company_id: CompanyID,
        amount: Money,
    },
    /// Update vehicle position to a target tile
    MoveVehicle {
        vehicle_id: VehicleID,
        to_tile: TileIndex,
    },
    /// Transfer cargo between a vehicle and a station
    TransferCargo {
        vehicle_id: VehicleID,
        station_id: StationID,
        cargo_type: CargoType,
        amount: CargoAmount,
        is_load: bool,
    },
    /// Emit an event on the egress event bus
    EmitEvent(KernelEvent),
    /// A client command that already succeeded during `Phase::Ingress`, staged
    /// so the journal records it. Committing it does nothing; replay runs it.
    CommandApplied(Box<Command>),
    /// Order progress a driver already wrote to a vehicle, staged for the
    /// journal. Committing it does nothing; replay writes the same values.
    VehicleProgressed(Box<VehicleProgress>),
    /// Cargo a driver already moved between a vehicle and a station, staged
    /// for the journal. Committing it does nothing; replay writes the values.
    CargoServiced(Box<CargoService>),
}

impl KernelIntent {
    /// Whether the change was made directly, before `Phase::Commit`, and the
    /// intent only records it.
    pub fn is_already_applied(&self) -> bool {
        matches!(
            self,
            Self::CommandApplied(_) | Self::VehicleProgressed(_) | Self::CargoServiced(_)
        )
    }
}

/// Everything about a vehicle that following its orders changes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VehicleProgress {
    pub vehicle_id: VehicleID,
    pub position: TileIndex,
    pub current_order: Option<OrderIndex>,
    pub state: VehicleState,
    pub next_waypoint: Option<TileIndex>,
    #[serde(default)]
    pub motion: transport_world::motion::Motion,
    /// Set for vehicles with a train consist
    pub train: Option<TrainProgress>,
}

/// Speed and wagon chain of a moving train.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainProgress {
    pub speed_kmh: u16,
    pub wagons: Vec<(TileIndex, Track)>,
}

/// What a vehicle and a station hold after the vehicle was serviced there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CargoService {
    pub vehicle_id: VehicleID,
    pub station_id: StationID,
    pub cargo: Vec<(CargoType, CargoAmount)>,
    pub packets: CargoPacketQueue,
    pub goods: Vec<GoodsEntry>,
    pub next_cargo_packet_id: CargoPacketID,
}

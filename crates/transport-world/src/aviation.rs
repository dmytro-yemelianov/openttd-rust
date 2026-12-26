use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use transport_types::aviation::{
    AircraftFlightState, AircraftType, AirportTileElement, AirportTileInfo, AirportType,
};
use transport_types::id::{AirportID, CompanyID, EngineID, StationID, VehicleID};
use transport_types::unit::Money;
use transport_types::TileIndex;

/// Layout map specifying relative positions of elements within an airport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AirportLayout {
    pub airport_type: AirportType,
    pub width: u16,
    pub height: u16,
    /// Elements mapped by (sub_x, sub_y)
    pub elements: HashMap<(u8, u8), (AirportTileElement, u8)>,
    pub runways: Vec<Vec<(u8, u8)>>,
    pub gates: Vec<(u8, u8)>,
    pub hangars: Vec<(u8, u8)>,
    pub helipads: Vec<(u8, u8)>,
}

impl AirportLayout {
    pub fn for_type(airport_type: AirportType) -> Self {
        let (width, height) = airport_type.dimensions();
        let mut elements = HashMap::new();
        let mut runways = Vec::new();
        let mut gates = Vec::new();
        let mut hangars = Vec::new();
        let mut helipads = Vec::new();

        match airport_type {
            AirportType::SmallAirfield => {
                // 4x3:
                // Row 0: Runway (0..4)
                let mut rw0 = Vec::new();
                for x in 0..4 {
                    elements.insert((x, 0), (AirportTileElement::Runway, 0));
                    rw0.push((x, 0));
                }
                runways.push(rw0);

                // Row 1: Taxiway (0..2), Hangar (3)
                for x in 0..3 {
                    elements.insert((x, 1), (AirportTileElement::Taxiway, 0));
                }
                elements.insert((3, 1), (AirportTileElement::Hangar, 0));
                hangars.push((3, 1));

                // Row 2: Gate 0 (0), Gate 1 (1), Terminal (2, 3)
                elements.insert((0, 2), (AirportTileElement::Gate, 0));
                gates.push((0, 2));
                elements.insert((1, 2), (AirportTileElement::Gate, 1));
                gates.push((1, 2));
                elements.insert((2, 2), (AirportTileElement::TerminalBuilding, 0));
                elements.insert((3, 2), (AirportTileElement::TerminalBuilding, 0));
            }
            AirportType::CityAirport => {
                // 6x6:
                // Row 0: Runway (0..6)
                let mut rw0 = Vec::new();
                for x in 0..6 {
                    elements.insert((x, 0), (AirportTileElement::Runway, 0));
                    rw0.push((x, 0));
                }
                runways.push(rw0);

                // Row 1: Taxiway (0..6)
                for x in 0..6 {
                    elements.insert((x, 1), (AirportTileElement::Taxiway, 0));
                }

                // Row 2: Gates at (0, 2), (2, 2), (4, 2), taxiway at (1, 2), (3, 2), (5, 2)
                elements.insert((0, 2), (AirportTileElement::Gate, 0));
                gates.push((0, 2));
                elements.insert((1, 2), (AirportTileElement::Taxiway, 0));
                elements.insert((2, 2), (AirportTileElement::Gate, 1));
                gates.push((2, 2));
                elements.insert((3, 2), (AirportTileElement::Taxiway, 0));
                elements.insert((4, 2), (AirportTileElement::Gate, 2));
                gates.push((4, 2));
                elements.insert((5, 2), (AirportTileElement::Taxiway, 0));

                // Row 3: Taxiway at 0..5, Hangar at (5, 3)
                for x in 0..5 {
                    elements.insert((x, 3), (AirportTileElement::Taxiway, 0));
                }
                elements.insert((5, 3), (AirportTileElement::Hangar, 0));
                hangars.push((5, 3));

                // Row 4 & 5: Terminal buildings
                for y in 4..6 {
                    for x in 0..6 {
                        elements.insert((x, y), (AirportTileElement::TerminalBuilding, 0));
                    }
                }
            }
            AirportType::MetropolitanAirport => {
                // 8x6:
                // Row 0: Runway 0 (takeoff) (0..8)
                let mut rw0 = Vec::new();
                for x in 0..8 {
                    elements.insert((x, 0), (AirportTileElement::Runway, 0));
                    rw0.push((x, 0));
                }
                runways.push(rw0);

                // Row 1: Taxiway (0..8)
                for x in 0..8 {
                    elements.insert((x, 1), (AirportTileElement::Taxiway, 0));
                }

                // Row 2: Gates (1, 2) [0], (3, 2) [1], Hangar (6, 2) [0], Taxiways & Terminals
                elements.insert((0, 2), (AirportTileElement::Taxiway, 0));
                elements.insert((1, 2), (AirportTileElement::Gate, 0));
                gates.push((1, 2));
                elements.insert((2, 2), (AirportTileElement::Taxiway, 0));
                elements.insert((3, 2), (AirportTileElement::Gate, 1));
                gates.push((3, 2));
                elements.insert((4, 2), (AirportTileElement::TerminalBuilding, 0));
                elements.insert((5, 2), (AirportTileElement::TerminalBuilding, 0));
                elements.insert((6, 2), (AirportTileElement::Hangar, 0));
                hangars.push((6, 2));
                elements.insert((7, 2), (AirportTileElement::Taxiway, 0));

                // Row 3: Gates (1, 3) [2], (3, 3) [3], Hangar (6, 3) [1]
                elements.insert((0, 3), (AirportTileElement::Taxiway, 0));
                elements.insert((1, 3), (AirportTileElement::Gate, 2));
                gates.push((1, 3));
                elements.insert((2, 3), (AirportTileElement::Taxiway, 0));
                elements.insert((3, 3), (AirportTileElement::Gate, 3));
                gates.push((3, 3));
                elements.insert((4, 3), (AirportTileElement::TerminalBuilding, 0));
                elements.insert((5, 3), (AirportTileElement::TerminalBuilding, 0));
                elements.insert((6, 3), (AirportTileElement::Hangar, 1));
                hangars.push((6, 3));
                elements.insert((7, 3), (AirportTileElement::Taxiway, 0));

                // Row 4: Taxiway (0..8)
                for x in 0..8 {
                    elements.insert((x, 4), (AirportTileElement::Taxiway, 0));
                }

                // Row 5: Runway 1 (landing) (0..8)
                let mut rw1 = Vec::new();
                for x in 0..8 {
                    elements.insert((x, 5), (AirportTileElement::Runway, 1));
                    rw1.push((x, 5));
                }
                runways.push(rw1);
            }
            AirportType::Heliport => {
                // 1x1: Helipad
                elements.insert((0, 0), (AirportTileElement::Helipad, 0));
                helipads.push((0, 0));
                gates.push((0, 0)); // Helipad doubles as gate stand
            }
        }

        Self {
            airport_type,
            width,
            height,
            elements,
            runways,
            gates,
            hangars,
            helipads,
        }
    }
}

/// A multi-tile airport facility in the simulation world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Airport {
    pub id: AirportID,
    pub station_id: StationID,
    pub company_id: Option<CompanyID>,
    pub airport_type: AirportType,
    pub top_left: TileIndex,
    pub width: u16,
    pub height: u16,
    pub tiles: Vec<TileIndex>,
    pub runway_tiles: Vec<Vec<TileIndex>>,
    pub gate_tiles: Vec<TileIndex>,
    pub hangar_tiles: Vec<TileIndex>,
    pub helipad_tiles: Vec<TileIndex>,
    pub runway_reserved: Vec<Option<VehicleID>>,
    pub gate_occupied: Vec<Option<VehicleID>>,
}

impl Airport {
    pub fn new(
        id: AirportID,
        station_id: StationID,
        company_id: Option<CompanyID>,
        airport_type: AirportType,
        top_left: TileIndex,
    ) -> Self {
        let layout = AirportLayout::for_type(airport_type);
        let mut tiles = Vec::with_capacity((layout.width * layout.height) as usize);

        for y in 0..layout.height {
            for x in 0..layout.width {
                tiles.push(TileIndex::new(top_left.x + x, top_left.y + y));
            }
        }

        let runway_tiles = layout
            .runways
            .iter()
            .map(|rw| {
                rw.iter()
                    .map(|(sx, sy)| TileIndex::new(top_left.x + *sx as u16, top_left.y + *sy as u16))
                    .collect()
            })
            .collect();

        let gate_tiles = layout
            .gates
            .iter()
            .map(|(sx, sy)| TileIndex::new(top_left.x + *sx as u16, top_left.y + *sy as u16))
            .collect();

        let hangar_tiles = layout
            .hangars
            .iter()
            .map(|(sx, sy)| TileIndex::new(top_left.x + *sx as u16, top_left.y + *sy as u16))
            .collect();

        let helipad_tiles = layout
            .helipads
            .iter()
            .map(|(sx, sy)| TileIndex::new(top_left.x + *sx as u16, top_left.y + *sy as u16))
            .collect();

        let num_runways = layout.runways.len();
        let num_gates = layout.gates.len();

        Self {
            id,
            station_id,
            company_id,
            airport_type,
            top_left,
            width: layout.width,
            height: layout.height,
            tiles,
            runway_tiles,
            gate_tiles,
            hangar_tiles,
            helipad_tiles,
            runway_reserved: vec![None; num_runways],
            gate_occupied: vec![None; num_gates],
        }
    }

    /// Retrieve the `AirportTileInfo` for a specific tile within this airport.
    pub fn tile_info_at(&self, tile: TileIndex) -> Option<AirportTileInfo> {
        if tile.x < self.top_left.x || tile.y < self.top_left.y {
            return None;
        }
        let sub_x = (tile.x - self.top_left.x) as u8;
        let sub_y = (tile.y - self.top_left.y) as u8;
        if sub_x >= self.width as u8 || sub_y >= self.height as u8 {
            return None;
        }

        let layout = AirportLayout::for_type(self.airport_type);
        let &(element, elem_idx) = layout.elements.get(&(sub_x, sub_y))?;

        Some(AirportTileInfo::new(
            self.airport_type,
            element,
            sub_x,
            sub_y,
            elem_idx,
            Some(self.station_id),
        ))
    }

    /// Check if a runway is currently reserved or occupied.
    pub fn is_runway_reserved(&self, runway_idx: usize) -> bool {
        self.runway_reserved
            .get(runway_idx)
            .copied()
            .flatten()
            .is_some()
    }

    /// Reserve a runway for takeoff or landing. Returns true if reservation succeeded.
    pub fn reserve_runway(&mut self, runway_idx: usize, vehicle_id: VehicleID) -> bool {
        if let Some(slot) = self.runway_reserved.get_mut(runway_idx) {
            if slot.is_none() {
                *slot = Some(vehicle_id);
                return true;
            } else if *slot == Some(vehicle_id) {
                return true;
            }
        }
        false
    }

    /// Release a runway reservation.
    pub fn release_runway(&mut self, runway_idx: usize, vehicle_id: VehicleID) {
        if let Some(slot) = self.runway_reserved.get_mut(runway_idx) {
            if *slot == Some(vehicle_id) {
                *slot = None;
            }
        }
    }

    /// Find first unoccupied runway index (if any).
    pub fn find_available_runway(&self) -> Option<usize> {
        self.runway_reserved.iter().position(|r| r.is_none())
    }

    /// Reserve a gate stand. Returns true if reservation succeeded.
    pub fn reserve_gate(&mut self, gate_idx: usize, vehicle_id: VehicleID) -> bool {
        if let Some(slot) = self.gate_occupied.get_mut(gate_idx) {
            if slot.is_none() {
                *slot = Some(vehicle_id);
                return true;
            } else if *slot == Some(vehicle_id) {
                return true;
            }
        }
        false
    }

    /// Release a gate stand.
    pub fn release_gate(&mut self, gate_idx: usize, vehicle_id: VehicleID) {
        if let Some(slot) = self.gate_occupied.get_mut(gate_idx) {
            if *slot == Some(vehicle_id) {
                *slot = None;
            }
        }
    }

    /// Find first unoccupied gate index (if any).
    pub fn find_available_gate(&self) -> Option<usize> {
        self.gate_occupied.iter().position(|g| g.is_none())
    }

    /// Get threshold (start) coordinate for a given runway.
    pub fn runway_threshold(&self, runway_idx: usize) -> Option<TileIndex> {
        self.runway_tiles.get(runway_idx).and_then(|rw| rw.first().copied())
    }

    /// Get rollout end coordinate for a given runway.
    pub fn runway_end(&self, runway_idx: usize) -> Option<TileIndex> {
        self.runway_tiles.get(runway_idx).and_then(|rw| rw.last().copied())
    }

    /// Get gate tile position.
    pub fn gate_tile(&self, gate_idx: usize) -> Option<TileIndex> {
        self.gate_tiles.get(gate_idx).copied()
    }
}

/// Engineering and operational specification of an aircraft model.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AircraftDef {
    pub engine_id: EngineID,
    pub name: String,
    pub aircraft_type: AircraftType,
    pub max_speed_kmh: u16,
    pub capacity: u32,
    pub cost: Money,
    pub running_cost: Money,
    pub min_runway_length: u16,
}

impl AircraftDef {
    pub fn default_propeller() -> Self {
        Self {
            engine_id: EngineID(10),
            name: "Ploddyphut 100 (Turboprop)".into(),
            aircraft_type: AircraftType::SmallPropeller,
            max_speed_kmh: 240,
            capacity: 20,
            cost: Money(22_000),
            running_cost: Money(320),
            min_runway_length: 4,
        }
    }

    pub fn default_jetliner() -> Self {
        Self {
            engine_id: EngineID(11),
            name: "Bakewell Luckett LB-8 (Jetliner)".into(),
            aircraft_type: AircraftType::PassengerJetliner,
            max_speed_kmh: 780,
            capacity: 120,
            cost: Money(180_000),
            running_cost: Money(1_850),
            min_runway_length: 6,
        }
    }

    pub fn default_helicopter() -> Self {
        Self {
            engine_id: EngineID(12),
            name: "JH-70 (Helicopter)".into(),
            aircraft_type: AircraftType::Helicopter,
            max_speed_kmh: 210,
            capacity: 16,
            cost: Money(35_000),
            running_cost: Money(480),
            min_runway_length: 0,
        }
    }
}

/// Dynamic simulation state of an active aircraft in the fleet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AircraftConsist {
    pub vehicle_id: VehicleID,
    pub def: AircraftDef,
    pub flight_state: AircraftFlightState,
    pub altitude_z: u8,
    pub speed_kmh: u16,
    pub target_speed_kmh: u16,
    pub origin_airport: Option<AirportID>,
    pub destination_airport: Option<AirportID>,
    pub assigned_runway: Option<u8>,
    pub assigned_gate: Option<u8>,
    pub sub_tile: (i16, i16),
}

impl AircraftConsist {
    pub fn new(vehicle_id: VehicleID, def: AircraftDef) -> Self {
        Self {
            vehicle_id,
            def,
            flight_state: AircraftFlightState::ParkedAtGate { gate_idx: 0 },
            altitude_z: 0,
            speed_kmh: 0,
            target_speed_kmh: 0,
            origin_airport: None,
            destination_airport: None,
            assigned_runway: None,
            assigned_gate: Some(0),
            sub_tile: (8, 8),
        }
    }

    /// Step aircraft speed towards target speed.
    pub fn step_speed(&mut self, dt_seconds: f32) {
        if self.speed_kmh < self.target_speed_kmh {
            let accel = 25.0 * dt_seconds; // Fast aeronautical acceleration
            let new_speed = (self.speed_kmh as f32 + accel)
                .min(self.target_speed_kmh as f32)
                .min(self.def.max_speed_kmh as f32);
            self.speed_kmh = new_speed as u16;
        } else if self.speed_kmh > self.target_speed_kmh {
            let decel = 35.0 * dt_seconds; // Wheel brakes / aerodynamic drag
            let new_speed = (self.speed_kmh as f32 - decel)
                .max(self.target_speed_kmh as f32)
                .max(0.0);
            self.speed_kmh = new_speed as u16;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_airport_layout_small() {
        let airport = Airport::new(
            AirportID(1),
            StationID(10),
            Some(CompanyID(0)),
            AirportType::SmallAirfield,
            TileIndex::new(5, 5),
        );

        assert_eq!(airport.width, 4);
        assert_eq!(airport.height, 3);
        assert_eq!(airport.tiles.len(), 12);
        assert_eq!(airport.runway_tiles.len(), 1);
        assert_eq!(airport.runway_tiles[0].len(), 4);
        assert_eq!(airport.gate_tiles.len(), 2);
        assert_eq!(airport.hangar_tiles.len(), 1);

        let info = airport.tile_info_at(TileIndex::new(5, 5)).unwrap();
        assert_eq!(info.element, AirportTileElement::Runway);
        assert_eq!(info.station_id, Some(StationID(10)));
    }

    #[test]
    fn test_airport_runway_reservation() {
        let mut airport = Airport::new(
            AirportID(2),
            StationID(20),
            Some(CompanyID(0)),
            AirportType::CityAirport,
            TileIndex::new(10, 10),
        );

        assert_eq!(airport.find_available_runway(), Some(0));
        assert!(airport.reserve_runway(0, VehicleID(100)));
        assert!(!airport.reserve_runway(0, VehicleID(101))); // Blocked!
        assert_eq!(airport.find_available_runway(), None);

        airport.release_runway(0, VehicleID(100));
        assert_eq!(airport.find_available_runway(), Some(0));
    }
}

use serde::{Deserialize, Serialize};
use crate::id::StationID;
use crate::unit::Money;

/// Classification of airport infrastructure footprints and facility capabilities.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AirportType {
    /// Small rural/commuter airfield (4x3 footprint, 1 runway of length 4, 2 gates, 1 hangar)
    SmallAirfield,
    /// Medium city airport (6x6 footprint, 1 runway of length 6, 3 gates, taxiways, 1 hangar)
    CityAirport,
    /// Large metropolitan international hub (8x6 footprint, 2 parallel runways of length 8, 4 gates, 2 hangars)
    MetropolitanAirport,
    /// Compact vertical takeoff and landing pad (1x1 footprint, 1 helipad / gate)
    Heliport,
}

impl AirportType {
    pub const ALL: [Self; 4] = [
        Self::SmallAirfield,
        Self::CityAirport,
        Self::MetropolitanAirport,
        Self::Heliport,
    ];

    pub const fn to_u8(self) -> u8 {
        match self {
            Self::SmallAirfield => 0,
            Self::CityAirport => 1,
            Self::MetropolitanAirport => 2,
            Self::Heliport => 3,
        }
    }

    pub const fn from_u8(val: u8) -> Self {
        match val {
            0 => Self::SmallAirfield,
            1 => Self::CityAirport,
            2 => Self::MetropolitanAirport,
            _ => Self::Heliport,
        }
    }

    /// Footprint bounding box (width, height) in tiles.
    pub const fn dimensions(self) -> (u16, u16) {
        match self {
            Self::SmallAirfield => (4, 3),
            Self::CityAirport => (6, 6),
            Self::MetropolitanAirport => (8, 6),
            Self::Heliport => (1, 1),
        }
    }

    /// Standard construction capital expenditure.
    pub const fn construction_cost(self) -> Money {
        match self {
            Self::SmallAirfield => Money(15_000),
            Self::CityAirport => Money(50_000),
            Self::MetropolitanAirport => Money(120_000),
            Self::Heliport => Money(8_000),
        }
    }

    /// Primary runway length in tiles (0 for heliports).
    pub const fn runway_length(self) -> u16 {
        match self {
            Self::SmallAirfield => 4,
            Self::CityAirport => 6,
            Self::MetropolitanAirport => 8,
            Self::Heliport => 0,
        }
    }

    /// Number of passenger/cargo boarding gates available.
    pub const fn gate_count(self) -> u8 {
        match self {
            Self::SmallAirfield => 2,
            Self::CityAirport => 3,
            Self::MetropolitanAirport => 4,
            Self::Heliport => 1,
        }
    }

    /// Number of active runways available (1 for Small/City, 2 for Metro, 0 for Heliport).
    pub const fn runway_count(self) -> u8 {
        match self {
            Self::SmallAirfield => 1,
            Self::CityAirport => 1,
            Self::MetropolitanAirport => 2,
            Self::Heliport => 0,
        }
    }
}

/// Specific functional component of an airport tile.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AirportTileElement {
    /// Active takeoff and landing runway strip
    Runway,
    /// Connecting taxiway strip for ground movement
    Taxiway,
    /// Terminal boarding stand / gate where aircraft dock
    Gate,
    /// Maintenance hangar and purchase depot
    Hangar,
    /// Terminal building infrastructure
    TerminalBuilding,
    /// Dedicated helicopter landing pad (VTOL)
    Helipad,
}

impl AirportTileElement {
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Runway => 0,
            Self::Taxiway => 1,
            Self::Gate => 2,
            Self::Hangar => 3,
            Self::TerminalBuilding => 4,
            Self::Helipad => 5,
        }
    }

    pub const fn from_u8(val: u8) -> Self {
        match val {
            0 => Self::Runway,
            1 => Self::Taxiway,
            2 => Self::Gate,
            3 => Self::Hangar,
            4 => Self::TerminalBuilding,
            _ => Self::Helipad,
        }
    }
}

/// Bit-packed layout stored in `TileExtension.data` for `TileKind::Airport`.
///
/// Bit Layout (32 bits):
/// - Bits 0..1 (2 bits): `airport_type` (0=Small, 1=City, 2=Metro, 3=Heliport)
/// - Bits 2..4 (3 bits): `element` (0=Runway, 1=Taxiway, 2=Gate, 3=Hangar, 4=TerminalBuilding, 5=Helipad)
/// - Bits 5..8 (4 bits): `sub_x` (0..15 offset from top-left)
/// - Bits 9..12 (4 bits): `sub_y` (0..15 offset from top-left)
/// - Bits 13..15 (3 bits): `element_index` (gate 0..7 or runway 0..1)
/// - Bits 16..31 (16 bits): `station_id + 1` (0 indicates unlinked)
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AirportTileInfo {
    pub airport_type: AirportType,
    pub element: AirportTileElement,
    pub sub_x: u8,
    pub sub_y: u8,
    pub element_index: u8,
    pub station_id: Option<StationID>,
}

impl AirportTileInfo {
    pub fn new(
        airport_type: AirportType,
        element: AirportTileElement,
        sub_x: u8,
        sub_y: u8,
        element_index: u8,
        station_id: Option<StationID>,
    ) -> Self {
        Self {
            airport_type,
            element,
            sub_x,
            sub_y,
            element_index,
            station_id,
        }
    }

    pub fn encode(&self) -> u32 {
        let mut data = (self.airport_type.to_u8() as u32) & 0x03;
        data |= ((self.element.to_u8() as u32) & 0x07) << 2;
        data |= ((self.sub_x as u32) & 0x0F) << 5;
        data |= ((self.sub_y as u32) & 0x0F) << 9;
        data |= ((self.element_index as u32) & 0x07) << 13;

        if let Some(sid) = self.station_id {
            let id_num = (sid.0 + 1) & 0xFFFF;
            data |= id_num << 16;
        }

        data
    }

    pub fn decode(data: u32) -> Self {
        let airport_type = AirportType::from_u8((data & 0x03) as u8);
        let element = AirportTileElement::from_u8(((data >> 2) & 0x07) as u8);
        let sub_x = ((data >> 5) & 0x0F) as u8;
        let sub_y = ((data >> 9) & 0x0F) as u8;
        let element_index = ((data >> 13) & 0x07) as u8;

        let sid_raw = (data >> 16) & 0xFFFF;
        let station_id = if sid_raw > 0 {
            Some(StationID(sid_raw - 1))
        } else {
            None
        };

        Self {
            airport_type,
            element,
            sub_x,
            sub_y,
            element_index,
            station_id,
        }
    }
}

/// Aircraft classification and flight dynamics specification.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AircraftType {
    /// Small twin-turboprop commuter aircraft (e.g. Twin Otter)
    SmallPropeller,
    /// Fast passenger jetliner (e.g. Boeing 737 / Airbus A320)
    PassengerJetliner,
    /// Rotorcraft helicopter with vertical takeoff and landing capability
    Helicopter,
}

impl AircraftType {
    pub const ALL: [Self; 3] = [
        Self::SmallPropeller,
        Self::PassengerJetliner,
        Self::Helicopter,
    ];

    pub const fn to_u8(self) -> u8 {
        match self {
            Self::SmallPropeller => 0,
            Self::PassengerJetliner => 1,
            Self::Helicopter => 2,
        }
    }

    pub const fn from_u8(val: u8) -> Self {
        match val {
            0 => Self::SmallPropeller,
            1 => Self::PassengerJetliner,
            _ => Self::Helicopter,
        }
    }

    /// Maximum cruising airspeed in km/h.
    pub const fn max_speed_kmh(self) -> u16 {
        match self {
            Self::SmallPropeller => 240,
            Self::PassengerJetliner => 780,
            Self::Helicopter => 210,
        }
    }

    /// Standard passenger seating capacity.
    pub const fn passenger_capacity(self) -> u32 {
        match self {
            Self::SmallPropeller => 20,
            Self::PassengerJetliner => 120,
            Self::Helicopter => 16,
        }
    }

    /// Minimum runway length required in tiles (0 = VTOL).
    pub const fn min_runway_length(self) -> u16 {
        match self {
            Self::SmallPropeller => 4,
            Self::PassengerJetliner => 6,
            Self::Helicopter => 0,
        }
    }

    /// Capital acquisition cost.
    pub const fn base_cost(self) -> Money {
        match self {
            Self::SmallPropeller => Money(22_000),
            Self::PassengerJetliner => Money(180_000),
            Self::Helicopter => Money(35_000),
        }
    }

    /// Periodic operational running cost.
    pub const fn running_cost(self) -> Money {
        match self {
            Self::SmallPropeller => Money(320),
            Self::PassengerJetliner => Money(1_850),
            Self::Helicopter => Money(480),
        }
    }

    /// Verify whether this aircraft can land at the specified airport type.
    pub fn can_land_at(self, airport_type: AirportType) -> bool {
        match self {
            Self::Helicopter => true, // Helicopters can land anywhere with a pad or runway
            Self::SmallPropeller => airport_type != AirportType::Heliport,
            Self::PassengerJetliner => {
                airport_type == AirportType::CityAirport
                    || airport_type == AirportType::MetropolitanAirport
            }
        }
    }
}

/// 3D Aviation state machine tracking the operating phase of an aircraft.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AircraftFlightState {
    /// Parked at terminal gate stand, embarking/disembarking passengers
    ParkedAtGate { gate_idx: u8 },
    /// Taxiing along airport taxiway towards designated runway holding point
    TaxiingToRunway { target_runway: u8 },
    /// Accelerating along runway surface during takeoff run
    TakeoffRun { runway_idx: u8 },
    /// Ascending towards cruise flight level
    Climbing { target_altitude: u8 },
    /// Level cruising at altitude en route to destination airport
    Cruising { altitude: u8 },
    /// Circling in holding pattern at altitude waiting for runway clearance
    HoldingPattern { altitude: u8, orbits: u8 },
    /// Descending on glide slope towards destination runway threshold
    DescentApproach { target_runway: u8 },
    /// Decelerating on runway after touchdown
    Touchdown { runway_idx: u8 },
    /// Taxiing from runway rollout exit towards assigned parking gate
    TaxiingToGate { target_gate: u8 },
    /// Stored inside maintenance hangar
    InHangar,
}

impl AircraftFlightState {
    /// Returns true if the aircraft is airborne (at elevation $Z > 0$).
    pub fn is_airborne(&self) -> bool {
        matches!(
            self,
            Self::Climbing { .. }
                | Self::Cruising { .. }
                | Self::HoldingPattern { .. }
                | Self::DescentApproach { .. }
        )
    }

    /// Returns true if the aircraft occupies or reserves an active runway.
    pub fn occupies_runway(&self) -> Option<u8> {
        match self {
            Self::TakeoffRun { runway_idx } | Self::Touchdown { runway_idx } => Some(*runway_idx),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_airport_tile_info_roundtrip() {
        let info = AirportTileInfo::new(
            AirportType::CityAirport,
            AirportTileElement::Runway,
            3,
            2,
            0,
            Some(StationID(42)),
        );

        let encoded = info.encode();
        let decoded = AirportTileInfo::decode(encoded);
        assert_eq!(info, decoded);
    }

    #[test]
    fn test_airport_tile_info_roundtrip_no_station() {
        let info = AirportTileInfo::new(
            AirportType::MetropolitanAirport,
            AirportTileElement::Taxiway,
            7,
            5,
            1,
            None,
        );

        let encoded = info.encode();
        let decoded = AirportTileInfo::decode(encoded);
        assert_eq!(info, decoded);
    }

    #[test]
    fn test_aircraft_airport_compatibility() {
        assert!(AircraftType::Helicopter.can_land_at(AirportType::Heliport));
        assert!(AircraftType::Helicopter.can_land_at(AirportType::SmallAirfield));
        assert!(AircraftType::Helicopter.can_land_at(AirportType::CityAirport));
        assert!(AircraftType::Helicopter.can_land_at(AirportType::MetropolitanAirport));

        assert!(!AircraftType::SmallPropeller.can_land_at(AirportType::Heliport));
        assert!(AircraftType::SmallPropeller.can_land_at(AirportType::SmallAirfield));
        assert!(AircraftType::SmallPropeller.can_land_at(AirportType::CityAirport));
        assert!(AircraftType::SmallPropeller.can_land_at(AirportType::MetropolitanAirport));

        assert!(!AircraftType::PassengerJetliner.can_land_at(AirportType::Heliport));
        assert!(!AircraftType::PassengerJetliner.can_land_at(AirportType::SmallAirfield));
        assert!(AircraftType::PassengerJetliner.can_land_at(AirportType::CityAirport));
        assert!(AircraftType::PassengerJetliner.can_land_at(AirportType::MetropolitanAirport));
    }
}

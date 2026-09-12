use serde::{Deserialize, Serialize};
use crate::id::StationID;

/// The four borders of a tile through which roads connect to neighbor tiles.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RoadBorder {
    /// North-West tile edge (towards x - 1, y)
    NorthWest = 0,
    /// South-West tile edge (towards x, y + 1)
    SouthWest = 1,
    /// South-East tile edge (towards x + 1, y)
    SouthEast = 2,
    /// North-East tile edge (towards x, y - 1)
    NorthEast = 3,
}

impl RoadBorder {
    pub const ALL: [RoadBorder; 4] = [
        RoadBorder::NorthWest,
        RoadBorder::SouthWest,
        RoadBorder::SouthEast,
        RoadBorder::NorthEast,
    ];

    /// Bitmask representation: NW=1, SW=2, SE=4, NE=8
    #[inline]
    pub const fn to_bit(self) -> u8 {
        1 << (self as u8)
    }

    /// The delta (dx, dy) to reach the neighbor tile facing this border.
    #[inline]
    pub const fn neighbor_delta(self) -> (i16, i16) {
        match self {
            RoadBorder::NorthWest => (-1, 0),
            RoadBorder::SouthWest => (0, 1),
            RoadBorder::SouthEast => (1, 0),
            RoadBorder::NorthEast => (0, -1),
        }
    }

    /// The opposite border on the neighboring tile that receives this transition.
    #[inline]
    pub const fn opposite(self) -> RoadBorder {
        match self {
            RoadBorder::NorthWest => RoadBorder::SouthEast,
            RoadBorder::SouthWest => RoadBorder::NorthEast,
            RoadBorder::SouthEast => RoadBorder::NorthWest,
            RoadBorder::NorthEast => RoadBorder::SouthWest,
        }
    }
}

/// Compact 4-bit bitmask storing any combination of road edge connections on a single tile.
///
/// Encoding:
/// - Bit 0 (0x01): North-West edge (connects to x-1, y)
/// - Bit 1 (0x02): South-West edge (connects to x, y+1)
/// - Bit 2 (0x04): South-East edge (connects to x+1, y)
/// - Bit 3 (0x08): North-East edge (connects to x, y-1)
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Default, PartialOrd, Ord, Serialize, Deserialize)]
pub struct RoadBits(pub u8);

impl RoadBits {
    pub const EMPTY: Self = Self(0);
    pub const NW: Self = Self(1 << 0);
    pub const SW: Self = Self(1 << 1);
    pub const SE: Self = Self(1 << 2);
    pub const NE: Self = Self(1 << 3);

    /// Straight road along X axis (North-West <-> South-East)
    pub const X: Self = Self((1 << 0) | (1 << 2));
    /// Straight road along Y axis (North-East <-> South-West)
    pub const Y: Self = Self((1 << 1) | (1 << 3));

    /// Curve in the northern corner (North-West <-> North-East)
    pub const UPPER: Self = Self((1 << 0) | (1 << 3));
    /// Curve in the southern corner (South-West <-> South-East)
    pub const LOWER: Self = Self((1 << 1) | (1 << 2));
    /// Curve in the western corner (North-West <-> South-West)
    pub const LEFT: Self = Self((1 << 0) | (1 << 1));
    /// Curve in the eastern corner (North-East <-> South-East)
    pub const RIGHT: Self = Self((1 << 2) | (1 << 3));

    /// 3-way T-junctions
    pub const T_NO_NW: Self = Self((1 << 1) | (1 << 2) | (1 << 3));
    pub const T_NO_SW: Self = Self((1 << 0) | (1 << 2) | (1 << 3));
    pub const T_NO_SE: Self = Self((1 << 0) | (1 << 1) | (1 << 3));
    pub const T_NO_NE: Self = Self((1 << 0) | (1 << 1) | (1 << 2));

    /// 4-way crossroad
    pub const CROSSROADS: Self = Self(0x0F);
    pub const ALL: Self = Self(0x0F);

    #[inline]
    pub const fn empty() -> Self {
        Self(0)
    }

    #[inline]
    pub const fn new(bits: u8) -> Self {
        Self(bits & 0x0F)
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub const fn contains_border(self, border: RoadBorder) -> bool {
        (self.0 & border.to_bit()) != 0
    }

    #[inline]
    pub fn insert_border(&mut self, border: RoadBorder) {
        self.0 = (self.0 | border.to_bit()) & 0x0F;
    }

    #[inline]
    pub fn remove_border(&mut self, border: RoadBorder) {
        self.0 &= !border.to_bit();
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self((self.0 | other.0) & 0x0F)
    }

    #[inline]
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    #[inline]
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Number of active road edges on this tile.
    #[inline]
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// Returns a list of active borders present in this bitmask.
    pub fn borders(self) -> Vec<RoadBorder> {
        let mut list = Vec::with_capacity(self.count() as usize);
        for b in RoadBorder::ALL {
            if self.contains_border(b) {
                list.push(b);
            }
        }
        list
    }

    /// Check whether a vehicle entering from `entry` can navigate onto this tile.
    #[inline]
    pub const fn can_enter_from(self, entry: RoadBorder) -> bool {
        self.contains_border(entry)
    }

    /// Given an entry border, return all possible exit borders on this tile.
    /// If it's a dead-end with only the entry border active, returns `[entry]` (U-turn).
    pub fn exits_from(self, entry: RoadBorder) -> Vec<RoadBorder> {
        if !self.can_enter_from(entry) {
            return Vec::new();
        }

        let mut exits = Vec::new();
        for b in RoadBorder::ALL {
            if b != entry && self.contains_border(b) {
                exits.push(b);
            }
        }

        if exits.is_empty() && self.contains_border(entry) {
            exits.push(entry); // Dead-end turnaround
        }
        exits
    }

    /// Tests if this tile and a neighboring tile connect across `exit_border`.
    #[inline]
    pub const fn connects_to(self, exit_border: RoadBorder, neighbor: RoadBits) -> bool {
        self.contains_border(exit_border) && neighbor.contains_border(exit_border.opposite())
    }
}

/// Road technology surface type.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RoadType {
    /// Standard paved asphalt or dirt road
    Standard = 0,
    /// Improved cobblestone or city avenue
    Paved = 1,
    /// High-speed divided highway / expressway
    Highway = 2,
}

impl RoadType {
    /// Maximum speed limit in km/h.
    pub const fn speed_limit_kmh(self) -> u16 {
        match self {
            RoadType::Standard => 65,
            RoadType::Paved => 90,
            RoadType::Highway => 130,
        }
    }
}

/// Multi-modal road terminal/stop type.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RoadStopType {
    /// Normal road tile with no stop
    None = 0,
    /// Passenger and mail bus station bay
    BusStop = 1,
    /// Industrial freight and cargo truck loading bay
    TruckBay = 2,
}

impl RoadStopType {
    #[inline]
    pub const fn supports_passengers(self) -> bool {
        matches!(self, RoadStopType::BusStop)
    }

    #[inline]
    pub const fn supports_freight(self) -> bool {
        matches!(self, RoadStopType::TruckBay)
    }
}

/// Bit-packed detailed road metadata encoded into `TileExtension::data`.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RoadTileInfo {
    pub road_bits: RoadBits,
    pub road_type: RoadType,
    pub stop_type: RoadStopType,
    pub station_id: Option<StationID>,
}

impl RoadTileInfo {
    pub fn new(road_bits: RoadBits, road_type: RoadType) -> Self {
        Self {
            road_bits,
            road_type,
            stop_type: RoadStopType::None,
            station_id: None,
        }
    }

    /// Encode into 32-bit `TileExtension.data`:
    /// - bits 0..3: road_bits (4 bits)
    /// - bits 4..5: road_type (2 bits)
    /// - bits 6..7: stop_type (2 bits)
    /// - bits 8..23: station_id + 1 (16 bits, 0 = None)
    /// - bits 24..31: reserved (8 bits)
    pub fn encode(&self) -> u32 {
        let mut data = (self.road_bits.0 as u32) & 0x0F;
        data |= ((self.road_type as u32) & 0x03) << 4;
        data |= ((self.stop_type as u32) & 0x03) << 6;
        if let Some(sid) = self.station_id {
            let id_num = (sid.0 + 1) & 0xFFFF;
            data |= id_num << 8;
        }
        data
    }

    /// Decode from 32-bit `TileExtension.data`.
    pub fn decode(data: u32) -> Self {
        let road_bits = RoadBits((data & 0x0F) as u8);
        let road_type = match (data >> 4) & 0x03 {
            1 => RoadType::Paved,
            2 => RoadType::Highway,
            _ => RoadType::Standard,
        };
        let stop_type = match (data >> 6) & 0x03 {
            1 => RoadStopType::BusStop,
            2 => RoadStopType::TruckBay,
            _ => RoadStopType::None,
        };
        let sid_raw = (data >> 8) & 0xFFFF;
        let station_id = if sid_raw > 0 {
            Some(StationID(sid_raw - 1))
        } else {
            None
        };

        Self {
            road_bits,
            road_type,
            stop_type,
            station_id,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_road_bits_combinations() {
        assert_eq!(RoadBits::X.count(), 2);
        assert_eq!(RoadBits::Y.count(), 2);
        assert!(RoadBits::X.contains_border(RoadBorder::NorthWest));
        assert!(RoadBits::X.contains_border(RoadBorder::SouthEast));
        assert!(!RoadBits::X.contains_border(RoadBorder::NorthEast));
        assert!(!RoadBits::X.contains_border(RoadBorder::SouthWest));

        let cross = RoadBits::X.union(RoadBits::Y);
        assert_eq!(cross, RoadBits::CROSSROADS);
        assert_eq!(cross.count(), 4);

        let diff = cross.difference(RoadBits::X);
        assert_eq!(diff, RoadBits::Y);
    }

    #[test]
    fn test_road_navigation_and_exits() {
        // Straight X road: entered from NW, exit must be SE
        let exits_from_nw = RoadBits::X.exits_from(RoadBorder::NorthWest);
        assert_eq!(exits_from_nw, vec![RoadBorder::SouthEast]);

        // 4-way crossroad: entered from NW, exits are SW, SE, NE
        let mut cross_exits = RoadBits::CROSSROADS.exits_from(RoadBorder::NorthWest);
        cross_exits.sort();
        let mut expected = vec![RoadBorder::SouthWest, RoadBorder::SouthEast, RoadBorder::NorthEast];
        expected.sort();
        assert_eq!(cross_exits, expected);

        // Dead end NW: entered from NW, should turnaround back to NW
        let dead_end = RoadBits::NW;
        assert_eq!(dead_end.exits_from(RoadBorder::NorthWest), vec![RoadBorder::NorthWest]);
    }

    #[test]
    fn test_road_connectivity_symmetry() {
        let tile_a = RoadBits::X;
        let tile_b = RoadBits::X;
        // Tile A exiting SE faces Tile B's NW
        assert!(tile_a.connects_to(RoadBorder::SouthEast, tile_b));
        assert!(tile_b.connects_to(RoadBorder::NorthWest, tile_a));

        // Tile C only has Y road, so A cannot connect to C via SE
        let tile_c = RoadBits::Y;
        assert!(!tile_a.connects_to(RoadBorder::SouthEast, tile_c));
    }

    #[test]
    fn test_road_tile_info_roundtrip() {
        let info = RoadTileInfo {
            road_bits: RoadBits::CROSSROADS,
            road_type: RoadType::Highway,
            stop_type: RoadStopType::BusStop,
            station_id: Some(StationID(42)),
        };
        let encoded = info.encode();
        let decoded = RoadTileInfo::decode(encoded);
        assert_eq!(info, decoded);

        let info_empty = RoadTileInfo {
            road_bits: RoadBits::EMPTY,
            road_type: RoadType::Standard,
            stop_type: RoadStopType::None,
            station_id: None,
        };
        let encoded_empty = info_empty.encode();
        let decoded_empty = RoadTileInfo::decode(encoded_empty);
        assert_eq!(info_empty, decoded_empty);
    }
}

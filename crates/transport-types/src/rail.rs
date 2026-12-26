use serde::{Deserialize, Serialize};

/// The 6 canonical track directions on a 2D isometric tile.
///
/// In the isometric grid:
/// - X-axis runs from North-West (X-) to South-East (X+).
/// - Y-axis runs from North-East (Y-) to South-West (Y+).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Track {
    /// Straight track along X axis (North-West <-> South-East)
    X = 0,
    /// Straight track along Y axis (North-East <-> South-West)
    Y = 1,
    /// Curve in the northern corner (North-West <-> North-East)
    Upper = 2,
    /// Curve in the southern corner (South-West <-> South-East)
    Lower = 3,
    /// Curve in the western corner (North-West <-> South-West)
    Left = 4,
    /// Curve in the eastern corner (North-East <-> South-East)
    Right = 5,
}

impl Track {
    pub const ALL: [Track; 6] = [
        Track::X,
        Track::Y,
        Track::Upper,
        Track::Lower,
        Track::Left,
        Track::Right,
    ];

    /// Returns the corresponding single-bit mask.
    #[inline]
    pub const fn to_bit(self) -> u8 {
        1 << (self as u8)
    }

    /// The two border exits connected by this track: `(BorderA, BorderB)`.
    pub const fn exits(self) -> (TrackBorder, TrackBorder) {
        match self {
            Track::X => (TrackBorder::NorthWest, TrackBorder::SouthEast),
            Track::Y => (TrackBorder::NorthEast, TrackBorder::SouthWest),
            Track::Upper => (TrackBorder::NorthWest, TrackBorder::NorthEast),
            Track::Lower => (TrackBorder::SouthWest, TrackBorder::SouthEast),
            Track::Left => (TrackBorder::NorthWest, TrackBorder::SouthWest),
            Track::Right => (TrackBorder::NorthEast, TrackBorder::SouthEast),
        }
    }

    /// Given an entry border into a tile, returns the exit border if this track connects to it.
    pub fn exit_from(self, entry: TrackBorder) -> Option<TrackBorder> {
        let (a, b) = self.exits();
        if a == entry {
            Some(b)
        } else if b == entry {
            Some(a)
        } else {
            None
        }
    }
}

/// The four borders of a tile through which tracks connect to neighbor tiles.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum TrackBorder {
    /// North-West tile edge (towards x - 1, y)
    NorthWest,
    /// South-East tile edge (towards x + 1, y)
    SouthEast,
    /// North-East tile edge (towards x, y - 1)
    NorthEast,
    /// South-West tile edge (towards x, y + 1)
    SouthWest,
}

impl TrackBorder {
    /// The delta (dx, dy) to reach the neighbor tile facing this border.
    pub const fn neighbor_delta(self) -> (i16, i16) {
        match self {
            TrackBorder::NorthWest => (-1, 0),
            TrackBorder::SouthEast => (1, 0),
            TrackBorder::NorthEast => (0, -1),
            TrackBorder::SouthWest => (0, 1),
        }
    }

    /// The opposite border on the neighboring tile that receives this transition.
    pub const fn opposite(self) -> TrackBorder {
        match self {
            TrackBorder::NorthWest => TrackBorder::SouthEast,
            TrackBorder::SouthEast => TrackBorder::NorthWest,
            TrackBorder::NorthEast => TrackBorder::SouthWest,
            TrackBorder::SouthWest => TrackBorder::NorthEast,
        }
    }
}

/// Compact bitmask storing any combination of the 6 tracks on a single tile.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Default, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TrackBits(pub u8);

impl TrackBits {
    pub const EMPTY: Self = Self(0);
    pub const X: Self = Self(1 << 0);
    pub const Y: Self = Self(1 << 1);
    pub const UPPER: Self = Self(1 << 2);
    pub const LOWER: Self = Self(1 << 3);
    pub const LEFT: Self = Self(1 << 4);
    pub const RIGHT: Self = Self(1 << 5);
    pub const CROSSING: Self = Self((1 << 0) | (1 << 1));
    pub const ALL: Self = Self(0x3F);

    #[inline]
    pub const fn new(bits: u8) -> Self {
        Self(bits & 0x3F)
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub const fn contains(self, track: Track) -> bool {
        (self.0 & track.to_bit()) != 0
    }

    #[inline]
    pub fn insert(&mut self, track: Track) {
        self.0 |= track.to_bit();
    }

    #[inline]
    pub fn remove(&mut self, track: Track) {
        self.0 &= !track.to_bit();
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self((self.0 | other.0) & 0x3F)
    }

    #[inline]
    pub const fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    #[inline]
    pub const fn difference(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    /// Number of active tracks on this tile.
    #[inline]
    pub const fn count(self) -> u32 {
        self.0.count_ones()
    }

    /// Returns a list of active tracks present in this bitmask.
    pub fn tracks(self) -> Vec<Track> {
        let mut list = Vec::with_capacity(self.count() as usize);
        for t in Track::ALL {
            if self.contains(t) {
                list.push(t);
            }
        }
        list
    }
}

/// Rail technology type.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RailType {
    /// Standard non-electrified railway
    Normal = 0,
    /// Electrified railway (supports electric and standard trains)
    Electrified = 1,
    /// Monorail track
    Monorail = 2,
    /// Maglev magnetic levitation track
    Maglev = 3,
}

impl RailType {
    /// Returns true if an engine designed for `engine_rail_type` can run on this track.
    pub const fn supports_engine(self, engine_rail_type: RailType) -> bool {
        matches!(
            (self, engine_rail_type),
            (RailType::Normal, RailType::Normal)
                | (RailType::Electrified, RailType::Normal | RailType::Electrified)
                | (RailType::Monorail, RailType::Monorail)
                | (RailType::Maglev, RailType::Maglev)
        )
    }
}

/// Operational state of a railway signal.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum SignalState {
    /// Red: Stop. Path is occupied or not reserved.
    Red,
    /// Green: Proceed. Path is safely reserved.
    Green,
}

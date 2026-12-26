/// Tile corner enumeration matching OpenTTD `Corner` in `src/slope_type.h`.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum Corner {
    West,
    South,
    East,
    North,
}

/// Bitflag representation of the 19 slope permutations matching OpenTTD `Slope` in `src/slope_type.h`.
///
/// 4 bits encode the individual raised corners, plus 1 bit indicating a steep slope.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Default)]
pub struct Slope(pub u8);

impl Slope {
    pub const FLAT: Self = Self(0x00);
    pub const W: Self = Self(0x01);
    pub const S: Self = Self(0x02);
    pub const E: Self = Self(0x04);
    pub const N: Self = Self(0x08);
    pub const STEEP: Self = Self(0x10);

    // Diagonal compound slopes (two adjacent corners raised = smooth ramp)
    pub const NW: Self = Self(Self::N.0 | Self::W.0);
    pub const SW: Self = Self(Self::S.0 | Self::W.0);
    pub const SE: Self = Self(Self::S.0 | Self::E.0);
    pub const NE: Self = Self(Self::N.0 | Self::E.0);

    // Valleys / saddle slopes (opposite corners raised)
    pub const EW: Self = Self(Self::E.0 | Self::W.0);
    pub const NS: Self = Self(Self::N.0 | Self::S.0);

    // Three corners raised (inverted single-corner dip)
    pub const EWS: Self = Self(Self::EW.0 | Self::S.0);
    pub const WNS: Self = Self(Self::NW.0 | Self::S.0);
    pub const ENW: Self = Self(Self::NE.0 | Self::W.0);
    pub const SEN: Self = Self(Self::SE.0 | Self::N.0);

    // Steep slopes: the named corner is 2 steps above the opposite one, and its two neighbours are 1 step up
    pub const N_STEEP: Self = Self(Self::STEEP.0 | Self::ENW.0);
    pub const E_STEEP: Self = Self(Self::STEEP.0 | Self::SEN.0);
    pub const S_STEEP: Self = Self(Self::STEEP.0 | Self::EWS.0);
    pub const W_STEEP: Self = Self(Self::STEEP.0 | Self::WNS.0);

    #[inline]
    pub const fn is_flat(self) -> bool {
        self.0 == 0
    }

    #[inline]
    pub const fn is_steep(self) -> bool {
        (self.0 & Self::STEEP.0) != 0
    }

    #[inline]
    pub const fn has_corner(self, corner: Corner) -> bool {
        let mask = match corner {
            Corner::West => Self::W.0,
            Corner::South => Self::S.0,
            Corner::East => Self::E.0,
            Corner::North => Self::N.0,
        };
        (self.0 & mask) != 0
    }

    /// The highest corner of a steep slope or of a slope with one raised corner; `None` for any other slope.
    /// C++: slope_func.h GetHighestSlopeCorner
    pub const fn highest_corner(self) -> Option<Corner> {
        match self {
            Self::W | Self::W_STEEP => Some(Corner::West),
            Self::S | Self::S_STEEP => Some(Corner::South),
            Self::E | Self::E_STEEP => Some(Corner::East),
            Self::N | Self::N_STEEP => Some(Corner::North),
            _ => None,
        }
    }

    /// Count how many corners are raised above the baseline.
    #[inline]
    pub const fn num_corners_raised(self) -> u32 {
        ((self.0 & 0x0F) as u32).count_ones()
    }

    /// Return the sprite offset (0..18) for this slope.
    /// C++: slope_func.h SlopeToSpriteOffset
    #[inline]
    pub const fn sprite_offset(self) -> usize {
        let idx = (self.0 & 0x1F) as usize;
        if idx < SLOPE_TO_SPRITE_OFFSET.len() {
            SLOPE_TO_SPRITE_OFFSET[idx] as usize
        } else {
            0
        }
    }
}

/// Upstream OpenTTD `_slope_to_sprite_offset` table (`src/landscape.cpp:90`).
pub const SLOPE_TO_SPRITE_OFFSET: [u8; 31] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 0,
    0, 0, 0, 0, 0, 0, 0, 16, 0, 0, 0, 17, 0, 15, 18,
];

/// Vertical pixel offset for each of the 19 slope sprites from `tmpl_groundtiles`.
pub const SLOPE_SPRITE_Y_OFFSET: [i32; 19] = [
    0, 0, 0, 0, 0, 0, 0, 0, -8, -8, -8, -8, -8, -8, -8, -16, 0, -8, -8,
];

/// Compute the tile's slope and baseline elevation from 4 corner heights.
/// C++: tile_map.cpp GetTileSlopeGivenHeight
///
/// Corner positions:
/// - North: (x, y)
/// - West:  (x+1, y)
/// - East:  (x, y+1)
/// - South: (x+1, y+1)
pub fn get_tile_slope(z_n: i16, z_w: i16, z_e: i16, z_s: i16) -> (Slope, i16) {
    let min_z = z_n.min(z_w).min(z_e).min(z_s);
    let max_z = z_n.max(z_w).max(z_e).max(z_s);

    let mut bits = 0u8;
    if z_w > min_z {
        bits |= Slope::W.0;
    }
    if z_s > min_z {
        bits |= Slope::S.0;
    }
    if z_e > min_z {
        bits |= Slope::E.0;
    }
    if z_n > min_z {
        bits |= Slope::N.0;
    }

    // A slope is steep if height difference between highest and lowest corner > 1 step
    if max_z - min_z > 1 {
        bits |= Slope::STEEP.0;
    }

    (Slope(bits), min_z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_flat_tile_slope() {
        let (slope, min_z) = get_tile_slope(5, 5, 5, 5);
        assert_eq!(slope, Slope::FLAT);
        assert_eq!(min_z, 5);
        assert!(slope.is_flat());
        assert_eq!(slope.num_corners_raised(), 0);
    }

    #[test]
    fn test_single_corner_raised() {
        let (slope_n, _) = get_tile_slope(6, 5, 5, 5);
        assert_eq!(slope_n, Slope::N);
        assert_eq!(slope_n.sprite_offset(), 8);

        let (slope_w, _) = get_tile_slope(5, 6, 5, 5);
        assert_eq!(slope_w, Slope::W);
        assert_eq!(slope_w.sprite_offset(), 1);

        let (slope_e, _) = get_tile_slope(5, 5, 6, 5);
        assert_eq!(slope_e, Slope::E);
        assert_eq!(slope_e.sprite_offset(), 4);

        let (slope_s, _) = get_tile_slope(5, 5, 5, 6);
        assert_eq!(slope_s, Slope::S);
        assert_eq!(slope_s.sprite_offset(), 2);
    }

    #[test]
    fn test_diagonal_ramp_slopes() {
        let (slope_nw, _) = get_tile_slope(6, 6, 5, 5);
        assert_eq!(slope_nw, Slope::NW);
        assert_eq!(slope_nw.sprite_offset(), 9);

        let (slope_se, _) = get_tile_slope(5, 5, 6, 6);
        assert_eq!(slope_se, Slope::SE);
        assert_eq!(slope_se.sprite_offset(), 6);
    }

    #[test]
    fn test_steep_slope_detection() {
        let (slope_steep, _) = get_tile_slope(7, 6, 6, 5);
        assert_eq!(slope_steep, Slope::N_STEEP);
        assert!(slope_steep.is_steep());
    }
}

use crate::slope::{Corner, Slope};

/// Foundation leveling type matching OpenTTD `Foundation` in `src/slope_type.h`.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Default)]
pub enum Foundation {
    #[default]
    None,
    /// Completely level the surface to the highest corner height.
    Leveled,
    /// Sloped along X axis.
    InclinedX,
    /// Sloped along Y axis.
    InclinedY,
}

/// Resulting slope and height adjustment (in height levels) after applying a foundation.
/// C++: landscape.cpp ApplyFoundationToSlope
///
/// Combinations OpenTTD does not allow (a foundation on a flat tile, an inclined one on a slope without a single
/// highest corner) leave the slope as it is.
pub fn apply_foundation_to_slope(foundation: Foundation, slope: Slope) -> (Slope, i16) {
    let steep = i16::from(slope.is_steep());
    match (foundation, slope.highest_corner()) {
        (Foundation::Leveled, _) if !slope.is_flat() => (Slope::FLAT, 1 + steep),
        (Foundation::InclinedX, Some(Corner::West | Corner::South)) => (Slope::SW, steep),
        (Foundation::InclinedX, Some(_)) => (Slope::NE, steep),
        (Foundation::InclinedY, Some(Corner::South | Corner::East)) => (Slope::SE, steep),
        (Foundation::InclinedY, Some(_)) => (Slope::NW, steep),
        _ => (slope, 0),
    }
}

/// Calculate the foundation sprite index offset based on the slope.
/// In OpenGFX/OpenTTD, foundation sprites represent stone/brick walls leveling slopes.
pub fn get_foundation_sprite_index(slope: Slope) -> Option<u32> {
    if slope.is_flat() {
        return None;
    }
    // Returns index 0..14 corresponding to OpenGFX SPR_FOUNDATION_BASE offsets
    Some((slope.0 & 0x0F) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_foundation_leveling() {
        let (res_slope, height_add) = apply_foundation_to_slope(Foundation::Leveled, Slope::NW);
        assert_eq!(res_slope, Slope::FLAT, "Leveled foundation must result in flat surface");
        assert_eq!(height_add, 1, "Leveling raises the effective building surface by 1 height step");

        let (flat_res, flat_add) = apply_foundation_to_slope(Foundation::Leveled, Slope::FLAT);
        assert_eq!(flat_res, Slope::FLAT);
        assert_eq!(flat_add, 0);
    }
}

use crate::slope::Slope;

/// Foundation leveling type matching OpenTTD `Foundation` in `src/foundation_type.h`.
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

/// Resulting slope and height adjustment after applying a foundation.
/// Matches OpenTTD `ApplyFoundationToSlope` in `src/landscape.h`.
pub fn apply_foundation_to_slope(foundation: Foundation, slope: Slope) -> (Slope, i16) {
    match foundation {
        Foundation::None => (slope, 0),
        Foundation::Leveled => {
            if slope.is_flat() {
                (Slope::FLAT, 0)
            } else {
                // Leveled foundation produces a completely flat top surface at the highest corner elevation
                (Slope::FLAT, 1)
            }
        }
        Foundation::InclinedX => {
            // Converts steep or irregular slopes into a standard X-axis ramp
            (Slope::EW, 0)
        }
        Foundation::InclinedY => {
            // Converts steep or irregular slopes into a standard Y-axis ramp
            (Slope::NS, 0)
        }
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

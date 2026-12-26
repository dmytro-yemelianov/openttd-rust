/// 2D Screen point in pixel coordinates.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

impl Point {
    pub const fn new(x: i32, y: i32) -> Self {
        Self { x, y }
    }
}

/// 3D World space coordinate.
///
/// In OpenTTD coordinate space:
/// - X runs in the South-West direction
/// - Y runs in the South-East direction
/// - Z runs vertically upward (elevation)
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default)]
pub struct Coord3D {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl Coord3D {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }
}

/// Map 3D world space coordinate (x, y, z) to 2D isometric screen coordinate.
/// C++: landscape.h RemapCoords
///
/// Under standard 1:1 zoom (tile width = 64, tile height = 32, tile extent = 16 units):
/// - screen_x = (y - x) * 2
/// - screen_y = (y + x - z)
#[inline]
pub fn remap_coords(x: i32, y: i32, z: i32) -> Point {
    Point {
        x: (y - x) * 2,
        y: y + x - z,
    }
}

/// Map 3D world space coordinate (x, y, z) to 2D isometric screen coordinate
/// with viewport panning and floating-point zoom scaling.
#[inline]
pub fn remap_coords_viewport(x: i32, y: i32, z: i32, zoom: f32, pan_x: f32, pan_y: f32) -> Point {
    let base = remap_coords(x, y, z);
    Point {
        x: (base.x as f32 * zoom + pan_x).round() as i32,
        y: (base.y as f32 * zoom + pan_y).round() as i32,
    }
}

/// Map 2D screen coordinate to 3D world coordinate at ground level (z = 0).
/// C++: landscape.h InverseRemapCoords
#[inline]
pub fn inverse_remap_coords(screen_x: i32, screen_y: i32) -> (i32, i32) {
    // Shifts, not divisions: OpenTTD rounds towards minus infinity.
    let x = (screen_y * 2 - screen_x) >> 2;
    let y = (screen_y * 2 + screen_x) >> 2;
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_remap_coords_and_inverse_roundtrip() {
        let test_coords = [(0, 0), (16, 16), (32, 0), (0, 32), (64, 48)];
        for &(x, y) in &test_coords {
            let pt = remap_coords(x, y, 0);
            let (rx, ry) = inverse_remap_coords(pt.x, pt.y);
            assert_eq!((rx, ry), (x, y), "Roundtrip must perfectly recover coordinate");
        }
    }

    #[test]
    fn test_vertical_elevation_displacement() {
        // Elevation displaces the projected screen point vertically upward (negative y)
        let pt0 = remap_coords(10, 10, 0);
        let pt1 = remap_coords(10, 10, 8);
        assert_eq!(pt0.x, pt1.x, "Elevation should not affect screen X");
        assert_eq!(pt0.y - 8, pt1.y, "Elevation z=8 must displace screen Y upwards by 8");
    }
}

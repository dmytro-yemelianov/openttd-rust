use transport_render::backend::SpriteId;

/// 3D Axis-Aligned Isometric Bounding Box.
/// Matches OpenTTD's bounding box in `src/viewport_sprite_sorter.h`.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub struct SpriteBounds {
    pub x_min: i32,
    pub y_min: i32,
    pub z_min: i32,
    pub x_max: i32,
    pub y_max: i32,
    pub z_max: i32,
}

impl SpriteBounds {
    pub const fn new(
        x_min: i32,
        y_min: i32,
        z_min: i32,
        x_max: i32,
        y_max: i32,
        z_max: i32,
    ) -> Self {
        Self {
            x_min,
            y_min,
            z_min,
            x_max,
            y_max,
            z_max,
        }
    }

    /// Construct bounds from anchor point and size extent (dx, dy, dz).
    pub const fn from_extent(x: i32, y: i32, z: i32, dx: i32, dy: i32, dz: i32) -> Self {
        Self {
            x_min: x,
            y_min: y,
            z_min: z,
            x_max: x + dx - 1,
            y_max: y + dy - 1,
            z_max: z + dz - 1,
        }
    }

    /// Check if two 3D bounding boxes overlap in all three spatial dimensions.
    #[inline]
    pub fn overlaps(&self, other: &Self) -> bool {
        self.x_min <= other.x_max
            && self.x_max >= other.x_min
            && self.y_min <= other.y_max
            && self.y_max >= other.y_min
            && self.z_min <= other.z_max
            && self.z_max >= other.z_min
    }
}

/// A sortable visual entity with a 3D isometric bounding box and 2D projected screen coordinates.
/// Replicates `ParentSpriteToDraw` in OpenTTD `src/viewport_sprite_sorter.h`.
#[derive(Debug, Clone)]
pub struct ParentSprite {
    pub bounds: SpriteBounds,
    /// Projected 2D screen anchor point
    pub screen_x: i32,
    pub screen_y: i32,
    /// Sprite to draw from atlas
    pub sprite_id: SpriteId,
    /// Optional child sprites drawn relative to this parent (e.g. roof highlights, smoke puffs)
    pub children: Vec<ChildSprite>,
    /// Internal ordering marker used by topological sorter
    pub(crate) order: u32,
}

impl ParentSprite {
    pub fn new(bounds: SpriteBounds, screen_x: i32, screen_y: i32, sprite_id: SpriteId) -> Self {
        Self {
            bounds,
            screen_x,
            screen_y,
            sprite_id,
            children: Vec::new(),
            order: 0,
        }
    }

    pub fn with_child(mut self, child: ChildSprite) -> Self {
        self.children.push(child);
        self
    }
}

/// Child sprite drawn relative to its parent's screen origin.
#[derive(Debug, Clone)]
pub struct ChildSprite {
    pub offset_x: i32,
    pub offset_y: i32,
    pub sprite_id: SpriteId,
}

impl ChildSprite {
    pub const fn new(offset_x: i32, offset_y: i32, sprite_id: SpriteId) -> Self {
        Self {
            offset_x,
            offset_y,
            sprite_id,
        }
    }
}

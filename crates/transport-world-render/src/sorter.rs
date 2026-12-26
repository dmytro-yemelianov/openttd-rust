use crate::bbox::ParentSprite;

const ORDER_COMPARED: u32 = u32::MAX;
const ORDER_RETURNED: u32 = u32::MAX - 1;

/// 3D Isometric Topological Sprite Sorter.
/// Replicates OpenTTD's `ViewportSortParentSprites` from `src/viewport.cpp`.
///
/// Unlike naive 2D Manhattan depth sorting, this algorithm models every sprite as a 3D
/// axis-aligned bounding box and resolves occlusion conflicts using a topological DAG,
/// preventing visual clipping for tall buildings, bridges, and overlapping vehicles.
pub fn sort_parent_sprites(sprites: &mut [ParentSprite]) {
    let n = sprites.len();
    if n < 2 {
        return;
    }

    // Initial coarse sort by x_min + y_min (background to foreground)
    sprites.sort_by(|a, b| {
        let sum_a = a.bounds.x_min + a.bounds.y_min;
        let sum_b = b.bounds.x_min + b.bounds.y_min;
        sum_a.cmp(&sum_b)
    });

    // Indices into `sprites`
    let mut sprite_order: Vec<usize> = Vec::with_capacity(n * 2);
    let mut next_order: u32 = 0;

    for (idx, s) in sprites.iter_mut().enumerate().rev() {
        s.order = next_order;
        next_order += 1;
        sprite_order.push(idx);
    }

    let mut output: Vec<usize> = Vec::with_capacity(n);
    let mut preceding: Vec<usize> = Vec::new();

    // Loop bounds safety counter to prevent any cyclic infinite loop
    let mut iteration = 0;
    let max_iterations = n * n + 1000;

    while let Some(s_idx) = sprite_order.pop() {
        iteration += 1;
        if iteration > max_iterations {
            // Safety break for unexpected cycle; append remaining unreturned sprites
            for (idx, s) in sprites.iter().enumerate() {
                if s.order != ORDER_RETURNED {
                    output.push(idx);
                }
            }
            break;
        }

        let s_order = sprites[s_idx].order;
        if s_order == ORDER_RETURNED {
            continue;
        }
        if s_order == ORDER_COMPARED {
            output.push(s_idx);
            sprites[s_idx].order = ORDER_RETURNED;
            continue;
        }

        preceding.clear();
        let s_b = sprites[s_idx].bounds;
        let s_sum = s_b.x_max.max(s_b.x_min) + s_b.y_max.max(s_b.y_min);

        for (p_idx, p_sprite) in sprites.iter().enumerate() {
            if p_idx == s_idx || p_sprite.order == ORDER_RETURNED {
                continue;
            }

            let p_b = p_sprite.bounds;
            if p_b.x_min + p_b.y_min > s_sum {
                continue;
            }

            // Upstream bounding box overlap condition (src/viewport.cpp:1645)
            if s_b.x_max < p_b.x_min || s_b.y_max < p_b.y_min || s_b.z_max < p_b.z_min {
                continue;
            }

            if s_b.x_min <= p_b.x_max && s_b.y_min <= p_b.y_max && s_b.z_min <= p_b.z_max {
                let s_total = s_b.x_min + s_b.x_max + s_b.y_min + s_b.y_max + s_b.z_min + s_b.z_max;
                let p_total = p_b.x_min + p_b.x_max + p_b.y_min + p_b.y_max + p_b.z_min + p_b.z_max;
                if s_total <= p_total {
                    continue;
                }
            }

            preceding.push(p_idx);
        }

        if preceding.is_empty() {
            output.push(s_idx);
            sprites[s_idx].order = ORDER_RETURNED;
            continue;
        }

        // Single preceding sprite optimization (src/viewport.cpp:1673)
        if preceding.len() == 1 {
            let p_idx = preceding[0];
            let p_b = sprites[p_idx].bounds;
            if p_b.x_max <= s_b.x_max && p_b.y_max <= s_b.y_max && p_b.z_max <= s_b.z_max {
                sprites[p_idx].order = ORDER_RETURNED;
                sprites[s_idx].order = ORDER_RETURNED;
                output.push(p_idx);
                output.push(s_idx);
                continue;
            }
        }

        // Sort preceding sprites by order descending
        preceding.sort_by(|&a, &b| sprites[b].order.cmp(&sprites[a].order));

        sprites[s_idx].order = ORDER_COMPARED;
        sprite_order.push(s_idx);

        for &p_idx in &preceding {
            sprites[p_idx].order = next_order;
            next_order += 1;
            sprite_order.push(p_idx);
        }
    }

    // Rearrange `sprites` in the computed topological output order
    let mut permuted: Vec<Option<ParentSprite>> = sprites.iter_mut().map(|s| Some(s.clone())).collect();
    for (i, &idx) in output.iter().enumerate() {
        if i < sprites.len() {
            if let Some(s) = permuted[idx].take() {
                sprites[i] = s;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bbox::SpriteBounds;
    use transport_render::backend::SpriteId;
    use transport_types::enum_::TileKind;

    #[test]
    fn test_topological_sort_non_overlapping_order() {
        let mut sprites = vec![
            ParentSprite::new(
                SpriteBounds::from_extent(32, 32, 0, 16, 16, 8),
                100,
                100,
                SpriteId::Terrain(TileKind::Grass),
            ),
            ParentSprite::new(
                SpriteBounds::from_extent(0, 0, 0, 16, 16, 8),
                0,
                0,
                SpriteId::Terrain(TileKind::Grass),
            ),
            ParentSprite::new(
                SpriteBounds::from_extent(16, 16, 0, 16, 16, 8),
                50,
                50,
                SpriteId::Terrain(TileKind::Grass),
            ),
        ];

        sort_parent_sprites(&mut sprites);

        assert_eq!(sprites[0].bounds.x_min, 0);
        assert_eq!(sprites[1].bounds.x_min, 16);
        assert_eq!(sprites[2].bounds.x_min, 32);
    }

    #[test]
    fn test_tall_building_and_foreground_vehicle_overlap() {
        // Sprite A: Tall building at (0, 0) with height 32 (dz = 32)
        let building = ParentSprite::new(
            SpriteBounds::from_extent(0, 0, 0, 16, 16, 32),
            50,
            50,
            SpriteId::Terrain(TileKind::House),
        );
        // Sprite B: Flat vehicle in front at (16, 16) with height 8 (dz = 8)
        let vehicle = ParentSprite::new(
            SpriteBounds::from_extent(16, 16, 0, 16, 16, 8),
            70,
            70,
            SpriteId::Terrain(TileKind::Station),
        );

        let mut sprites = vec![vehicle, building];
        sort_parent_sprites(&mut sprites);

        // Building at (0, 0) must be drawn before vehicle at (16, 16)
        assert_eq!(sprites[0].bounds.x_min, 0);
        assert_eq!(sprites[1].bounds.x_min, 16);
    }
}

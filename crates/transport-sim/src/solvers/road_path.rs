use std::cmp::Reverse;
use std::collections::BinaryHeap;
use transport_types::{RoadBorder, RoadType, TileIndex};
use transport_world::Map;

/// Result of a road pathfinding search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RoadPathResult {
    /// Complete sequence of tile waypoints from origin to destination.
    Found(Vec<TileIndex>),
    /// Destination is unreachable via connected road network.
    Unreachable,
    /// Search exceeded node expansion budget.
    BudgetExceeded,
}

/// Deterministic A* pathfinder for road vehicles on road networks.
#[derive(Debug, Clone)]
pub struct RoadPathSolver {
    pub max_expansions: usize,
    pub turn_penalty: u32,
}

impl Default for RoadPathSolver {
    fn default() -> Self {
        Self::new(2048, 5)
    }
}

impl RoadPathSolver {
    pub fn new(max_expansions: usize, turn_penalty: u32) -> Self {
        Self {
            max_expansions,
            turn_penalty,
        }
    }

    /// Manhattan distance heuristic between two tiles.
    #[inline]
    pub fn manhattan(a: TileIndex, b: TileIndex) -> u32 {
        ((a.x as i32 - b.x as i32).abs() + (a.y as i32 - b.y as i32).abs()) as u32
    }

    /// Find a path from `start_tile` to `dest_tile`.
    pub fn find_path(
        &self,
        map: &Map,
        start_tile: TileIndex,
        dest_tile: TileIndex,
    ) -> RoadPathResult {
        self.find_path_directed(map, start_tile, None, dest_tile)
    }

    /// Find a path from `start_tile` to `dest_tile` with an optional initial heading/exit border.
    pub fn find_path_directed(
        &self,
        map: &Map,
        start_tile: TileIndex,
        initial_exit: Option<RoadBorder>,
        dest_tile: TileIndex,
    ) -> RoadPathResult {
        if start_tile == dest_tile {
            return RoadPathResult::Found(vec![start_tile]);
        }

        let start_info = match map.get_road_info(start_tile) {
            Some(info) if !info.road_bits.is_empty() => info,
            _ => return RoadPathResult::Unreachable,
        };

        // Priority queue storing (Reverse(f_score), cost, cur_tile, cur_exit, path)
        let mut open_set = BinaryHeap::new();
        let mut visited = std::collections::BTreeSet::new();

        let candidate_exits = match initial_exit {
            Some(exit) if start_info.road_bits.contains_border(exit) => vec![exit],
            _ => start_info.road_bits.borders(),
        };

        for exit in candidate_exits {
            let h = Self::manhattan(start_tile, dest_tile) * 8;
            open_set.push((
                Reverse(h),
                0u32,
                start_tile,
                exit,
                vec![start_tile],
            ));
            visited.insert((start_tile, exit));
        }

        let mut expansions = 0;

        while let Some((_, cost, cur_tile, cur_exit, cur_path)) = open_set.pop() {
            if cur_tile == dest_tile {
                return RoadPathResult::Found(cur_path);
            }

            expansions += 1;
            if expansions >= self.max_expansions {
                return RoadPathResult::BudgetExceeded;
            }

            // Neighbor across cur_exit
            let (dx, dy) = cur_exit.neighbor_delta();
            let nx = cur_tile.x as i32 + dx as i32;
            let ny = cur_tile.y as i32 + dy as i32;

            if nx < 0
                || ny < 0
                || nx >= map.size().width as i32
                || ny >= map.size().height as i32
            {
                continue;
            }

            let next_tile = TileIndex::new(nx as u16, ny as u16);
            let entry_border = cur_exit.opposite();

            let next_info = match map.get_road_info(next_tile) {
                Some(info) if info.road_bits.contains_border(entry_border) => info,
                _ => continue,
            };

            for next_exit in next_info.road_bits.exits_from(entry_border) {
                if visited.contains(&(next_tile, next_exit)) {
                    continue;
                }
                visited.insert((next_tile, next_exit));

                let base_cost = match next_info.road_type {
                    RoadType::Highway => 6,
                    RoadType::Paved => 8,
                    RoadType::Standard => 10,
                };

                let turn_cost = if next_exit == entry_border {
                    50 // Dead-end turnaround penalty
                } else if next_exit != cur_exit {
                    self.turn_penalty // Corner or 90-degree turn
                } else {
                    0 // Straight motion
                };

                let next_cost = cost + base_cost + turn_cost;
                let h = Self::manhattan(next_tile, dest_tile) * 8;
                let f = next_cost + h;

                let mut next_path = cur_path.clone();
                next_path.push(next_tile);

                open_set.push((
                    Reverse(f),
                    next_cost,
                    next_tile,
                    next_exit,
                    next_path,
                ));
            }
        }

        RoadPathResult::Unreachable
    }
}

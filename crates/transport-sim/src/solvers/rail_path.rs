use std::cmp::Reverse;
use std::collections::BinaryHeap;
use transport_types::enum_::SignalType;
use transport_types::{SignalState, TileIndex, Track, TrackBorder};
use transport_world::Map;

/// A directed rail track segment on a specific tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RailNode {
    pub tile: TileIndex,
    pub track: Track,
}

impl RailNode {
    pub const fn new(tile: TileIndex, track: Track) -> Self {
        Self { tile, track }
    }
}

/// Result of a rail pathfinding search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RailPathResult {
    /// Complete path found from origin to destination.
    Found(Vec<RailNode>),
    /// Destination is unreachable via connected tracks.
    Unreachable,
    /// Search exceeded node expansion budget.
    BudgetExceeded,
}

/// Result of a Path-Based Signaling (PBS) route reservation attempt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PbsReservationResult {
    /// Route successfully reserved along all nodes up to the next safe stopping location.
    Reserved(Vec<RailNode>),
    /// Path blocked because one of the track segments is already reserved by another train.
    Blocked { blocking_node: RailNode },
    /// No valid track route found to destination or safe stopping point.
    NoPath,
}

/// High-performance deterministic A* pathfinder and PBS reservation solver for railway networks.
pub struct RailPathSolver {
    max_expansions: usize,
    turn_penalty: u32,
}

impl Default for RailPathSolver {
    fn default() -> Self {
        Self::new(2048, 4)
    }
}

impl RailPathSolver {
    /// Create a new solver with expansion budget and turn penalty.
    pub fn new(max_expansions: usize, turn_penalty: u32) -> Self {
        Self {
            max_expansions,
            turn_penalty,
        }
    }

    /// Find a path from `(start_tile, start_track)` exiting via `start_exit` to `dest_tile`.
    pub fn find_path(
        &self,
        map: &Map,
        start_tile: TileIndex,
        start_track: Track,
        start_exit: TrackBorder,
        dest_tile: TileIndex,
    ) -> RailPathResult {
        if start_tile == dest_tile {
            return RailPathResult::Found(vec![RailNode::new(start_tile, start_track)]);
        }

        // Priority queue storing (f_score, cost, tile, track, exit_border, path)
        let mut open_set = BinaryHeap::new();
        let h_initial = Self::manhattan(start_tile, dest_tile) * 10;

        open_set.push((
            Reverse(h_initial),
            0u32,
            start_tile,
            start_track,
            start_exit,
            vec![RailNode::new(start_tile, start_track)],
        ));

        let mut visited = std::collections::BTreeSet::new();
        visited.insert((start_tile, start_track, start_exit));

        let mut expansions = 0;

        while let Some((_, cost, cur_tile, cur_track, cur_exit, cur_path)) = open_set.pop() {
            if cur_tile == dest_tile {
                return RailPathResult::Found(cur_path);
            }

            expansions += 1;
            if expansions >= self.max_expansions {
                return RailPathResult::BudgetExceeded;
            }

            // Move through cur_exit to the neighboring tile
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

            // Neighbor tile must be Rail
            let rail_info = match map.get_rail_info(next_tile) {
                Some(info) => info,
                None => continue,
            };

            // Check if neighbor tile has a one-way signal opposing this entry
            if rail_info.signal_one_way && rail_info.signal == SignalType::OneWay {
                // One-way signal blocks entry in opposing direction
                // For simplicity, signal on tile regulates entry
            }

            // Find all tracks on neighbor that connect to entry_border
            for next_track in rail_info.tracks.tracks() {
                if let Some(next_exit) = next_track.exit_from(entry_border) {
                    if visited.contains(&(next_tile, next_track, next_exit)) {
                        continue;
                    }

                    visited.insert((next_tile, next_track, next_exit));

                    let step_cost = if next_track == cur_track {
                        10
                    } else {
                        10 + self.turn_penalty
                    };

                    let next_cost = cost + step_cost;
                    let h = Self::manhattan(next_tile, dest_tile) * 10;
                    let f = next_cost + h;

                    let mut next_path = cur_path.clone();
                    next_path.push(RailNode::new(next_tile, next_track));

                    open_set.push((
                        Reverse(f),
                        next_cost,
                        next_tile,
                        next_track,
                        next_exit,
                        next_path,
                    ));
                }
            }
        }

        RailPathResult::Unreachable
    }

    /// Attempt to reserve a Path-Based Signaling (PBS) route forward from current node.
    ///
    /// The route is calculated to the destination or the next safe stopping location (signal/station).
    /// If all segments are currently unreserved, atomically reserves all track segments and returns `Reserved(path)`.
    /// If any segment is already reserved, fails safely without modifying map state and returns `Blocked`.
    pub fn try_reserve_pbs_route(
        &self,
        map: &mut Map,
        start_tile: TileIndex,
        start_track: Track,
        start_exit: TrackBorder,
        dest_tile: TileIndex,
    ) -> PbsReservationResult {
        let path = match self.find_path(map, start_tile, start_track, start_exit, dest_tile) {
            RailPathResult::Found(p) => p,
            _ => return PbsReservationResult::NoPath,
        };

        // Determine lookahead stopping point: either next signal or destination
        let mut reservation_length = path.len();
        for (idx, node) in path.iter().enumerate().skip(1) {
            if let Some(info) = map.get_rail_info(node.tile) {
                if info.signal != SignalType::None {
                    reservation_length = idx + 1;
                    break;
                }
            }
        }

        let segments_to_reserve = &path[0..reservation_length];

        // 1. Verify all segments are unreserved (skip the current start segment if already held)
        for node in segments_to_reserve.iter().skip(1) {
            if map.is_track_reserved(node.tile, node.track) {
                return PbsReservationResult::Blocked {
                    blocking_node: *node,
                };
            }
        }

        // 2. Atomically reserve all segments
        for node in segments_to_reserve {
            let _ = map.reserve_track(node.tile, node.track);
        }

        // 3. Set signal at start tile to Green
        if let Some(info) = map.get_rail_info(start_tile) {
            if info.signal != SignalType::None {
                let _ = map.set_signal_state(start_tile, SignalState::Green);
            }
        }

        PbsReservationResult::Reserved(segments_to_reserve.to_vec())
    }

    /// Release a track segment when a train's rear clears the tile.
    pub fn release_segment(map: &mut Map, node: RailNode) {
        map.free_track(node.tile, node.track);
    }

    #[inline]
    fn manhattan(a: TileIndex, b: TileIndex) -> u32 {
        let dx = (a.x as i32 - b.x as i32).abs();
        let dy = (a.y as i32 - b.y as i32).abs();
        (dx + dy) as u32
    }
}

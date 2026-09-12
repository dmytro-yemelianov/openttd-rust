use serde::{Deserialize, Serialize};
use transport_types::{
    BridgeAxis, BridgeID, BridgeType, CompanyID, TileIndex, TransportMode, TunnelID,
};

/// An elevated bridge structure spanning across a body of water, valley, or infrastructure.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeSpan {
    pub id: BridgeID,
    pub company_id: CompanyID,
    pub transport_mode: TransportMode,
    pub bridge_type: BridgeType,
    pub axis: BridgeAxis,
    pub start_tile: TileIndex,
    pub end_tile: TileIndex,
    pub length: u16,
    pub height: u8,
}

impl BridgeSpan {
    pub fn new(
        id: BridgeID,
        company_id: CompanyID,
        transport_mode: TransportMode,
        bridge_type: BridgeType,
        start_tile: TileIndex,
        end_tile: TileIndex,
        height: u8,
    ) -> Result<Self, &'static str> {
        let axis = if start_tile.y == end_tile.y && start_tile.x != end_tile.x {
            BridgeAxis::AxisX
        } else if start_tile.x == end_tile.x && start_tile.y != end_tile.y {
            BridgeAxis::AxisY
        } else {
            return Err("Bridge endpoints must be collinear along X or Y axis");
        };

        let length = match axis {
            BridgeAxis::AxisX => (end_tile.x as i32 - start_tile.x as i32).unsigned_abs() as u16,
            BridgeAxis::AxisY => (end_tile.y as i32 - start_tile.y as i32).unsigned_abs() as u16,
        };

        if length < bridge_type.min_span() {
            return Err("Bridge span length is less than minimum allowed for bridge type");
        }
        if length > bridge_type.max_span() {
            return Err("Bridge span length exceeds maximum allowed for bridge type");
        }

        // Ensure canonical ordering: start has lower coordinate than end
        let (canonical_start, canonical_end) = match axis {
            BridgeAxis::AxisX => {
                if start_tile.x <= end_tile.x {
                    (start_tile, end_tile)
                } else {
                    (end_tile, start_tile)
                }
            }
            BridgeAxis::AxisY => {
                if start_tile.y <= end_tile.y {
                    (start_tile, end_tile)
                } else {
                    (end_tile, start_tile)
                }
            }
        };

        Ok(Self {
            id,
            company_id,
            transport_mode,
            bridge_type,
            axis,
            start_tile: canonical_start,
            end_tile: canonical_end,
            length,
            height,
        })
    }

    /// All tiles occupied by the bridge span from ramp start to ramp end inclusive.
    pub fn tiles(&self) -> Vec<TileIndex> {
        let mut list = Vec::with_capacity(self.length as usize + 1);
        match self.axis {
            BridgeAxis::AxisX => {
                for x in self.start_tile.x..=self.end_tile.x {
                    list.push(TileIndex::new(x, self.start_tile.y));
                }
            }
            BridgeAxis::AxisY => {
                for y in self.start_tile.y..=self.end_tile.y {
                    list.push(TileIndex::new(self.start_tile.x, y));
                }
            }
        }
        list
    }

    /// Alias for `tiles()`.
    pub fn all_tiles(&self) -> Vec<TileIndex> {
        self.tiles()
    }

    /// True if the tile is an intermediate span tile (not a ramp end).
    pub fn is_intermediate(&self, tile: TileIndex) -> bool {
        match self.axis {
            BridgeAxis::AxisX => {
                tile.y == self.start_tile.y
                    && tile.x > self.start_tile.x
                    && tile.x < self.end_tile.x
            }
            BridgeAxis::AxisY => {
                tile.x == self.start_tile.x
                    && tile.y > self.start_tile.y
                    && tile.y < self.end_tile.y
            }
        }
    }
}

/// A subterranean tunnel bore through elevated terrain connecting two opposing portals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tunnel {
    pub id: TunnelID,
    pub company_id: CompanyID,
    pub transport_mode: TransportMode,
    pub axis: BridgeAxis,
    pub start_portal: TileIndex,
    pub end_portal: TileIndex,
    pub length: u16,
    pub elevation: u8,
}

impl Tunnel {
    pub fn new(
        id: TunnelID,
        company_id: CompanyID,
        transport_mode: TransportMode,
        start_portal: TileIndex,
        end_portal: TileIndex,
        elevation: u8,
    ) -> Result<Self, &'static str> {
        let axis = if start_portal.y == end_portal.y && start_portal.x != end_portal.x {
            BridgeAxis::AxisX
        } else if start_portal.x == end_portal.x && start_portal.y != end_portal.y {
            BridgeAxis::AxisY
        } else {
            return Err("Tunnel portals must be collinear along X or Y axis");
        };

        let length = match axis {
            BridgeAxis::AxisX => (end_portal.x as i32 - start_portal.x as i32).unsigned_abs() as u16,
            BridgeAxis::AxisY => (end_portal.y as i32 - start_portal.y as i32).unsigned_abs() as u16,
        };

        if length < 1 {
            return Err("Tunnel length must be at least 1 intermediate tile");
        }

        let (canonical_start, canonical_end) = match axis {
            BridgeAxis::AxisX => {
                if start_portal.x <= end_portal.x {
                    (start_portal, end_portal)
                } else {
                    (end_portal, start_portal)
                }
            }
            BridgeAxis::AxisY => {
                if start_portal.y <= end_portal.y {
                    (start_portal, end_portal)
                } else {
                    (end_portal, start_portal)
                }
            }
        };

        Ok(Self {
            id,
            company_id,
            transport_mode,
            axis,
            start_portal: canonical_start,
            end_portal: canonical_end,
            length,
            elevation,
        })
    }

    /// All subterranean tiles traversed between portals.
    pub fn subterranean_tiles(&self) -> Vec<TileIndex> {
        let mut list = Vec::with_capacity((self.length as usize).saturating_sub(1));
        match self.axis {
            BridgeAxis::AxisX => {
                for x in (self.start_portal.x + 1)..self.end_portal.x {
                    list.push(TileIndex::new(x, self.start_portal.y));
                }
            }
            BridgeAxis::AxisY => {
                for y in (self.start_portal.y + 1)..self.end_portal.y {
                    list.push(TileIndex::new(self.start_portal.x, y));
                }
            }
        }
        list
    }

    /// All tiles occupied by the tunnel including portals and subterranean span.
    pub fn all_tiles(&self) -> Vec<TileIndex> {
        let mut list = Vec::with_capacity(self.length as usize + 1);
        match self.axis {
            BridgeAxis::AxisX => {
                for x in self.start_portal.x..=self.end_portal.x {
                    list.push(TileIndex::new(x, self.start_portal.y));
                }
            }
            BridgeAxis::AxisY => {
                for y in self.start_portal.y..=self.end_portal.y {
                    list.push(TileIndex::new(self.start_portal.x, y));
                }
            }
        }
        list
    }
}

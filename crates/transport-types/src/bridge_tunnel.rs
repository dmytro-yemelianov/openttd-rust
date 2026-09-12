use serde::{Deserialize, Serialize};
use crate::id::{BridgeID, TunnelID};
use crate::unit::Money;

/// Transport mode crossing a bridge or tunnel.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TransportMode {
    Rail,
    Road,
}

impl TransportMode {
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Rail => 0,
            Self::Road => 1,
        }
    }

    pub const fn from_u8(val: u8) -> Self {
        match val {
            1 => Self::Road,
            _ => Self::Rail,
        }
    }
}

/// Principal coordinate alignment of a bridge span or tunnel bore.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BridgeAxis {
    /// Along X axis (North-West <-> South-East)
    AxisX,
    /// Along Y axis (North-East <-> South-West)
    AxisY,
}

impl BridgeAxis {
    pub const fn to_u8(self) -> u8 {
        match self {
            Self::AxisX => 0,
            Self::AxisY => 1,
        }
    }

    pub const fn from_u8(val: u8) -> Self {
        match val {
            1 => Self::AxisY,
            _ => Self::AxisX,
        }
    }
}

/// Engineering structural specification of a bridge.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BridgeType {
    /// Low-cost wooden trestle bridge for rural tracks and roads
    Wooden,
    /// Medium-speed steel girder lattice bridge
    SteelGirder,
    /// Long-span heavy suspension bridge for wide straits and valleys
    Suspension,
    /// Futuristic tubular silicon high-speed sealed viaduct
    TubularSilicon,
}

impl BridgeType {
    pub const ALL: [Self; 4] = [
        Self::Wooden,
        Self::SteelGirder,
        Self::Suspension,
        Self::TubularSilicon,
    ];

    pub const fn to_u8(self) -> u8 {
        match self {
            Self::Wooden => 0,
            Self::SteelGirder => 1,
            Self::Suspension => 2,
            Self::TubularSilicon => 3,
        }
    }

    pub const fn from_u8(val: u8) -> Self {
        match val {
            0 => Self::Wooden,
            1 => Self::SteelGirder,
            2 => Self::Suspension,
            _ => Self::TubularSilicon,
        }
    }

    /// Maximum safe crossing speed in km/h.
    pub const fn max_speed_kmh(self) -> u16 {
        match self {
            Self::Wooden => 48,
            Self::SteelGirder => 112,
            Self::Suspension => 240,
            Self::TubularSilicon => 360,
        }
    }

    /// Base construction cost per tile spanned.
    pub const fn cost_per_tile(self) -> Money {
        match self {
            Self::Wooden => Money(150),
            Self::SteelGirder => Money(350),
            Self::Suspension => Money(900),
            Self::TubularSilicon => Money(2200),
        }
    }

    /// Maximum allowable span in tiles between ramp heads.
    pub const fn max_span(self) -> u16 {
        match self {
            Self::Wooden => 6,
            Self::SteelGirder => 16,
            Self::Suspension => 32,
            Self::TubularSilicon => 64,
        }
    }

    /// Minimum allowable span in tiles between ramp heads.
    pub const fn min_span(self) -> u16 {
        match self {
            Self::Wooden => 2,
            Self::SteelGirder => 2,
            Self::Suspension => 3,
            Self::TubularSilicon => 4,
        }
    }
}

/// Piece type along an elevated bridge span.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BridgePiece {
    RampStart,
    Middle,
    RampEnd,
}

/// Portal role of a subterranean tunnel entrance/exit.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TunnelPortal {
    Entrance,
    Exit,
}

/// Unified classification of a tile participating in a bridge or tunnel structure.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TunnelBridgePiece {
    Bridge(BridgePiece),
    Tunnel(TunnelPortal),
}

/// Bit-packed layout stored in `TileExtension.data` for `TileKind::TunnelBridge`.
///
/// Bit Layout (32 bits):
/// - Bit 0: `is_tunnel` (0 = bridge, 1 = tunnel)
/// - Bit 1: `transport_mode` (0 = Rail, 1 = Road)
/// - Bit 2: `axis` (0 = AxisX, 1 = AxisY)
/// - Bits 3..5: `piece` (0=RampStart, 1=Middle, 2=RampEnd, 3=PortalEntrance, 4=PortalExit)
/// - Bits 6..8: `bridge_type` (0..3)
/// - Bits 9..24: `span_id + 1` (16 bits)
/// - Bits 25..31: `height` (7 bits: 0..127)
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TunnelBridgeTileInfo {
    pub is_tunnel: bool,
    pub transport_mode: TransportMode,
    pub axis: BridgeAxis,
    pub piece: TunnelBridgePiece,
    pub bridge_type: BridgeType,
    pub span_id: Option<u32>,
    pub height: u8,
}

impl TunnelBridgeTileInfo {
    pub fn new_bridge(
        transport_mode: TransportMode,
        axis: BridgeAxis,
        piece: BridgePiece,
        bridge_type: BridgeType,
        bridge_id: Option<BridgeID>,
        height: u8,
    ) -> Self {
        Self {
            is_tunnel: false,
            transport_mode,
            axis,
            piece: TunnelBridgePiece::Bridge(piece),
            bridge_type,
            span_id: bridge_id.map(|id| id.0),
            height,
        }
    }

    pub fn new_tunnel(
        transport_mode: TransportMode,
        axis: BridgeAxis,
        portal: TunnelPortal,
        tunnel_id: Option<TunnelID>,
        height: u8,
    ) -> Self {
        Self {
            is_tunnel: true,
            transport_mode,
            axis,
            piece: TunnelBridgePiece::Tunnel(portal),
            bridge_type: BridgeType::Wooden,
            span_id: tunnel_id.map(|id| id.0),
            height,
        }
    }

    pub fn encode(&self) -> u32 {
        let mut data = if self.is_tunnel { 1u32 } else { 0u32 };
        data |= (self.transport_mode.to_u8() as u32) << 1;
        data |= (self.axis.to_u8() as u32) << 2;

        let piece_code: u32 = match self.piece {
            TunnelBridgePiece::Bridge(BridgePiece::RampStart) => 0,
            TunnelBridgePiece::Bridge(BridgePiece::Middle) => 1,
            TunnelBridgePiece::Bridge(BridgePiece::RampEnd) => 2,
            TunnelBridgePiece::Tunnel(TunnelPortal::Entrance) => 3,
            TunnelBridgePiece::Tunnel(TunnelPortal::Exit) => 4,
        };
        data |= (piece_code & 0x07) << 3;
        data |= ((self.bridge_type.to_u8() as u32) & 0x07) << 6;

        if let Some(id) = self.span_id {
            let id_num = (id + 1) & 0xFFFF;
            data |= id_num << 9;
        }

        data |= ((self.height as u32) & 0x7F) << 25;
        data
    }

    pub fn decode(data: u32) -> Self {
        let is_tunnel = (data & 0x01) != 0;
        let transport_mode = TransportMode::from_u8(((data >> 1) & 0x01) as u8);
        let axis = BridgeAxis::from_u8(((data >> 2) & 0x01) as u8);

        let piece = match (data >> 3) & 0x07 {
            0 => TunnelBridgePiece::Bridge(BridgePiece::RampStart),
            1 => TunnelBridgePiece::Bridge(BridgePiece::Middle),
            2 => TunnelBridgePiece::Bridge(BridgePiece::RampEnd),
            3 => TunnelBridgePiece::Tunnel(TunnelPortal::Entrance),
            _ => TunnelBridgePiece::Tunnel(TunnelPortal::Exit),
        };

        let bridge_type = BridgeType::from_u8(((data >> 6) & 0x07) as u8);

        let id_raw = (data >> 9) & 0xFFFF;
        let span_id = if id_raw > 0 { Some(id_raw - 1) } else { None };

        let height = ((data >> 25) & 0x7F) as u8;

        Self {
            is_tunnel,
            transport_mode,
            axis,
            piece,
            bridge_type,
            span_id,
            height,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bridge_tile_info_roundtrip() {
        let info = TunnelBridgeTileInfo::new_bridge(
            TransportMode::Rail,
            BridgeAxis::AxisX,
            BridgePiece::RampStart,
            BridgeType::SteelGirder,
            Some(BridgeID(42)),
            5,
        );

        let encoded = info.encode();
        let decoded = TunnelBridgeTileInfo::decode(encoded);
        assert_eq!(info, decoded);
    }

    #[test]
    fn test_tunnel_tile_info_roundtrip() {
        let info = TunnelBridgeTileInfo::new_tunnel(
            TransportMode::Road,
            BridgeAxis::AxisY,
            TunnelPortal::Entrance,
            Some(TunnelID(108)),
            3,
        );

        let encoded = info.encode();
        let decoded = TunnelBridgeTileInfo::decode(encoded);
        assert_eq!(info, decoded);
    }
}

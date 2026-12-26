//! Cargo packet model.
//!
//! The model itself lives in `transport-world` so that `Vehicle` can hold it.
//! These re-exports keep `transport_sim::{CargoPacket, CargoPacketQueue}`
//! working for existing call sites and tests.

pub use transport_world::cargo_packet::{CargoPacket, CargoPacketError, CargoPacketQueue};

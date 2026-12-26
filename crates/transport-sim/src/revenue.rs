//! Shared cargo-delivery revenue calculation.
//!
//! Four live call sites unload a vehicle's cargo and pay for it:
//! `LogisticsDriver` (run through `Microkernel`, used by transport-api,
//! transport-orm and AI tests), `Simulator::handle_cargo_transfer` (used by
//! transport-cli, transport-wasm and most transport-sim tests),
//! `Command::UnloadCargo`'s handler in `Simulator::process_command_unified`,
//! and the `Microkernel` dispatcher's `TransferCargo` arm (`kernel/mod.rs`).
//! All four call [`cargo_delivery_revenue`] so an identical delivery always
//! pays an identical amount -- none has its own copy of the payment rule.

use std::collections::BTreeMap;
use transport_economy::{delivery_revenue, CargoPaymentParams};
use transport_types::unit::{CargoAmount, Money, Ticks};
use transport_types::{CargoType, StationID, TileIndex};
use transport_world::cargo_packet::CargoPacket;
use transport_world::Station;

/// Manhattan distance in tiles between two map positions.
pub fn manhattan_distance(a: TileIndex, b: TileIndex) -> u32 {
    let dx = (a.x as i32 - b.x as i32).unsigned_abs();
    let dy = (a.y as i32 - b.y as i32).unsigned_abs();
    dx + dy
}

/// Revenue for `amount` units of `cargo_type` unloaded at `dest_pos` on
/// `current_tick`, given the packets drained from the vehicle alongside its
/// cargo (the whole batch the vehicle was carrying, not pre-filtered by
/// type).
///
/// Computed per matching packet, using that packet's `source_station` (for
/// distance to `dest_pos`) and `loaded_at_tick` (for transit time); `amount`
/// remains authoritative for how many units are actually paid for. Units of
/// `amount` with no matching packet in `drained_packets` have travelled no
/// known distance and pay nothing. Never pays for more than `amount` units of
/// this cargo type, even if `drained_packets` overstates it.
pub fn cargo_delivery_revenue(
    drained_packets: &[CargoPacket],
    cargo_type: CargoType,
    amount: CargoAmount,
    dest_pos: TileIndex,
    current_tick: Ticks,
    stations: &BTreeMap<StationID, Station>,
) -> Money {
    let Some(cargo_params) = CargoPaymentParams::of(cargo_type) else {
        return Money::ZERO; // OpenTTD pays nothing for a cargo that does not exist
    };

    let mut revenue = Money(0);
    let mut accounted: u32 = 0;
    for packet in drained_packets.iter().filter(|p| p.cargo_type == cargo_type) {
        let remaining = amount.0.saturating_sub(accounted);
        if remaining == 0 {
            break;
        }
        let take = packet.count.min(remaining);
        let source_tile = stations
            .get(&packet.source_station)
            .and_then(|s| s.tiles.first().copied());
        let distance = source_tile
            .map(|from| manhattan_distance(from, dest_pos))
            .unwrap_or(0);
        let transit_ticks = current_tick.0.saturating_sub(packet.loaded_at_tick.0);
        revenue.0 = revenue
            .0
            .saturating_add(delivery_revenue(take, distance, transit_ticks, cargo_params).0);
        accounted = accounted.saturating_add(take);
    }

    revenue
}

#[cfg(test)]
mod tests {
    use super::*;
    use transport_types::{CargoPacketID, StationID};

    #[test]
    fn pays_zero_for_zero_amount() {
        let stations = BTreeMap::new();
        let revenue = cargo_delivery_revenue(
            &[],
            CargoType(0),
            CargoAmount(0),
            TileIndex::new(0, 0),
            Ticks(0),
            &stations,
        );
        assert_eq!(revenue, Money::ZERO);
    }

    #[test]
    fn units_without_a_packet_pay_nothing() {
        let stations = BTreeMap::new();
        // No packets at all: nothing says how far the units came.
        let fallback = cargo_delivery_revenue(
            &[],
            CargoType(0),
            CargoAmount(10),
            TileIndex::new(50, 50),
            Ticks(1000),
            &stations,
        );
        assert_eq!(fallback, Money::ZERO);

        // Same amount, but with a packet naming a real, distant, old load:
        // this must pay more than the fallback did.
        let mut stations_with_origin = BTreeMap::new();
        stations_with_origin.insert(
            StationID(1),
            Station::new(StationID(1), "Origin".into(), vec![TileIndex::new(0, 0)]),
        );
        let packets = vec![CargoPacket::new(
            CargoPacketID(1),
            CargoType(0),
            10,
            StationID(1),
            Ticks(10),
        )];
        let with_provenance = cargo_delivery_revenue(
            &packets,
            CargoType(0),
            CargoAmount(10),
            TileIndex::new(50, 50),
            Ticks(20),
            &stations_with_origin,
        );
        assert!(
            with_provenance > fallback,
            "a real 50-tile, 10-tick delivery should pay more than the \
             no-provenance fallback: {with_provenance:?} vs {fallback:?}"
        );
    }

    #[test]
    fn never_pays_for_more_than_the_amount_delivered() {
        let mut stations = BTreeMap::new();
        stations.insert(
            StationID(1),
            Station::new(StationID(1), "Origin".into(), vec![TileIndex::new(0, 0)]),
        );
        // The packet claims 100 units, but only 10 were actually unloaded
        // (`amount`): revenue must be capped at 10 units' worth, not 100.
        let packets = vec![CargoPacket::new(
            CargoPacketID(1),
            CargoType(0),
            100,
            StationID(1),
            Ticks(0),
        )];
        let capped = cargo_delivery_revenue(
            &packets,
            CargoType(0),
            CargoAmount(10),
            TileIndex::new(10, 0),
            Ticks(10),
            &stations,
        );
        let uncapped = cargo_delivery_revenue(
            &packets,
            CargoType(0),
            CargoAmount(100),
            TileIndex::new(10, 0),
            Ticks(10),
            &stations,
        );
        assert!(capped < uncapped);
    }
}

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
use transport_world::{Cargo, Station};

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
/// `amount` with no matching packet in `drained_packets` -- for example
/// cargo a test fixture seeded directly onto a vehicle, bypassing every
/// mutation site that maintains `packets` -- are paid via
/// `delivery_revenue(n, 0, 0, params)` (which still floors at
/// `MIN_DELIVERY_REVENUE`) rather than nothing. Never pays for more than
/// `amount` units of this cargo type, even if `drained_packets` overstates
/// it.
pub fn cargo_delivery_revenue(
    drained_packets: &[CargoPacket],
    cargo_type: CargoType,
    amount: CargoAmount,
    dest_pos: TileIndex,
    current_tick: Ticks,
    stations: &BTreeMap<StationID, Station>,
    cargo_types: &BTreeMap<CargoType, Cargo>,
) -> Money {
    let cargo_params = cargo_types
        .get(&cargo_type)
        .map(|c| CargoPaymentParams {
            payment_factor: c.payment_factor,
            payment_factor_percentage: c.payment_factor_percentage,
            penalty_factor: c.penalty_factor,
        })
        .unwrap_or(CargoPaymentParams {
            payment_factor: 0,
            payment_factor_percentage: 0,
            penalty_factor: 0,
        });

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

    if amount.0 > accounted {
        let uncovered = amount.0 - accounted;
        revenue.0 = revenue
            .0
            .saturating_add(delivery_revenue(uncovered, 0, 0, cargo_params).0);
    }

    revenue
}

#[cfg(test)]
mod tests {
    use super::*;
    use transport_types::{CargoPacketID, StationID};

    fn cargo_types_with_default(cargo_type: CargoType) -> BTreeMap<CargoType, Cargo> {
        let mut map = BTreeMap::new();
        map.insert(
            cargo_type,
            Cargo::new(
                cargo_type,
                "Test".to_string(),
                transport_types::enum_::CargoClass::Bulk,
            ),
        );
        map
    }

    #[test]
    fn pays_zero_for_zero_amount() {
        let stations = BTreeMap::new();
        let cargo_types = cargo_types_with_default(CargoType(0));
        let revenue = cargo_delivery_revenue(
            &[],
            CargoType(0),
            CargoAmount(0),
            TileIndex::new(0, 0),
            Ticks(0),
            &stations,
            &cargo_types,
        );
        assert_eq!(revenue, Money::ZERO);
    }

    #[test]
    fn falls_back_to_zero_distance_and_transit_when_no_packet_matches() {
        let stations = BTreeMap::new();
        let cargo_types = cargo_types_with_default(CargoType(0));
        // No packets at all: every unit is unaccounted-for and falls back.
        let fallback = cargo_delivery_revenue(
            &[],
            CargoType(0),
            CargoAmount(10),
            TileIndex::new(50, 50),
            Ticks(1000),
            &stations,
            &cargo_types,
        );
        assert!(fallback > Money::ZERO);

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
            &cargo_types,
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
        let cargo_types = cargo_types_with_default(CargoType(0));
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
            &cargo_types,
        );
        let uncapped = cargo_delivery_revenue(
            &packets,
            CargoType(0),
            CargoAmount(100),
            TileIndex::new(10, 0),
            Ticks(10),
            &stations,
            &cargo_types,
        );
        assert!(capped < uncapped);
    }
}

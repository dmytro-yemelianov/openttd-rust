//! Discrete CargoPacket tracking and zero-leakage conservation.
//!
//! Lives in `transport-world` (rather than `transport-sim`, where it
//! originated) so that `Vehicle` can hold packet provenance directly.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use transport_types::unit::{CargoAmount, Money, Ticks};
use transport_types::{CargoPacketID, CargoType, StationID};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CargoPacket {
    pub id: CargoPacketID,
    pub cargo_type: CargoType,
    pub count: u32,
    pub source_station: StationID,
    pub loaded_at_tick: Ticks,
    pub feeder_share: Money,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CargoPacketError {
    InvalidSplitCount { requested: u32, available: u32 },
    TypeMismatch { expected: CargoType, got: CargoType },
}

impl CargoPacket {
    /// Create a new CargoPacket with zero initial feeder share
    pub fn new(
        id: CargoPacketID,
        cargo_type: CargoType,
        count: u32,
        source_station: StationID,
        loaded_at_tick: Ticks,
    ) -> Self {
        Self {
            id,
            cargo_type,
            count,
            source_station,
            loaded_at_tick,
            feeder_share: Money(0),
        }
    }

    /// Create a new CargoPacket with an explicit feeder share
    pub fn with_feeder_share(
        id: CargoPacketID,
        cargo_type: CargoType,
        count: u32,
        source_station: StationID,
        loaded_at_tick: Ticks,
        feeder_share: Money,
    ) -> Self {
        Self {
            id,
            cargo_type,
            count,
            source_station,
            loaded_at_tick,
            feeder_share,
        }
    }

    /// Split the packet into two packets: one of size `n` and one of size `count - n`.
    /// Feeder share is partitioned with exact integer conservation ($F_1 + F_2 = F$).
    pub fn split(
        &self,
        n: u32,
        new_packet_id: CargoPacketID,
    ) -> Result<(CargoPacket, CargoPacket), CargoPacketError> {
        if n > self.count {
            return Err(CargoPacketError::InvalidSplitCount {
                requested: n,
                available: self.count,
            });
        }

        if self.count == 0 {
            let p1 = CargoPacket {
                id: self.id,
                cargo_type: self.cargo_type,
                count: 0,
                source_station: self.source_station,
                loaded_at_tick: self.loaded_at_tick,
                feeder_share: Money(0),
            };
            let p2 = CargoPacket {
                id: new_packet_id,
                cargo_type: self.cargo_type,
                count: 0,
                source_station: self.source_station,
                loaded_at_tick: self.loaded_at_tick,
                feeder_share: Money(0),
            };
            return Ok((p1, p2));
        }

        // Exact integer division for feeder share: remainder stays with the second packet
        let total_feeder = self.feeder_share.0;
        let f1 = (total_feeder as i128 * n as i128 / self.count as i128) as i64;
        let f2 = total_feeder - f1;

        let p1 = CargoPacket {
            id: self.id,
            cargo_type: self.cargo_type,
            count: n,
            source_station: self.source_station,
            loaded_at_tick: self.loaded_at_tick,
            feeder_share: Money(f1),
        };

        let p2 = CargoPacket {
            id: new_packet_id,
            cargo_type: self.cargo_type,
            count: self.count - n,
            source_station: self.source_station,
            loaded_at_tick: self.loaded_at_tick,
            feeder_share: Money(f2),
        };

        Ok((p1, p2))
    }

    /// Merge another packet into this one, strictly conserving count and total feeder share.
    /// The loaded_at_tick becomes the weighted average of both packets.
    pub fn merge(&mut self, other: CargoPacket) -> Result<(), CargoPacketError> {
        if self.cargo_type != other.cargo_type {
            return Err(CargoPacketError::TypeMismatch {
                expected: self.cargo_type,
                got: other.cargo_type,
            });
        }

        let total_count = self.count.saturating_add(other.count);
        if total_count > 0 {
            let weighted_tick = (self.loaded_at_tick.0 as u64 * self.count as u64
                + other.loaded_at_tick.0 as u64 * other.count as u64)
                / total_count as u64;
            self.loaded_at_tick = Ticks(weighted_tick as u32);
        }

        self.count = total_count;
        self.feeder_share = Money(self.feeder_share.0.saturating_add(other.feeder_share.0));
        Ok(())
    }
}

/// Deterministic FIFO queue of cargo packets
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct CargoPacketQueue {
    packets: VecDeque<CargoPacket>,
}

impl CargoPacketQueue {
    pub fn new() -> Self {
        Self {
            packets: VecDeque::new(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.packets.is_empty()
    }

    pub fn total_count(&self) -> u32 {
        self.packets.iter().map(|p| p.count).sum()
    }

    pub fn total_feeder_share(&self) -> Money {
        Money(self.packets.iter().map(|p| p.feeder_share.0).sum())
    }

    pub fn push(&mut self, packet: CargoPacket) {
        if packet.count > 0 {
            self.packets.push_back(packet);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = &CargoPacket> {
        self.packets.iter()
    }

    /// Take up to `max_count` cargo from the queue in FIFO order.
    /// Any packet partially consumed is cleanly split, conserving exact feeder share and count.
    pub fn take_up_to<F>(&mut self, max_count: u32, mut id_gen: F) -> Vec<CargoPacket>
    where
        F: FnMut() -> CargoPacketID,
    {
        let mut taken = Vec::new();
        let mut needed = max_count;

        while needed > 0 {
            let front = match self.packets.pop_front() {
                Some(p) => p,
                None => break,
            };

            if front.count <= needed {
                needed -= front.count;
                taken.push(front);
            } else {
                // Split front packet: taken gets `needed`, remaining `front.count - needed` stays at front
                let new_id = id_gen();
                match front.split(needed, new_id) {
                    Ok((part_take, part_keep)) => {
                        taken.push(part_take);
                        self.packets.push_front(part_keep);
                    }
                    Err(_) => {
                        self.packets.push_front(front);
                    }
                }
                needed = 0;
            }
        }

        taken
    }

    /// Aggregate the queue into per-cargo-type totals, ordered by cargo type
    /// so the result is deterministic.
    pub fn totals(&self) -> Vec<(CargoType, CargoAmount)> {
        let mut out: Vec<(CargoType, CargoAmount)> = Vec::new();
        for packet in &self.packets {
            match out.iter_mut().find(|(t, _)| *t == packet.cargo_type) {
                Some((_, amount)) => amount.0 = amount.0.saturating_add(packet.count),
                None => out.push((packet.cargo_type, CargoAmount(packet.count))),
            }
        }
        out.sort_by_key(|(t, _)| t.0);
        out
    }

    /// Remove and return every packet, oldest first.
    ///
    /// The queue exposes `take_up_to` but nothing that empties it; unloading
    /// needs the whole load with its provenance intact.
    pub fn drain(&mut self) -> Vec<CargoPacket> {
        self.packets.drain(..).collect()
    }

    /// Remove up to `max_count` units of `cargo_type` from the queue, oldest
    /// first, splitting the last partially-consumed packet as needed.
    /// Unlike `take_up_to`, this does not touch packets of a different cargo
    /// type it walks past on the way -- a partial unload of one cargo type
    /// must not disturb another cargo type's provenance still aboard.
    pub fn take_up_to_by_type<F>(
        &mut self,
        cargo_type: CargoType,
        max_count: u32,
        mut id_gen: F,
    ) -> Vec<CargoPacket>
    where
        F: FnMut() -> CargoPacketID,
    {
        let mut taken = Vec::new();
        let mut needed = max_count;
        let mut rebuilt: VecDeque<CargoPacket> = VecDeque::with_capacity(self.packets.len());

        while let Some(packet) = self.packets.pop_front() {
            if needed == 0 || packet.cargo_type != cargo_type {
                rebuilt.push_back(packet);
                continue;
            }

            if packet.count <= needed {
                needed -= packet.count;
                taken.push(packet);
            } else {
                let new_id = id_gen();
                match packet.split(needed, new_id) {
                    Ok((part_take, part_keep)) => {
                        taken.push(part_take);
                        rebuilt.push_back(part_keep);
                    }
                    Err(_) => {
                        rebuilt.push_back(packet);
                    }
                }
                needed = 0;
            }
        }

        self.packets = rebuilt;
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cargo_packet_split_conservation() {
        let original = CargoPacket::with_feeder_share(
            CargoPacketID(1),
            CargoType(0),
            100,
            StationID(10),
            Ticks(50),
            Money(1055), // Odd money value to test rounding preservation
        );

        let (p1, p2) = original.split(35, CargoPacketID(2)).unwrap();

        assert_eq!(p1.count, 35);
        assert_eq!(p2.count, 65);
        assert_eq!(p1.count + p2.count, original.count);

        // Strict feeder share conservation: f1 + f2 must equal original exactly
        assert_eq!(
            p1.feeder_share.0 + p2.feeder_share.0,
            original.feeder_share.0
        );
        assert_eq!(p1.feeder_share, Money(369));
        assert_eq!(p2.feeder_share, Money(686));
        assert_eq!(p1.loaded_at_tick, original.loaded_at_tick);
        assert_eq!(p2.loaded_at_tick, original.loaded_at_tick);
        assert_eq!(p1.source_station, original.source_station);
        assert_eq!(p2.source_station, original.source_station);
    }

    #[test]
    fn test_cargo_packet_merge_conservation() {
        let mut p1 = CargoPacket::with_feeder_share(
            CargoPacketID(1),
            CargoType(0),
            40,
            StationID(1),
            Ticks(100),
            Money(400),
        );

        let p2 = CargoPacket::with_feeder_share(
            CargoPacketID(2),
            CargoType(0),
            60,
            StationID(2),
            Ticks(200),
            Money(600),
        );

        p1.merge(p2).unwrap();

        assert_eq!(p1.count, 100);
        assert_eq!(p1.feeder_share, Money(1000));
        // Weighted average: (40 * 100 + 60 * 200) / 100 = 160
        assert_eq!(p1.loaded_at_tick, Ticks(160));
    }

    #[test]
    fn test_cargo_packet_queue_take_conservation() {
        let mut queue = CargoPacketQueue::new();
        queue.push(CargoPacket::with_feeder_share(
            CargoPacketID(1),
            CargoType(1),
            50,
            StationID(1),
            Ticks(10),
            Money(500),
        ));
        queue.push(CargoPacket::with_feeder_share(
            CargoPacketID(2),
            CargoType(1),
            70,
            StationID(1),
            Ticks(20),
            Money(700),
        ));

        let initial_count = queue.total_count();
        let initial_feeder = queue.total_feeder_share();
        assert_eq!(initial_count, 120);
        assert_eq!(initial_feeder, Money(1200));

        let mut next_id = 100;
        let taken = queue.take_up_to(80, || {
            next_id += 1;
            CargoPacketID(next_id)
        });

        let taken_count: u32 = taken.iter().map(|p| p.count).sum();
        let taken_feeder: i64 = taken.iter().map(|p| p.feeder_share.0).sum();

        assert_eq!(taken_count, 80);
        assert_eq!(queue.total_count(), 40);

        // Strict invariant: total count and total feeder must be 100% conserved
        assert_eq!(taken_count + queue.total_count(), initial_count);
        assert_eq!(taken_feeder + queue.total_feeder_share().0, initial_feeder.0);
    }
}

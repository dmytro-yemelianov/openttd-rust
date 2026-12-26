use super::{KernelEvent, KernelIntent};
use crate::World;

impl World {
    /// Apply one authorized intent, returning the event it produced.
    ///
    /// Live commits and journal replay both go through here, so a replayed
    /// intent has exactly the effect it had live. `CommandApplied` does
    /// nothing: its command already ran during `Phase::Ingress`.
    pub fn apply_intent(&mut self, intent: &KernelIntent) -> Option<KernelEvent> {
        match intent {
            KernelIntent::CreditRevenue { company_id, amount } => {
                if let Some(company) = self.companies.get_mut(company_id) {
                    company.money = company.money.saturating_add(*amount);
                }
            }
            KernelIntent::DeductCost { company_id, amount } => {
                if let Some(company) = self.companies.get_mut(company_id) {
                    company.money = company.money.saturating_sub(*amount);
                }
            }
            KernelIntent::MoveVehicle {
                vehicle_id,
                to_tile,
            } => {
                if self.map.size().is_valid_index(*to_tile) {
                    if let Some(vehicle) = self.vehicles.get_mut(vehicle_id) {
                        vehicle.position = *to_tile;
                    }
                }
            }
            KernelIntent::TransferCargo {
                vehicle_id,
                station_id,
                cargo_type,
                amount,
                is_load,
            } => {
                let company_id = self.vehicles.get(vehicle_id)?.company_id;
                if *is_load {
                    // Station -> Vehicle
                    let to_load =
                        if let Some(station) = self.stations.get_mut(station_id) {
                            if let Some(goods) = station
                                .goods
                                .iter_mut()
                                .find(|g| g.cargo_type == *cargo_type)
                            {
                                let transfer = std::cmp::min(goods.amount.0, amount.0);
                                goods.amount.0 -= transfer;
                                transport_types::CargoAmount(transfer)
                            } else {
                                transport_types::CargoAmount(0)
                            }
                        } else {
                            transport_types::CargoAmount(0)
                        };

                    if to_load.0 > 0 {
                        // Keep packet provenance in step with the
                        // aggregate: `next_cargo_packet_id` needs the
                        // whole `self.world`, so it cannot be requested
                        // while `vehicle` is borrowed.
                        let packet_id = self.next_cargo_packet_id();
                        let tick = self.tick;
                        if let Some(vehicle) = self.vehicles.get_mut(vehicle_id) {
                            vehicle.packets.push(
                                transport_world::cargo_packet::CargoPacket::new(
                                    packet_id,
                                    *cargo_type,
                                    to_load.0,
                                    *station_id,
                                    tick,
                                ),
                            );
                            if let Some(e) =
                                vehicle.cargo.iter_mut().find(|(c, _)| *c == *cargo_type)
                            {
                                e.1 .0 += to_load.0;
                            } else {
                                vehicle.cargo.push((*cargo_type, to_load));
                            }
                        }
                        return Some(KernelEvent::CargoTransferred {
                            vehicle_id: *vehicle_id,
                            station_id: *station_id,
                            cargo_type: *cargo_type,
                            amount: to_load,
                            is_load: true,
                            tick: self.tick,
                        });
                    }
                } else {
                    // Vehicle -> Station
                    let to_unload =
                        if let Some(vehicle) = self.vehicles.get_mut(vehicle_id) {
                            if let Some(e) =
                                vehicle.cargo.iter_mut().find(|(c, _)| *c == *cargo_type)
                            {
                                let transfer = std::cmp::min(e.1 .0, amount.0);
                                e.1 .0 -= transfer;
                                transport_types::CargoAmount(transfer)
                            } else {
                                transport_types::CargoAmount(0)
                            }
                        } else {
                            transport_types::CargoAmount(0)
                        };

                    if to_unload.0 > 0 {
                        // Keep packet provenance in step with the
                        // aggregate: drop the same amount of this cargo
                        // type from `packets`, oldest packet first, so
                        // `packets` never overstates what the vehicle is
                        // actually carrying. Allocate the split id a
                        // partially-consumed packet might need before
                        // touching the vehicle. The packets this removes
                        // are exactly the cargo being delivered, so their
                        // provenance drives the revenue calculation below
                        // -- the same rule every other unload path uses.
                        let packet_split_id = self.next_cargo_packet_id();
                        let dest_pos =
                            self.vehicles.get(vehicle_id).map(|v| v.position);
                        let taken_packets = if let Some(vehicle) =
                            self.vehicles.get_mut(vehicle_id)
                        {
                            vehicle.packets.take_up_to_by_type(
                                *cargo_type,
                                to_unload.0,
                                || packet_split_id,
                            )
                        } else {
                            Vec::new()
                        };
                        if let Some(station) = self.stations.get_mut(station_id) {
                            if let Some(g) = station
                                .goods
                                .iter_mut()
                                .find(|g| g.cargo_type == *cargo_type)
                            {
                                g.delivered_since_last_visit.0 += to_unload.0;
                            } else {
                                let mut g =
                                    transport_world::definitions::GoodsEntry::new(*cargo_type);
                                g.delivered_since_last_visit = to_unload;
                                station.goods.push(g);
                            }
                        }
                        let dest_pos =
                            dest_pos.unwrap_or(transport_types::TileIndex::new(0, 0));
                        let revenue = crate::revenue::cargo_delivery_revenue(
                            &taken_packets,
                            *cargo_type,
                            to_unload,
                            dest_pos,
                            self.tick,
                            &self.stations,
                            &self.cargo_types,
                        );
                        if let Some(company) = self.companies.get_mut(&company_id) {
                            company.money = company.money.saturating_add(revenue);
                        }
                        return Some(KernelEvent::CargoTransferred {
                            vehicle_id: *vehicle_id,
                            station_id: *station_id,
                            cargo_type: *cargo_type,
                            amount: to_unload,
                            is_load: false,
                            tick: self.tick,
                        });
                    }
                }
            }
            KernelIntent::EmitEvent(event) => return Some(event.clone()),
            KernelIntent::CommandApplied(_) => {}
        }
        None
    }
}

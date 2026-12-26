use super::{CargoService, KernelEvent, KernelIntent, TrainProgress, VehicleProgress};
use crate::World;
use transport_types::{StationID, VehicleID};

impl World {
    /// Apply one authorized intent, returning the event it produced.
    ///
    /// Live commits and journal replay both go through here, so a replayed
    /// intent has exactly the effect it had live. Intents that are
    /// `is_already_applied` do nothing here.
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
            KernelIntent::CommandApplied(_)
            | KernelIntent::VehicleProgressed(_)
            | KernelIntent::CargoServiced(_) => {}
        }
        None
    }

    /// The order progress of a vehicle as it stands now.
    pub fn vehicle_progress(&self, vehicle_id: VehicleID) -> Option<VehicleProgress> {
        let vehicle = self.vehicles.get(&vehicle_id)?;
        Some(VehicleProgress {
            vehicle_id,
            position: vehicle.position,
            current_order: vehicle.current_order,
            state: vehicle.state,
            next_waypoint: vehicle.next_waypoint,
            motion: vehicle.motion,
            train: self
                .train_consists
                .get(&vehicle_id)
                .map(|consist| TrainProgress {
                    speed_kmh: consist.speed_kmh,
                    wagons: consist.wagons.iter().map(|w| (w.position, w.track)).collect(),
                }),
        })
    }

    /// Write journaled order progress back (replay only).
    pub fn restore_vehicle_progress(&mut self, progress: &VehicleProgress) {
        if let Some(vehicle) = self.vehicles.get_mut(&progress.vehicle_id) {
            vehicle.position = progress.position;
            vehicle.current_order = progress.current_order;
            vehicle.state = progress.state;
            vehicle.next_waypoint = progress.next_waypoint;
            vehicle.motion = progress.motion;
        }
        if let (Some(consist), Some(train)) = (
            self.train_consists.get_mut(&progress.vehicle_id),
            &progress.train,
        ) {
            consist.speed_kmh = train.speed_kmh;
            for (wagon, (position, track)) in consist.wagons.iter_mut().zip(&train.wagons) {
                wagon.position = *position;
                wagon.track = *track;
            }
        }
    }

    /// What a vehicle and a station hold now.
    pub fn cargo_service(
        &self,
        vehicle_id: VehicleID,
        station_id: StationID,
    ) -> Option<CargoService> {
        let vehicle = self.vehicles.get(&vehicle_id)?;
        Some(CargoService {
            vehicle_id,
            station_id,
            cargo: vehicle.cargo.clone(),
            packets: vehicle.packets.clone(),
            goods: self.stations.get(&station_id)?.goods.clone(),
            next_cargo_packet_id: self.next_cargo_packet_id,
        })
    }

    /// Write journaled holdings back (replay only).
    pub fn restore_cargo_service(&mut self, service: &CargoService) {
        if let Some(vehicle) = self.vehicles.get_mut(&service.vehicle_id) {
            vehicle.cargo = service.cargo.clone();
            vehicle.packets = service.packets.clone();
        }
        if let Some(station) = self.stations.get_mut(&service.station_id) {
            station.goods = service.goods.clone();
        }
        self.next_cargo_packet_id = service.next_cargo_packet_id;
    }
}

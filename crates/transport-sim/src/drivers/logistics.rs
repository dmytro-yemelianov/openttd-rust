use crate::kernel::context::KernelContext;
use crate::kernel::driver::{DriverError, SubsystemDriver};
use crate::kernel::intent::KernelIntent;
use crate::kernel::phase::Phase;
use crate::revenue::cargo_delivery_revenue;
use transport_types::enum_::VehicleState;
use transport_types::{CapabilityToken, CargoAmount, ServiceId, ServicePriority};
use transport_world::definitions::GoodsEntry;

/// Subsystem driver responsible for station cargo loading, unloading, and capacity limits.
pub struct LogisticsDriver;

impl LogisticsDriver {
    pub fn new() -> Self {
        Self
    }
}

impl Default for LogisticsDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemDriver for LogisticsDriver {
    fn id(&self) -> ServiceId {
        ServiceId::Logistics
    }

    fn priority(&self) -> ServicePriority {
        ServicePriority::NORMAL
    }

    fn execute_phase(&mut self, phase: Phase, ctx: &mut KernelContext) -> Result<(), DriverError> {
        if phase != Phase::Drivers {
            return Ok(());
        }

        for i in 0..ctx.vehicle_order_buffer.len() {
            let vehicle_id = ctx.vehicle_order_buffer[i];
            let (is_loading, pos, company_id) = match ctx.world.vehicles.get(&vehicle_id) {
                Some(v) => (v.state == VehicleState::Loading, v.position, v.company_id),
                None => continue,
            };
            if !is_loading {
                continue;
            }

            let station_id = match ctx.world.get_station_at_tile(&pos) {
                Some(s) => s.id,
                None => continue,
            };

            // 1. Unload cargo. `cargo` stays authoritative for what is
            // actually delivered (revenue, station goods): some call sites
            // set it directly without a matching packet (tests that
            // pre-seed a vehicle's hold, older command handlers), so
            // trusting `packets` alone here would silently drop cargo
            // nobody ever packet-tracked. `packets` is drained in the same
            // pass purely to clear stale provenance before the vehicle's
            // next load; Task 3 threads real per-packet provenance through
            // delivery when it adds distance/time-based revenue.
            let had_cargo = ctx
                .world
                .vehicles
                .get(&vehicle_id)
                .is_some_and(|v| !v.cargo.is_empty() || !v.packets.is_empty());
            let mut loaded = false;
            let mut unloaded = Vec::new();
            let mut drained_packets = Vec::new();
            if let Some(vehicle) = ctx.world.vehicles.get_mut(&vehicle_id) {
                for (cargo_type, amount) in vehicle.cargo.drain(..) {
                    if amount.0 > 0 {
                        unloaded.push((cargo_type, amount));
                    }
                }
                drained_packets = vehicle.packets.drain();
            }

            for (cargo_type, amount) in unloaded {
                if let Some(station) = ctx.world.stations.get_mut(&station_id) {
                    if let Some(g) = station
                        .goods
                        .iter_mut()
                        .find(|g| g.cargo_type == cargo_type)
                    {
                        g.delivered_since_last_visit.0 += amount.0;
                    } else {
                        let mut g = GoodsEntry::new(cargo_type);
                        g.delivered_since_last_visit = amount;
                        station.goods.push(g);
                    }
                }
                // Revenue depends on how far this cargo came and how long it
                // took: computed per packet from the vehicle's real
                // provenance, with a floor-rate fallback for any units that
                // arrived without a matching packet.
                let revenue = cargo_delivery_revenue(
                    &drained_packets,
                    cargo_type,
                    amount,
                    pos,
                    ctx.tick,
                    &ctx.world.stations,
                    &ctx.world.cargo_types,
                );
                ctx.stage_intent(
                    CapabilityToken::Company(company_id),
                    KernelIntent::CreditRevenue {
                        company_id,
                        amount: revenue,
                    },
                );
            }

            // 2. Load cargo from station
            let capacity = crate::VEHICLE_CARGO_CAPACITY;
            let current_load: u32 = ctx
                .world
                .vehicles
                .get(&vehicle_id)
                .map(|v| v.cargo.iter().map(|(_, a)| a.0).sum())
                .unwrap_or(0);
            let available_cap = capacity.saturating_sub(current_load);
            if available_cap > 0 {
                // Find (at most) one goods entry to draw from, updating the
                // station's waiting amount here while `station` is borrowed.
                // The actual packet allocation and vehicle mutation happen
                // afterwards so we never hold a borrow of `ctx.world.stations`
                // at the same time as a call that needs the whole `ctx.world`
                // (`next_cargo_packet_id`) or a borrow of `ctx.world.vehicles`.
                let transferred = ctx.world.stations.get_mut(&station_id).and_then(|station| {
                    station.goods.iter_mut().find_map(|goods| {
                        if goods.amount.0 > 0 {
                            let transfer = std::cmp::min(goods.amount.0, available_cap);
                            goods.amount.0 -= transfer;
                            Some((goods.cargo_type, transfer))
                        } else {
                            None
                        }
                    })
                });

                if let Some((cargo_type, transfer)) = transferred {
                    loaded = true;
                    let packet_id = ctx.world.next_cargo_packet_id();
                    if let Some(vehicle) = ctx.world.vehicles.get_mut(&vehicle_id) {
                        vehicle
                            .packets
                            .push(transport_world::cargo_packet::CargoPacket::new(
                                packet_id, cargo_type, transfer, station_id, ctx.tick,
                            ));
                        if let Some(e) = vehicle.cargo.iter_mut().find(|(c, _)| *c == cargo_type) {
                            e.1 .0 += transfer;
                        } else {
                            vehicle.cargo.push((cargo_type, CargoAmount(transfer)));
                        }
                    }
                }
            }

            if had_cargo || loaded {
                if let Some(service) = ctx.world.cargo_service(vehicle_id, station_id) {
                    ctx.stage_intent(
                        CapabilityToken::Company(company_id),
                        KernelIntent::CargoServiced(Box::new(service)),
                    );
                }
            }
        }

        Ok(())
    }
}

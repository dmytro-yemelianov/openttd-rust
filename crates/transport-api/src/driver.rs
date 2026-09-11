use std::sync::Arc;
use transport_sim::kernel::{DriverError, KernelContext, Phase, SubsystemDriver};
use transport_sim::Command;
use transport_types::{CapabilityToken, CompanyID, ServiceId, ServicePriority};
use transport_world::definitions::Station;
use transport_world::entities::{Company, Vehicle};

use crate::ingress::CommandQueue;
use crate::ring::EventRingBuffer;
use crate::Event;

/// API subsystem driver integrating client command ingress and event egress
/// into the microkernel tick cycle.
pub struct ApiSubsystemDriver {
    command_queue: Arc<CommandQueue>,
    event_ring: Arc<EventRingBuffer<Event>>,
}

impl ApiSubsystemDriver {
    /// Create a new API driver with shared command queue and event ring buffer.
    pub fn new(
        command_queue: Arc<CommandQueue>,
        event_ring: Arc<EventRingBuffer<Event>>,
    ) -> Self {
        Self {
            command_queue,
            event_ring,
        }
    }

    /// Access the shared command queue for external submissions.
    pub fn command_queue(&self) -> &Arc<CommandQueue> {
        &self.command_queue
    }

    /// Access the shared event ring buffer for external subscribers.
    pub fn event_ring(&self) -> &Arc<EventRingBuffer<Event>> {
        &self.event_ring
    }

    /// Execute command ingress during `Phase::Ingress`.
    fn handle_ingress(&self, ctx: &mut KernelContext) -> Result<(), DriverError> {
        let commands = self.command_queue.drain_for_tick();

        for cmd in commands {
            // 1. Verify capability token
            if !cmd.capability_token.can_mutate_company(cmd.company_id)
                && !cmd.capability_token.is_system()
            {
                // Unauthorized command: rejected deterministically without mutating world
                continue;
            }

            // 2. Execute authorized command
            self.execute_command(&cmd.command, ctx);
        }

        Ok(())
    }

    /// Execute command mutations against the world state.
    fn execute_command(&self, command: &Command, ctx: &mut KernelContext) {
        match command {
            Command::CreateCompany { name, money, color } => {
                let id = CompanyID((ctx.world.companies.len() + 1) as u32);
                let company = Company::new(id, name.clone(), *money, *color);
                ctx.world.companies.insert(id, company);
                self.event_ring.push(Event::CompanyCreated {
                    company_id: id,
                    name: name.clone(),
                    money: *money,
                    color: *color,
                    tick: ctx.tick,
                });
            }
            Command::BuildStation {
                company_id,
                name,
                tiles,
            } => {
                if !ctx.world.companies.contains_key(company_id) || tiles.is_empty() {
                    return;
                }
                let station_id = transport_types::StationID((ctx.world.stations.len() + 1) as u32);
                let mut st = Station::new(station_id, name.clone(), tiles.clone());
                st.company_id = Some(*company_id);

                for tile in tiles {
                    if ctx.world.map.size().is_valid_index(*tile) {
                        let _ = ctx.world.map.set_station_at(*tile, station_id, Some(*company_id));
                        ctx.world.tile_to_station.insert(*tile, station_id);
                    }
                }
                ctx.world.stations.insert(station_id, st);
                self.event_ring.push(Event::StationBuilt {
                    station_id,
                    company_id: *company_id,
                    name: name.clone(),
                    tiles: tiles.clone(),
                    tick: ctx.tick,
                });
            }
            Command::PurchaseVehicle {
                company_id,
                engine_id,
                kind,
                position,
                order_list_id,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                let vehicle_id = transport_types::VehicleID((ctx.world.vehicles.len() + 1) as u32);
                let veh = Vehicle::new(
                    vehicle_id,
                    *company_id,
                    *engine_id,
                    *kind,
                    *position,
                    *order_list_id,
                );
                ctx.world.vehicles.insert(vehicle_id, veh);
                self.event_ring.push(Event::VehiclePurchased {
                    vehicle_id,
                    company_id: *company_id,
                    engine_id: *engine_id,
                    position: *position,
                    tick: ctx.tick,
                });
            }
            Command::CreateOrderList {} => {
                let id = transport_types::OrderListID((ctx.world.order_lists.len() + 1) as u32);
                ctx.world.order_lists.insert(id, Vec::new());
            }
            Command::AddOrderToList {
                order_list_id,
                order,
            } => {
                if let Some(list) = ctx.world.order_lists.get_mut(order_list_id) {
                    list.push(order.clone());
                }
            }
            Command::DeleteOrderFromList {
                order_list_id,
                order_index,
            } => {
                if let Some(list) = ctx.world.order_lists.get_mut(order_list_id) {
                    if (order_index.0 as usize) < list.len() {
                        list.remove(order_index.0 as usize);
                    }
                }
            }
            Command::CloneOrderList { source_id } => {
                if let Some(source_list) = ctx.world.order_lists.get(source_id).cloned() {
                    let id = transport_types::OrderListID((ctx.world.order_lists.len() + 1) as u32);
                    ctx.world.order_lists.insert(id, source_list);
                }
            }
            Command::LoadCargo {
                vehicle_id,
                station_id,
                cargo_type,
                amount,
            } => {
                ctx.stage_intent(
                    CapabilityToken::System,
                    transport_sim::KernelIntent::TransferCargo {
                        vehicle_id: *vehicle_id,
                        station_id: *station_id,
                        cargo_type: *cargo_type,
                        amount: *amount,
                        is_load: true,
                    },
                );
            }
            Command::UnloadCargo {
                vehicle_id,
                station_id,
                cargo_type,
                amount,
            } => {
                ctx.stage_intent(
                    CapabilityToken::System,
                    transport_sim::KernelIntent::TransferCargo {
                        vehicle_id: *vehicle_id,
                        station_id: *station_id,
                        cargo_type: *cargo_type,
                        amount: *amount,
                        is_load: false,
                    },
                );
            }
            Command::BuildRail {
                company_id,
                tile,
                track,
                rail_type,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                if ctx
                    .world
                    .map
                    .build_rail(*tile, *track, *rail_type, Some(*company_id))
                    .is_ok()
                {
                    self.event_ring.push(Event::RailBuilt {
                        company_id: *company_id,
                        tile: *tile,
                        track: *track,
                        rail_type: *rail_type,
                        tick: ctx.tick,
                    });
                }
            }
            Command::RemoveRail {
                company_id,
                tile,
                track,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                if ctx.world.map.remove_rail(*tile, *track).is_ok() {
                    self.event_ring.push(Event::RailRemoved {
                        company_id: *company_id,
                        tile: *tile,
                        track: *track,
                        tick: ctx.tick,
                    });
                }
            }
            Command::BuildSignal {
                company_id,
                tile,
                signal,
                one_way,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                if ctx.world.map.build_signal(*tile, *signal, *one_way).is_ok() {
                    self.event_ring.push(Event::SignalBuilt {
                        company_id: *company_id,
                        tile: *tile,
                        signal: *signal,
                        one_way: *one_way,
                        tick: ctx.tick,
                    });
                }
            }
            Command::AttachWagon {
                company_id,
                vehicle_id,
                wagon_def,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                if let Some(consist) = ctx.world.train_consists.get_mut(vehicle_id) {
                    let (last_pos, last_track) = consist
                        .wagons
                        .last()
                        .map(|w| (w.position, w.track))
                        .unwrap_or_else(|| {
                            let pos = ctx
                                .world
                                .vehicles
                                .get(vehicle_id)
                                .map(|v| v.position)
                                .unwrap_or(transport_types::TileIndex::new(0, 0));
                            (pos, consist.current_track)
                        });
                    consist.wagons.push(transport_world::train::TrainWagon::new(
                        wagon_def.clone(),
                        last_pos,
                        last_track,
                    ));
                }
            }
        }
    }

    /// Publish simulation events into the ring buffer during `Phase::Egress`.
    fn handle_egress(&self, ctx: &mut KernelContext) -> Result<(), DriverError> {
        for ke in ctx.events.iter() {
            let event = match ke {
                transport_sim::KernelEvent::VehicleMoved {
                    vehicle_id,
                    old_tile,
                    new_tile,
                    tick,
                } => Event::VehicleMoved {
                    vehicle_id: *vehicle_id,
                    old_tile: *old_tile,
                    new_tile: *new_tile,
                    tick: *tick,
                },
                transport_sim::KernelEvent::CargoTransferred {
                    vehicle_id,
                    station_id,
                    cargo_type,
                    amount,
                    is_load: true,
                    tick,
                } => Event::CargoLoaded {
                    vehicle_id: *vehicle_id,
                    station_id: *station_id,
                    cargo_type: *cargo_type,
                    amount: *amount,
                    tick: *tick,
                },
                transport_sim::KernelEvent::CargoTransferred {
                    vehicle_id,
                    station_id,
                    cargo_type,
                    amount,
                    is_load: false,
                    tick,
                } => Event::CargoUnloaded {
                    vehicle_id: *vehicle_id,
                    station_id: *station_id,
                    cargo_type: *cargo_type,
                    amount: *amount,
                    tick: *tick,
                },
            };

            self.event_ring.push(event);
        }

        Ok(())
    }
}

impl SubsystemDriver for ApiSubsystemDriver {
    fn id(&self) -> ServiceId {
        ServiceId::Api
    }

    fn priority(&self) -> ServicePriority {
        // High priority: executes first in Ingress, and first in Egress
        ServicePriority::HIGH
    }

    fn execute_phase(&mut self, phase: Phase, ctx: &mut KernelContext) -> Result<(), DriverError> {
        match phase {
            Phase::Ingress => self.handle_ingress(ctx),
            Phase::Egress => self.handle_egress(ctx),
            _ => Ok(()),
        }
    }
}

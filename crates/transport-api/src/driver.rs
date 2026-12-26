use std::sync::Arc;
use transport_sim::kernel::{
    DriverError, KernelContext, KernelEvent, KernelIntent, Phase, SubsystemDriver,
};
use transport_sim::{Command, CommandResult, CommandSuccess};
use transport_types::{ServiceId, ServicePriority, Ticks};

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

            // 2. Execute it. `World::execute_command` checks the token again
            // against what the command itself touches: the envelope's
            // `company_id` is only what the client claims.
            // `ctx.tick + 1` is the tick this cycle ends on, which is when
            // `Simulator` callers would see the same sale.
            let sale_tick = Ticks(ctx.tick.0.saturating_add(1));
            let result = ctx
                .world
                .execute_command(&cmd.command, cmd.capability_token, sale_tick);
            if let CommandResult::Success(success) = result {
                self.publish(&cmd.command, &success, ctx);
                ctx.stage_intent(
                    cmd.capability_token,
                    KernelIntent::CommandApplied(Box::new(cmd.command)),
                );
            }
        }

        Ok(())
    }

    /// Announce a command that succeeded.
    fn publish(&self, command: &Command, success: &CommandSuccess, ctx: &mut KernelContext) {
        let tick = ctx.tick;
        let event = match (command, success) {
            (
                Command::CreateCompany { name, money, color },
                CommandSuccess::CompanyCreated(company_id),
            ) => Event::CompanyCreated {
                company_id: *company_id,
                name: name.clone(),
                money: *money,
                color: *color,
                tick,
            },
            (
                Command::BuildStation {
                    company_id,
                    name,
                    tiles,
                },
                CommandSuccess::StationBuilt(station_id),
            ) => Event::StationBuilt {
                station_id: *station_id,
                company_id: *company_id,
                name: name.clone(),
                tiles: tiles.clone(),
                tick,
            },
            (
                Command::PurchaseVehicle {
                    company_id,
                    engine_id,
                    position,
                    ..
                },
                CommandSuccess::VehiclePurchased(vehicle_id),
            ) => Event::VehiclePurchased {
                vehicle_id: *vehicle_id,
                company_id: *company_id,
                engine_id: *engine_id,
                position: *position,
                tick,
            },
            (
                Command::BuildRail {
                    company_id,
                    tile,
                    track,
                    rail_type,
                },
                _,
            ) => Event::RailBuilt {
                company_id: *company_id,
                tile: *tile,
                track: *track,
                rail_type: *rail_type,
                tick,
            },
            (
                Command::RemoveRail {
                    company_id,
                    tile,
                    track,
                },
                _,
            ) => Event::RailRemoved {
                company_id: *company_id,
                tile: *tile,
                track: *track,
                tick,
            },
            (
                Command::BuildSignal {
                    company_id,
                    tile,
                    signal,
                    one_way,
                },
                _,
            ) => Event::SignalBuilt {
                company_id: *company_id,
                tile: *tile,
                signal: *signal,
                one_way: *one_way,
                tick,
            },
            // Cargo moves are kernel events, published during egress together
            // with the ones the logistics driver causes.
            (
                Command::LoadCargo {
                    vehicle_id,
                    station_id,
                    cargo_type,
                    ..
                }
                | Command::UnloadCargo {
                    vehicle_id,
                    station_id,
                    cargo_type,
                    ..
                },
                CommandSuccess::CargoLoaded { transferred }
                | CommandSuccess::CargoUnloaded { transferred, .. },
            ) => {
                ctx.emit_event(KernelEvent::CargoTransferred {
                    vehicle_id: *vehicle_id,
                    station_id: *station_id,
                    cargo_type: *cargo_type,
                    amount: *transferred,
                    is_load: matches!(success, CommandSuccess::CargoLoaded { .. }),
                    tick,
                });
                return;
            }
            _ => return,
        };
        self.event_ring.push(event);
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

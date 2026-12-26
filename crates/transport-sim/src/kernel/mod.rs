mod commit;
pub mod context;
pub mod driver;
pub mod event;
pub mod intent;
pub mod phase;

pub use context::KernelContext;
pub use driver::{DriverError, SubsystemDriver};
pub use event::KernelEvent;
pub use intent::{CargoService, KernelIntent, TrainProgress, VehicleProgress};
pub use phase::Phase;

use crate::World;
use transport_types::{CapabilityToken, VehicleID};
use transport_world::map::MapSize;

/// Deterministic capability-based microkernel coordinator.
pub struct Microkernel {
    pub world: World,
    pub drivers: Vec<Box<dyn SubsystemDriver>>,
    pub vehicle_order_buffer: Vec<VehicleID>,
    pub intent_buffer: Vec<(CapabilityToken, KernelIntent)>,
    pub event_buffer: Vec<KernelEvent>,
}

impl Microkernel {
    /// Create a new microkernel with an empty world of specified dimensions.
    pub fn new(size: MapSize) -> Self {
        Self {
            world: World::new(size),
            drivers: Vec::new(),
            vehicle_order_buffer: Vec::new(),
            intent_buffer: Vec::new(),
            event_buffer: Vec::new(),
        }
    }

    /// Register a subsystem driver. Drivers will be executed in deterministic priority order.
    pub fn register_driver<D: SubsystemDriver + 'static>(&mut self, driver: D) {
        self.drivers.push(Box::new(driver));
        // Sort drivers deterministically by priority: lower numerical value first
        self.drivers.sort_by_key(|d| d.priority());
    }

    /// Execute a single deterministic tick through the 5 microkernel phases.
    pub fn tick(&mut self) -> Result<(), DriverError> {
        self.intent_buffer.clear();
        self.event_buffer.clear();
        self.vehicle_order_buffer.clear();
        self.vehicle_order_buffer
            .extend(self.world.vehicles.keys().copied());
        self.vehicle_order_buffer.sort_unstable();

        // 1. Phase::Ingress
        self.dispatch_phase(Phase::Ingress)?;

        // 2. Phase::Solvers
        self.dispatch_phase(Phase::Solvers)?;

        // 3. Phase::Drivers
        self.dispatch_phase(Phase::Drivers)?;

        // 4. Phase::Commit (atomic transactional state commit)
        self.commit_intents()?;

        // 5. Phase::Egress
        self.dispatch_phase(Phase::Egress)?;

        // Advance monotonic tick
        self.world.advance_tick();
        Ok(())
    }

    /// Dispatch a specific execution phase to all registered subsystem drivers in priority order.
    fn dispatch_phase(&mut self, phase: Phase) -> Result<(), DriverError> {
        let current_tick = self.world.tick;
        for i in 0..self.drivers.len() {
            let mut ctx = KernelContext {
                world: &mut self.world,
                tick: current_tick,
                vehicle_order_buffer: &mut self.vehicle_order_buffer,
                intents: &mut self.intent_buffer,
                events: &mut self.event_buffer,
            };
            self.drivers[i].execute_phase(phase, &mut ctx)?;
        }
        Ok(())
    }

    /// Commit staged intents. Every intent's capability is checked before any
    /// is applied, so one unauthorized intent commits nothing.
    fn commit_intents(&mut self) -> Result<(), DriverError> {
        for (token, intent) in &self.intent_buffer {
            let company = match intent {
                KernelIntent::CreditRevenue { company_id, .. }
                | KernelIntent::DeductCost { company_id, .. } => Some(*company_id),
                KernelIntent::MoveVehicle { vehicle_id, .. }
                | KernelIntent::TransferCargo { vehicle_id, .. } => {
                    self.world.vehicles.get(vehicle_id).map(|v| v.company_id)
                }
                KernelIntent::EmitEvent(_)
                | KernelIntent::CommandApplied(_)
                | KernelIntent::VehicleProgressed(_)
                | KernelIntent::CargoServiced(_) => None,
            };
            if company.is_some_and(|company| !token.can_mutate_company(company)) {
                return Err(DriverError::Unauthorized(*token));
            }
        }
        for (_, intent) in &self.intent_buffer {
            if let Some(event) = self.world.apply_intent(intent) {
                self.event_buffer.push(event);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;

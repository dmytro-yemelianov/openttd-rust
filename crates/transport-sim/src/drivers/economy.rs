use crate::kernel::context::KernelContext;
use crate::kernel::driver::{DriverError, SubsystemDriver};
use crate::kernel::intent::KernelIntent;
use crate::kernel::phase::Phase;
use crate::running_costs::{periodic_infrastructure_maintenance, periodic_running_costs};
use transport_types::unit::Ticks;
use transport_types::{CapabilityToken, ServiceId, ServicePriority};

/// Subsystem driver responsible for company finances, running costs, and maintenance.
pub struct EconomyDriver;

impl EconomyDriver {
    pub fn new() -> Self {
        Self
    }
}

impl Default for EconomyDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl SubsystemDriver for EconomyDriver {
    fn id(&self) -> ServiceId {
        ServiceId::Economy
    }

    fn priority(&self) -> ServicePriority {
        ServicePriority::LOW
    }

    fn execute_phase(&mut self, phase: Phase, ctx: &mut KernelContext) -> Result<(), DriverError> {
        if phase != Phase::Drivers {
            return Ok(());
        }

        // `Microkernel::tick()` dispatches `Phase::Drivers` (where this runs)
        // with the tick value from *before* its own end-of-cycle
        // `advance_tick()`; `ctx.tick.0 + 1` is therefore the value
        // `World::tick` will hold immediately after this cycle, i.e. the same
        // "advanced tick" convention `Simulator::tick()` naturally uses.
        // Controller ruling (Task 4 fix round 1): `Simulator::tick()`'s
        // schedule is canonical -- the CLI and wasm hosts run it, and it's
        // the schedule a player observes -- so this driver converts to match
        // it, via the same shared `periodic_running_costs` both live tick
        // paths call, rather than computing its own (previously divergent)
        // schedule.
        let advanced_tick = Ticks(ctx.tick.0.saturating_add(1));
        for (company_id, amount) in periodic_running_costs(ctx.world, advanced_tick) {
            ctx.stage_intent(
                CapabilityToken::Company(company_id),
                KernelIntent::DeductCost { company_id, amount },
            );
        }

        // Task 6: infrastructure maintenance, via the same shared
        // `periodic_infrastructure_maintenance` helper both live tick paths
        // call (mirrors the running-cost call immediately above), on the
        // same "advanced tick" convention.
        for (company_id, amount) in periodic_infrastructure_maintenance(ctx.world, advanced_tick) {
            ctx.stage_intent(
                CapabilityToken::Company(company_id),
                KernelIntent::DeductCost { company_id, amount },
            );
        }

        Ok(())
    }
}

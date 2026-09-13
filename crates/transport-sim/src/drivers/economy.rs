use crate::kernel::context::KernelContext;
use crate::kernel::driver::{DriverError, SubsystemDriver};
use crate::kernel::intent::KernelIntent;
use crate::kernel::phase::Phase;
use transport_economy::costs::running_cost;
use transport_economy::tuning;
use transport_types::{CapabilityToken, Money, ServiceId, ServicePriority, VehicleID};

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

        if ctx.tick.0 == 0 || ctx.tick.0 % tuning::TICKS_PER_PERIOD != 0 {
            return Ok(());
        }

        // Sorted by vehicle ID: never let HashMap order drive outcomes.
        let mut vehicle_ids: Vec<VehicleID> = ctx.world.vehicles.keys().copied().collect();
        vehicle_ids.sort_by_key(|v| v.0);

        for vehicle_id in vehicle_ids {
            let Some(vehicle) = ctx.world.vehicles.get(&vehicle_id) else {
                continue;
            };
            let company_id = vehicle.company_id;
            let engine_running_cost = ctx
                .world
                .engines
                .get(&vehicle.engine_id)
                .map(|e| e.running_cost)
                .unwrap_or(Money::ZERO);
            let age_periods = ctx
                .tick
                .0
                .saturating_sub(vehicle.built_at.0)
                / tuning::TICKS_PER_PERIOD;

            let amount = running_cost(vehicle.kind, engine_running_cost, age_periods);
            if amount > Money::ZERO {
                ctx.stage_intent(
                    CapabilityToken::Company(company_id),
                    KernelIntent::DeductCost { company_id, amount },
                );
            }
        }

        Ok(())
    }
}

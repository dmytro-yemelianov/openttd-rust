use super::event::KernelEvent;
use super::intent::{KernelIntent, VehicleProgress};
use crate::World;
use transport_types::{CapabilityToken, Ticks, VehicleID};

/// Capability-gated execution context passed to subsystem drivers during tick phases.
pub struct KernelContext<'a> {
    pub world: &'a mut World,
    pub tick: Ticks,
    pub vehicle_order_buffer: &'a mut Vec<VehicleID>,
    pub intents: &'a mut Vec<(CapabilityToken, KernelIntent)>,
    pub events: &'a mut Vec<KernelEvent>,
}

impl<'a> KernelContext<'a> {
    /// Stage an intent for Phase::Commit validation.
    pub fn stage_intent(&mut self, token: CapabilityToken, intent: KernelIntent) {
        self.intents.push((token, intent));
    }

    /// Record a vehicle's order progress for the journal if it is no longer
    /// `before`. Call after changing the vehicle directly.
    pub fn journal_progress(&mut self, vehicle_id: VehicleID, before: Option<VehicleProgress>) {
        let after = self.world.vehicle_progress(vehicle_id);
        if after == before {
            return;
        }
        if let (Some(after), Some(vehicle)) = (after, self.world.vehicles.get(&vehicle_id)) {
            let token = CapabilityToken::Company(vehicle.company_id);
            self.stage_intent(token, KernelIntent::VehicleProgressed(Box::new(after)));
        }
    }

    /// Emit an event immediately to the egress queue.
    pub fn emit_event(&mut self, event: KernelEvent) {
        self.events.push(event);
    }
}

//! Which speed rule moves which vehicle.

use crate::World;
use transport_types::enum_::VehicleKind;
use transport_types::{CargoType, VehicleID};
use transport_world::motion::{Drive, GroundDrive, Motion};
use transport_world::road::RoadVehicleDef;
use transport_world::train::TrainEngineDef;
use transport_world::Vehicle;

/// Speed of a ship whose model is unknown, in km/h-ish: the slowest one of OpenTTD.
const DEFAULT_SHIP_SPEED: f32 = 24.0;

/// Weight of one unit in 1/16 tonne (`CargoSpec::weight`, `table/cargo_const.h`).
fn unit_weight(cargo: CargoType) -> u32 {
    match cargo {
        CargoType::PASSENGERS => 1,
        CargoType::MAIL => 4,
        CargoType::GOODS => 8,
        _ => 16,
    }
}

fn cargo_weight(vehicle: &Vehicle) -> u32 {
    vehicle.cargo.iter().map(|(cargo, amount)| amount.0.saturating_mul(unit_weight(*cargo)) / 16).sum()
}

impl World {
    fn drive_of(&self, vehicle: &Vehicle) -> Drive {
        match vehicle.kind {
            VehicleKind::Train => {
                let consist = self.train_consists.get(&vehicle.id);
                let engine = consist.map_or_else(TrainEngineDef::default_steam, |c| c.engine.clone());
                let wagons = consist.map_or(&[][..], |c| &c.wagons);
                let wagon_mass = wagons.iter().map(|w| w.def.weight_empty_tonnes).sum::<u32>() + cargo_weight(vehicle);
                let vehicles = wagons.len() as u32 + 1;
                Drive::Ground(GroundDrive::rail(engine.max_speed_kmh, engine.power_hp, engine.weight_tonnes, wagon_mass, vehicles))
            }
            VehicleKind::RoadVehicle => {
                let def = self.road_vehicles.get(&vehicle.id).map_or_else(RoadVehicleDef::default_bus, |c| c.def.clone());
                let mass = def.weight_empty_tonnes + cargo_weight(vehicle);
                Drive::Ground(GroundDrive::road(def.max_speed_kmh * 2, def.power_hp, mass))
            }
            _ => {
                let speed = self.engines.get(&vehicle.engine_id).filter(|e| e.kind == VehicleKind::Ship).map_or(DEFAULT_SHIP_SPEED, |e| e.speed.0);
                Drive::Ship { max_speed: (speed * 2.0) as u16, acceleration: 1 }
            }
        }
    }

    /// Drive a vehicle for one tick. True when it reaches the next tile, so the caller has to move it there.
    pub fn drive_vehicle(&mut self, vehicle_id: VehicleID) -> bool {
        let Some(drive) = self.vehicles.get(&vehicle_id).map(|v| self.drive_of(v)) else {
            return false;
        };
        let Some(vehicle) = self.vehicles.get_mut(&vehicle_id) else {
            return false;
        };
        let reached = vehicle.motion.advance(&drive) > 0;
        let speed = drive.display_speed(vehicle.motion.speed);
        self.show_speed(vehicle_id, speed);
        reached
    }

    /// Stop a vehicle where it is: it has arrived.
    pub fn stop_vehicle(&mut self, vehicle_id: VehicleID) {
        if let Some(vehicle) = self.vehicles.get_mut(&vehicle_id) {
            vehicle.motion = Motion::default();
        }
        self.show_speed(vehicle_id, 0);
    }

    fn show_speed(&mut self, vehicle_id: VehicleID, speed: u16) {
        if let Some(consist) = self.train_consists.get_mut(&vehicle_id) {
            consist.speed_kmh = speed;
        }
        if let Some(consist) = self.road_vehicles.get_mut(&vehicle_id) {
            consist.speed_kmh = speed;
        }
    }
}

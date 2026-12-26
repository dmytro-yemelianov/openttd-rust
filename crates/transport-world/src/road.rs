use serde::{Deserialize, Serialize};
use transport_types::unit::{CargoAmount, Money};
use transport_types::{CargoType, EngineID, RoadBorder, RoadType, VehicleID};

/// Classification of road vehicle types.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum RoadVehicleKind {
    /// Passenger and mail bus
    Bus,
    /// Freight cargo truck
    Truck,
}

/// Specification and performance parameters for a road vehicle.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RoadVehicleDef {
    pub engine_id: EngineID,
    pub name: String,
    pub kind: RoadVehicleKind,
    pub road_type: RoadType,
    pub power_hp: u32,
    pub weight_empty_tonnes: u32,
    pub max_speed_kmh: u16,
    pub capacity: CargoAmount,
    pub cargo_type: CargoType,
    pub cost: Money,
    pub running_cost: Money,
}

impl RoadVehicleDef {
    pub fn default_bus() -> Self {
        Self {
            engine_id: EngineID(101),
            name: "MPS Regal Bus".into(),
            kind: RoadVehicleKind::Bus,
            road_type: RoadType::Standard,
            power_hp: 180,
            weight_empty_tonnes: 12,
            max_speed_kmh: 70,
            capacity: CargoAmount(35),
            cargo_type: CargoType(0), // Passengers
            cost: Money(4500),
            running_cost: Money(80),
        }
    }

    pub fn default_truck() -> Self {
        Self {
            engine_id: EngineID(102),
            name: "Thornycroft Coal Truck".into(),
            kind: RoadVehicleKind::Truck,
            road_type: RoadType::Standard,
            power_hp: 240,
            weight_empty_tonnes: 14,
            max_speed_kmh: 65,
            capacity: CargoAmount(25),
            cargo_type: CargoType(1), // Coal
            cost: Money(5000),
            running_cost: Money(95),
        }
    }

    pub fn default_goods_truck() -> Self {
        Self {
            engine_id: EngineID(103),
            name: "Leyland Box Truck".into(),
            kind: RoadVehicleKind::Truck,
            road_type: RoadType::Standard,
            power_hp: 250,
            weight_empty_tonnes: 13,
            max_speed_kmh: 75,
            capacity: CargoAmount(20),
            cargo_type: CargoType(3), // Goods
            cost: Money(5200),
            running_cost: Money(90),
        }
    }
}

/// Dynamic operating state of a road vehicle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoadVehicleConsist {
    pub vehicle_id: VehicleID,
    pub def: RoadVehicleDef,
    pub speed_kmh: u16,
    pub target_speed_kmh: u16,
    pub current_border: Option<RoadBorder>,
    pub sub_tile: (i16, i16),
}

impl RoadVehicleConsist {
    pub fn new(vehicle_id: VehicleID, def: RoadVehicleDef) -> Self {
        Self {
            vehicle_id,
            def,
            speed_kmh: 0,
            target_speed_kmh: 0,
            current_border: None,
            sub_tile: (8, 8),
        }
    }

    pub fn total_mass_tonnes(&self, cargo_amount: u32) -> u32 {
        self.def.weight_empty_tonnes + cargo_amount
    }

    pub fn compute_acceleration_kmh_s(&self, cargo_amount: u32, slope_grade_pct: i16) -> f32 {
        let mass_kg = self.total_mass_tonnes(cargo_amount) as f32 * 1000.0;
        let v_ms = (self.speed_kmh as f32) / 3.6;

        let max_te_n = (self.def.power_hp as f32 * 30.0).max(10_000.0);
        let power_watts = self.def.power_hp as f32 * 745.7;
        let force_te = if v_ms < 0.5 {
            max_te_n
        } else {
            (power_watts / v_ms).min(max_te_n)
        };

        let force_roll = mass_kg * 9.81 * 0.015;
        let frontal_area = 7.0;
        let drag_coeff = 0.65;
        let force_air = 0.5 * 1.225 * frontal_area * drag_coeff * v_ms * v_ms;
        let force_slope = mass_kg * 9.81 * (slope_grade_pct as f32 / 100.0);

        let net_force = force_te - force_roll - force_air - force_slope;
        let a_ms2 = net_force / mass_kg;
        a_ms2 * 3.6
    }

    pub fn step_speed(&mut self, cargo_amount: u32, dt_seconds: f32, slope_grade_pct: i16) {
        if self.speed_kmh < self.target_speed_kmh {
            let accel = self.compute_acceleration_kmh_s(cargo_amount, slope_grade_pct);
            let delta = accel * dt_seconds;
            if delta > 0.0 {
                let new_speed = (self.speed_kmh as f32 + delta)
                    .min(self.target_speed_kmh as f32)
                    .min(self.def.max_speed_kmh as f32);
                self.speed_kmh = new_speed as u16;
            }
        } else if self.speed_kmh > self.target_speed_kmh {
            let decel = 7.0 * dt_seconds;
            self.speed_kmh = (self.speed_kmh as f32 - decel)
                .max(self.target_speed_kmh as f32)
                .max(0.0) as u16;
        }
    }
}

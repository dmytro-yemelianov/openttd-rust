use serde::{Deserialize, Serialize};
use transport_types::unit::{CargoAmount, Money};
use transport_types::{CargoType, EngineID, RailType, TileIndex, Track, VehicleID};

/// Specification and performance parameters for a railway locomotive engine.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TrainEngineDef {
    pub engine_id: EngineID,
    pub name: String,
    pub rail_type: RailType,
    pub power_hp: u32,
    pub tractive_effort_kn: u32,
    pub max_speed_kmh: u16,
    pub weight_tonnes: u32,
    pub cost: Money,
    pub running_cost: Money,
}

impl TrainEngineDef {
    pub fn default_steam() -> Self {
        Self {
            engine_id: EngineID(1),
            name: "Kirby Paul Tank (Steam)".into(),
            rail_type: RailType::Normal,
            power_hp: 300,
            tractive_effort_kn: 50,
            max_speed_kmh: 64,
            weight_tonnes: 47,
            cost: Money(10_937),
            running_cost: Money(1_093),
        }
    }

    pub fn default_diesel() -> Self {
        Self {
            engine_id: EngineID(2),
            name: "SH '125' (Diesel)".into(),
            rail_type: RailType::Normal,
            power_hp: 4500,
            tractive_effort_kn: 220,
            max_speed_kmh: 200,
            weight_tonnes: 140,
            cost: Money(31_250),
            running_cost: Money(3_859),
        }
    }

    pub fn default_electric() -> Self {
        Self {
            engine_id: EngineID(3),
            name: "'AsiaStar' (Electric)".into(),
            rail_type: RailType::Electrified,
            power_hp: 8000,
            tractive_effort_kn: 300,
            max_speed_kmh: 264,
            weight_tonnes: 190,
            cost: Money(67_187),
            running_cost: Money(4_687),
        }
    }
}

/// Specification for a trailing freight or passenger wagon.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TrainWagonDef {
    pub wagon_id: u32,
    pub name: String,
    pub weight_empty_tonnes: u32,
    pub capacity: CargoAmount,
    pub cargo_type: CargoType,
    pub cost: Money,
}

impl TrainWagonDef {
    pub fn passenger_coach() -> Self {
        Self {
            wagon_id: 1,
            name: "Passenger Carriage".into(),
            weight_empty_tonnes: 25,
            capacity: CargoAmount(40),
            cargo_type: CargoType(0), // Passengers
            cost: Money(1_929),
        }
    }

    pub fn coal_hopper() -> Self {
        Self {
            wagon_id: 2,
            name: "Coal Truck".into(),
            weight_empty_tonnes: 18,
            capacity: CargoAmount(30),
            cargo_type: CargoType(1), // Coal
            cost: Money(1_375),
        }
    }

    /// The wagon model sold under `wagon_id`, if there is one.
    pub fn from_catalogue(wagon_id: u32) -> Option<Self> {
        [Self::passenger_coach(), Self::coal_hopper()]
            .into_iter()
            .find(|def| def.wagon_id == wagon_id)
    }
}

/// An active wagon coupled into a train consist.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TrainWagon {
    pub def: TrainWagonDef,
    pub cargo: Vec<(CargoType, CargoAmount)>,
    pub position: TileIndex,
    pub track: Track,
}

impl TrainWagon {
    pub fn new(def: TrainWagonDef, position: TileIndex, track: Track) -> Self {
        Self {
            def,
            cargo: Vec::new(),
            position,
            track,
        }
    }

    pub fn total_weight_tonnes(&self) -> u32 {
        let cargo_weight: u32 = self.cargo.iter().map(|(_, amt)| amt.0).sum();
        self.def.weight_empty_tonnes + cargo_weight
    }
}

/// Complete multi-vehicle train consist (locomotive + zero or more coupled wagons).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainConsist {
    pub vehicle_id: VehicleID,
    pub engine: TrainEngineDef,
    pub wagons: Vec<TrainWagon>,
    pub speed_kmh: u16,
    pub target_speed_kmh: u16,
    pub current_track: Track,
    pub sub_tile: (i16, i16),
}

impl TrainConsist {
    pub fn new(vehicle_id: VehicleID, engine: TrainEngineDef, _position: TileIndex, track: Track) -> Self {
        Self {
            vehicle_id,
            engine,
            wagons: Vec::new(),
            speed_kmh: 0,
            target_speed_kmh: 0,
            current_track: track,
            sub_tile: (8, 8),
        }
    }

    /// Add a trailing wagon to the consist.
    pub fn attach_wagon(&mut self, wagon: TrainWagon) {
        self.wagons.push(wagon);
    }

    /// Total consist mass in metric tonnes (locomotive + all wagons + all cargo).
    pub fn total_mass_tonnes(&self) -> u32 {
        let wagon_mass: u32 = self.wagons.iter().map(|w| w.total_weight_tonnes()).sum();
        self.engine.weight_tonnes + wagon_mass
    }

    /// Maximum governed speed of the consist in km/h.
    pub fn max_speed_kmh(&self) -> u16 {
        self.engine.max_speed_kmh
    }

    /// Calculate instantaneous net acceleration in km/h per second using OpenTTD physics.
    ///
    /// - Tractive effort: $F_{te} = \min(\text{max\_te}, P / v)$
    /// - Resistance: $F_{res} = F_{roll} + F_{air} + F_{slope}$
    /// - Acceleration: $a = (F_{te} - F_{res}) / M$
    pub fn compute_acceleration_kmh_s(&self, slope_grade_pct: i16) -> f32 {
        let mass_kg = self.total_mass_tonnes() as f32 * 1000.0;
        let v_ms = (self.speed_kmh as f32) / 3.6;

        // 1. Tractive force (N)
        let max_te_n = self.engine.tractive_effort_kn as f32 * 1000.0;
        let power_watts = self.engine.power_hp as f32 * 745.7;
        let force_te = if v_ms < 0.5 {
            max_te_n
        } else {
            (power_watts / v_ms).min(max_te_n)
        };

        // 2. Rolling resistance (N)
        let force_roll = mass_kg * 9.81 * 0.0025;

        // 3. Air resistance (N)
        let frontal_area = 10.0;
        let drag_coeff = 0.35 + (self.wagons.len() as f32 * 0.04);
        let force_air = 0.5 * 1.225 * frontal_area * drag_coeff * v_ms * v_ms;

        // 4. Slope resistance (N)
        let force_slope = mass_kg * 9.81 * (slope_grade_pct as f32 / 100.0);

        let net_force = force_te - force_roll - force_air - force_slope;
        let a_ms2 = net_force / mass_kg;

        // Convert m/s^2 to km/h per second
        a_ms2 * 3.6
    }

    /// Required braking distance in tiles to come to a complete stop from `current_speed`.
    /// Assuming comfortable service deceleration of 1.2 m/s^2 and 1 tile = 16 meters.
    pub fn braking_distance_tiles(&self) -> u32 {
        let v_ms = (self.speed_kmh as f32) / 3.6;
        let decel_ms2 = 1.2;
        let dist_m = (v_ms * v_ms) / (2.0 * decel_ms2);
        ((dist_m / 16.0).ceil() as u32).max(1)
    }

    /// Advance train speed by one simulation step (dt = 0.033s for 30 Hz).
    pub fn step_speed(&mut self, dt_seconds: f32, slope_grade_pct: i16) {
        if self.speed_kmh < self.target_speed_kmh {
            let accel = self.compute_acceleration_kmh_s(slope_grade_pct);
            let delta = accel * dt_seconds;
            if delta > 0.0 {
                let new_speed = (self.speed_kmh as f32 + delta)
                    .min(self.target_speed_kmh as f32)
                    .min(self.engine.max_speed_kmh as f32);
                self.speed_kmh = new_speed as u16;
            }
        } else if self.speed_kmh > self.target_speed_kmh {
            // Service braking: 1.5 m/s^2 = 5.4 km/h/s
            let decel = 5.4 * dt_seconds;
            self.speed_kmh = (self.speed_kmh as f32 - decel)
                .max(self.target_speed_kmh as f32)
                .max(0.0) as u16;
        }
    }
}

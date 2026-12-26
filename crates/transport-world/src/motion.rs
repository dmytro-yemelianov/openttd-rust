//! How fast vehicles go, ported from OpenTTD: speed, acceleration and progress over a tile.
//!
//! Only flat, straight, axis-parallel driving so far: no slopes, curves, bridges' speed limits or braking.

use serde::{Deserialize, Serialize};

/// Steps a vehicle makes to cross a tile (`TILE_SIZE`).
pub const STEPS_PER_TILE: u8 = 16;

/// Progress needed for one step along an axis. C++: vehicle_base.h `TILE_AXIAL_DISTANCE`.
const STEP_PROGRESS: u32 = 192;

/// Where in its movement a vehicle is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Motion {
    /// `Vehicle::cur_speed`: 1 km/h-ish for trains, half of that for road vehicles and ships.
    pub speed: u16,
    /// Fraction of `speed`, in 1/256.
    pub subspeed: u8,
    /// Progress towards the next step.
    pub progress: u8,
    /// Steps made on the current tile, below [`STEPS_PER_TILE`].
    pub step: u8,
}

/// What moves a vehicle on land.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroundDrive {
    max_speed: u16,
    is_train: bool,
    mass: i64,
    /// Watts.
    power: i64,
    /// Tractive effort in newtons.
    max_te: i64,
    air_drag: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    Ship { max_speed: u16, acceleration: u16 },
    Ground(GroundDrive),
}

impl GroundDrive {
    /// `max_speed` in half km/h-ish, `power` in hp, `mass` in tonnes with cargo.
    pub fn road(max_speed: u16, power: u32, mass: u32) -> Self {
        Self::new(max_speed, false, power, mass, mass, 1)
    }

    /// `max_speed` in km/h-ish, `power` in hp, masses in tonnes with cargo, `vehicles` counts engines and wagons.
    pub fn rail(max_speed: u16, power: u32, engine_mass: u32, wagon_mass: u32, vehicles: u32) -> Self {
        Self::new(max_speed, true, power, engine_mass, engine_mass + wagon_mass, vehicles)
    }

    /// C++: ground_vehicle.cpp GroundVehicle::PowerChanged
    fn new(max_speed: u16, is_train: bool, power: u32, powered_mass: u32, mass: u32, vehicles: u32) -> Self {
        const TRACTIVE_EFFORT: i64 = 76; // of every original engine, in 1/256
        const GROUND_ACCELERATION: i64 = 9800;
        let shown = i64::from(if is_train { max_speed } else { max_speed / 2 });
        let drag = if shown <= 10 { 192 } else { (2048 / shown).max(1) };
        Self {
            max_speed,
            is_train,
            mass: i64::from(mass.max(1)),
            power: i64::from(power) * 746,
            max_te: i64::from(powered_mass) * TRACTIVE_EFFORT * GROUND_ACCELERATION / 256,
            air_drag: drag + 3 * drag * i64::from(vehicles) / 20,
        }
    }

    /// Acceleration in 1/256 of a speed unit, for a vehicle that is not braking.
    /// C++: ground_vehicle.cpp GroundVehicle::GetAcceleration
    fn acceleration(&self, speed: u16) -> i64 {
        let speed = i64::from(if self.is_train { speed } else { speed / 2 });
        let (friction, area) = if self.is_train {
            (15 * (512 + speed) / 512, 14)
        } else {
            (75 * (128 + speed) / 128, 6)
        };
        let resistance = 10 * self.mass + self.mass * friction + area * self.air_drag * speed * speed / 1000;
        let force = if speed > 0 {
            (self.power * 18 / (speed * 5)).min(self.max_te)
        } else {
            self.max_te.min(self.power).max(self.mass * 8 + resistance)
        };
        let accel = (force - resistance) / (self.mass * 4);
        match force.cmp(&resistance) {
            std::cmp::Ordering::Equal => 0,
            std::cmp::Ordering::Less => accel.min(-1),
            std::cmp::Ordering::Greater => accel.max(1),
        }
    }
}

impl Drive {
    /// OpenTTD moves a train twice per tick (`Train::Tick`), everything else once.
    pub fn runs_per_tick(&self) -> u8 {
        if matches!(self, Drive::Ground(g) if g.is_train) { 2 } else { 1 }
    }

    /// Speed in km/h-ish, as players see it.
    pub fn display_speed(&self, speed: u16) -> u16 {
        match self {
            Drive::Ground(g) if g.is_train => speed,
            _ => speed / 2,
        }
    }
}

impl Motion {
    /// Drive for one tick. Returns how many tiles were left behind.
    pub fn advance(&mut self, drive: &Drive) -> u8 {
        (0..drive.runs_per_tick()).map(|_| self.run(drive)).sum()
    }

    /// One of the [`Drive::runs_per_tick`] runs. Returns how many tiles were left behind.
    pub fn run(&mut self, drive: &Drive) -> u8 {
        match drive {
            // C++: ship_cmd.cpp ShipAccelerate
            Drive::Ship { max_speed, acceleration } => {
                self.speed = self.speed.saturating_add(*acceleration).min(*max_speed);
            }
            Drive::Ground(ground) => self.update_speed(ground),
        }
        // C++: vehicle_base.h GetAdvanceSpeed
        let total = u32::from(self.speed) * 3 / 4 + u32::from(self.progress);
        self.progress = (total % STEP_PROGRESS) as u8;
        let steps = u32::from(self.step) + total / STEP_PROGRESS;
        self.step = (steps % u32::from(STEPS_PER_TILE)) as u8;
        (steps / u32::from(STEPS_PER_TILE)) as u8
    }

    /// C++: ground_vehicle.hpp DoUpdateSpeed
    fn update_speed(&mut self, ground: &GroundDrive) {
        let min_speed = if ground.is_train { 2 } else { 4 };
        let max_speed = i64::from(ground.max_speed);
        let speed = i64::from(self.speed);
        let total = i64::from(self.subspeed) + ground.acceleration(self.speed);
        self.subspeed = total as u8;
        // Too fast: slow down gradually.
        let limit = if speed > max_speed { (speed - speed / 10 - 1).max(max_speed) } else { max_speed };
        self.speed = (speed + (total >> 8)).min(limit).max(min_speed) as u16;
    }
}

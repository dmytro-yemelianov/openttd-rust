//! How fast vehicles go, ported from OpenTTD: speed, acceleration and progress over a tile.
//!
//! Only flat, straight, axis-parallel movement so far: no slopes, curves or bridges' speed limits; only aircraft brake.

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

/// How fast an aircraft may go in a part of its flight, in km/h-ish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AirLimit {
    /// As fast as it can.
    None,
    /// At once.
    Hard(u16),
    /// Slow down to it gradually.
    Soft(u16),
}

impl AirLimit {
    // The `SPEED_LIMIT_*` constants of OpenTTD, times the plane speed factor.
    pub const TAXI: Self = Self::Hard(50 * PLANE_SPEED);
    pub const APPROACH: Self = Self::Soft(230 * PLANE_SPEED);
    pub const BRAKE: Self = Self::Soft(50 * PLANE_SPEED);
}

/// `vehicle.plane_speed`: aircraft cover a quarter of the distance that their speed says.
const PLANE_SPEED: u16 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    /// `max_speed` in km/h-ish, `acceleration` as in the engine table.
    Air { max_speed: u16, acceleration: u16, limit: AirLimit },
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
    /// OpenTTD moves trains and aircraft twice per tick (`Train::Tick`, `Aircraft::Tick`), everything else once.
    pub fn runs_per_tick(&self) -> u8 {
        match self {
            Drive::Ground(g) if g.is_train => 2,
            Drive::Air { .. } => 2,
            _ => 1,
        }
    }

    /// Speed in km/h-ish, as players see it.
    pub fn display_speed(&self, speed: u16) -> u16 {
        match self {
            Drive::Ground(g) if g.is_train => speed,
            Drive::Air { .. } => speed,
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
            Drive::Air { max_speed, acceleration, limit } => {
                self.update_air_speed(*max_speed, *acceleration, *limit);
                let total = u32::from(self.speed / PLANE_SPEED) + u32::from(self.progress);
                self.progress = total as u8;
                return self.make_steps(total >> 8);
            }
        }
        // C++: vehicle_base.h GetAdvanceSpeed
        let total = u32::from(self.speed) * 3 / 4 + u32::from(self.progress);
        self.progress = (total % STEP_PROGRESS) as u8;
        self.make_steps(total / STEP_PROGRESS)
    }

    fn make_steps(&mut self, steps: u32) -> u8 {
        let steps = u32::from(self.step) + steps;
        self.step = (steps % u32::from(STEPS_PER_TILE)) as u8;
        (steps / u32::from(STEPS_PER_TILE)) as u8
    }

    /// C++: aircraft_cmd.cpp UpdateAircraftSpeed
    fn update_air_speed(&mut self, max_speed: u16, acceleration: u16, limit: AirLimit) {
        let (speed, max_speed) = (u32::from(self.speed), u32::from(max_speed));
        let (mut limit, mut hard) = match limit {
            AirLimit::None => (u32::from(u16::MAX), true),
            AirLimit::Hard(l) => (u32::from(l), true),
            AirLimit::Soft(l) => (u32::from(l), false),
        };
        if max_speed < limit {
            hard &= speed >= limit;
            limit = max_speed;
        }
        let total = u32::from(self.subspeed) + u32::from(acceleration) * 77;
        self.subspeed = total as u8;
        if !hard && speed > limit {
            limit = speed - (speed * speed / 16384 / u32::from(PLANE_SPEED)).max(1);
        }
        self.speed = (speed + (total >> 8)).min(limit) as u16;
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

//! Replays runs that the real OpenTTD played (`tests/oracle/*_run.tsv`, recorded by `tools/port/oracle/record_game.sh`):
//! a bus, a train and a ship leave a depot and drive straight over flat ground.

use transport_world::aviation::AircraftDef;
use transport_world::motion::{AirLimit, Drive, GroundDrive, Motion};

/// Columns: tick, tiles from the depot, speed in km/h-ish.
fn run(name: &str) -> Vec<[i64; 3]> {
    let path = format!("{}/../../tests/oracle/{name}.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let n: Vec<i64> = l.split_whitespace().map(|n| n.parse().unwrap()).collect();
            [n[0], n[1], n[2]]
        })
        .collect()
}

/// Drive until the vehicle is on tile `last`, comparing speed and tile at every tick. `start` is the step of the depot
/// tile on which OpenTTD puts such a vehicle.
fn replay(name: &str, drive: Drive, start: u8, last: i64) {
    let trace = run(name);
    let is_train = name == "rail_run";
    // A depot releases a train at a tick the trace does not hold, so both are aligned on the first shown speed.
    let first = if is_train { trace.iter().position(|r| r[2] > 0).unwrap() } else { 1 };
    let mut motion = Motion { step: start, ..Motion::default() };
    let (mut tile, mut shown) = (0, 0);
    let mut drive_a_tick = || {
        for _ in 0..drive.runs_per_tick() {
            let step = motion.step;
            tile += i64::from(motion.run(&drive));
            // OpenTTD refreshes the speed it shows for a train only when the train makes a step.
            if !is_train || motion.step != step {
                shown = i64::from(drive.display_speed(motion.speed));
            }
        }
        [tile, shown]
    };
    let mut ours = drive_a_tick();
    while is_train && ours[1] == 0 {
        ours = drive_a_tick();
    }
    let mut wrong = Vec::new();
    let mut compared = 0;
    for row in trace[first..].iter().take_while(|r| r[1] < last) {
        compared += 1;
        if ours != row[1..] {
            wrong.push(format!("OpenTTD {row:?}, Rust {ours:?}"));
        }
        ours = drive_a_tick();
    }
    assert!(compared > 500, "{name}: only {compared} ticks compared");
    assert!(wrong.is_empty(), "{name}: {} of {compared} ticks differ\n{}", wrong.len(), wrong[..wrong.len().min(12)].join("\n"));
    println!("{name}: {compared} ticks");
}

#[test]
fn a_bus_drives_as_in_openttd() {
    // MPS Regal Bus: 56 km/h, 90 hp, 42 quarter tonnes, empty.
    let bus = GroundDrive::road(112, 90, 10);
    replay("road_run", Drive::Ground(bus), 6, 22);
}

#[test]
fn a_train_drives_as_in_openttd() {
    // Kirby Paul Tank (64 km/h, 300 hp, 47 t) with two passenger carriages of 25 t, empty.
    let train = GroundDrive::rail(64, 300, 47, 50, 3);
    replay("rail_run", Drive::Ground(train), 4, 30);
}

/// Fly from `motion`, the state at the first row. Returns how many of the later rows agree.
fn flies(mut motion: Motion, limit: AirLimit, rows: &[[i64; 3]], with_tiles: bool) -> usize {
    let plane = AircraftDef::default_propeller();
    let drive = Drive::Air { max_speed: plane.max_speed_kmh, acceleration: plane.acceleration, limit };
    let mut tile = rows[0][1];
    for (i, row) in rows[1..].iter().enumerate() {
        tile -= i64::from(motion.advance(&drive)); // against the axis
        if i64::from(motion.speed) != row[2] || (with_tiles && tile != row[1]) {
            return i;
        }
    }
    rows.len() - 1
}

/// The fraction of speed and progress left from taxiing is not in the trace: some value of each must explain every tick.
fn best(start: Motion, limit: AirLimit, rows: &[[i64; 3]], with_tiles: bool) -> usize {
    let progress = if with_tiles { 0..=255 } else { 0..=0 };
    progress
        .flat_map(|progress| (0..=255).map(move |subspeed| Motion { subspeed, progress, ..start }))
        .map(|motion| flies(motion, limit, rows, with_tiles))
        .max()
        .unwrap()
}

#[test]
fn a_plane_takes_off_flies_and_brakes_as_in_openttd() {
    let trace = run("air_run");
    // Take-off starts from standstill at pixel 61, two steps into tile 3. The end of the runway, where OpenTTD spends
    // a run on choosing the next target, is on tile 0.
    let start = trace.iter().rposition(|r| r[1] == 3 && r[2] == 0).unwrap();
    let end = trace.iter().position(|r| r[1] == 0).unwrap();
    let rows = &trace[start..end];
    assert!(rows.len() > 60, "{} ticks of take-off", rows.len());
    assert_eq!(best(Motion { step: 2, ..Motion::default() }, AirLimit::None, rows, true), rows.len() - 1, "take-off");

    // The straight flight between the targets in the air, from the last tick on tile -7.
    let start = trace.iter().position(|r| r[1] == -8).unwrap() - 1;
    let end = trace.iter().position(|r| r[1] == -56).unwrap();
    let rows = &trace[start..end];
    assert!(rows.len() > 800, "{} ticks of flight", rows.len());
    assert_eq!(best(Motion { speed: 473, step: 15, ..Motion::default() }, AirLimit::None, rows, true), rows.len() - 1, "flight");

    // The brakes after touchdown, down to the last speed above the taxiing limit.
    let start = trace.iter().position(|r| r[1] < -60 && r[2] < 473).unwrap() - 1;
    let end = start + trace[start..].iter().position(|r| r[2] <= 252).unwrap();
    let rows = &trace[start..end];
    assert!(rows.len() > 60, "{} ticks of braking", rows.len());
    assert_eq!(best(Motion { speed: 473, ..Motion::default() }, AirLimit::BRAKE, rows, false), rows.len() - 1, "brakes: {:?}", &rows[..5]);
}

#[test]
fn a_ship_sails_as_in_openttd() {
    // MPS Passenger Ferry: 32 km/h on a sea, 1 unit of acceleration per tick.
    replay("ship_run", Drive::Ship { max_speed: 64, acceleration: 1 }, 8, 23);
}

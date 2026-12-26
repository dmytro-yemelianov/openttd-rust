//! Replays what the real OpenTTD answered (`tests/oracle/*.tsv`, recorded by `tools/port/oracle/record.sh`).

use transport_world_render::coords::{inverse_remap_coords, remap_coords};
use transport_world_render::foundation::{apply_foundation_to_slope, Foundation};
use transport_world_render::slope::Slope;

/// The cases of one trace: (inputs, outputs).
fn cases(trace: &str) -> Vec<(Vec<i32>, Vec<i32>)> {
    let path = format!("{}/../../tests/oracle/{trace}.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let numbers = |s: &str| s.split_whitespace().map(|n| n.parse().unwrap()).collect();
    let found: Vec<_> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split_once("=>").expect("a case has inputs => outputs"))
        .map(|(i, o)| (numbers(i), numbers(o)))
        .collect();
    assert!(!found.is_empty(), "{path} holds no cases");
    found
}

/// Runs every case and reports all that differ, not only the first.
fn replay(trace: &str, rust: impl Fn(&[i32]) -> Vec<i32>) {
    let all = cases(trace);
    let wrong: Vec<String> = all
        .iter()
        .filter(|(i, o)| rust(i) != *o)
        .map(|(i, o)| format!("{i:?}: OpenTTD {o:?}, Rust {:?}", rust(i)))
        .collect();
    assert!(wrong.is_empty(), "{trace}: {} of {} differ\n{}", wrong.len(), all.len(), wrong.join("\n"));
}

#[test]
fn remap_coords_answers_as_openttd() {
    replay("remap_coords", |i| {
        let p = remap_coords(i[0], i[1], i[2]);
        vec![p.x, p.y]
    });
}

#[test]
fn inverse_remap_coords_answers_as_openttd() {
    replay("inverse_remap_coords", |i| {
        let (x, y) = inverse_remap_coords(i[0], i[1]);
        vec![x, y]
    });
}

#[test]
fn apply_foundation_answers_as_openttd() {
    replay("apply_foundation", |i| {
        let foundation = match i[0] {
            0 => Foundation::None,
            1 => Foundation::Leveled,
            2 => Foundation::InclinedX,
            3 => Foundation::InclinedY,
            other => panic!("unknown foundation {other}"),
        };
        let (slope, dz) = apply_foundation_to_slope(foundation, Slope(i[1] as u8));
        vec![slope.0 as i32, dz as i32]
    });
}

#[test]
fn steep_slope_constants_are_the_steep_slopes_of_openttd() {
    let mut steep: Vec<u8> = cases("apply_foundation")
        .iter()
        .map(|(i, _)| i[1] as u8)
        .filter(|s| Slope(*s).is_steep())
        .collect();
    steep.sort_unstable();
    steep.dedup();
    let mut ours = [Slope::N_STEEP.0, Slope::E_STEEP.0, Slope::S_STEEP.0, Slope::W_STEEP.0];
    ours.sort_unstable();
    assert_eq!(ours.to_vec(), steep);
}

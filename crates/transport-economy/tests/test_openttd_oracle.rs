//! Replays what the real OpenTTD answered (`tests/oracle/cargo_income.tsv`, recorded by `tools/port/oracle/record.sh`).

use transport_economy::payment::{transported_goods_income, CargoPaymentParams};
use transport_types::CargoType;

/// Columns: cargo bit, initial payment, two transit periods, pieces, distance, transit periods taken => income.
fn cases() -> Vec<Vec<i64>> {
    let name = "cargo_income";
    let path = format!("{}/../../tests/oracle/{name}.tsv", env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let found: Vec<Vec<i64>> = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split_whitespace().filter(|w| *w != "=>").map(|n| n.parse().unwrap()).collect())
        .collect();
    assert!(!found.is_empty(), "{path} holds no cases");
    found
}

#[test]
fn income_is_that_of_openttd() {
    let wrong: Vec<String> = cases()
        .iter()
        .filter_map(|c| {
            let cargo = CargoPaymentParams {
                initial_payment: c[1] as u16,
                transit_periods: [c[2] as u8, c[3] as u8],
            };
            let ours = transported_goods_income(c[4] as u32, c[5] as u32, c[6] as u32, cargo).0;
            (ours != c[7]).then(|| format!("{c:?}: Rust {ours}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{} differ\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn every_cargo_has_the_price_of_openttd() {
    // OpenTTD's temperate cargo bit => our identifier.
    let ours = [
        (0, CargoType::PASSENGERS),
        (1, CargoType::COAL),
        (2, CargoType::MAIL),
        (3, CargoType::OIL),
        (5, CargoType::GOODS),
        (6, CargoType::GRAIN),
        (7, CargoType::WOOD),
        (8, CargoType::IRON_ORE),
        (9, CargoType::STEEL),
    ];
    for (bit, cargo) in ours {
        let c = cases().into_iter().find(|c| c[0] == bit).unwrap();
        let price = CargoPaymentParams::of(cargo).unwrap_or_else(|| panic!("{cargo:?} has no price"));
        assert_eq!(
            [price.initial_payment as i64, price.transit_periods[0] as i64, price.transit_periods[1] as i64],
            [c[1], c[2], c[3]],
            "{cargo:?}"
        );
    }
}

use transport_types::unit::CargoAmount;
use transport_types::{CargoType, StationID, TileIndex};
use transport_world::definitions::Station;

#[test]
fn test_station_multi_tier_goods_and_ratings() {
    let mut station = Station::new(
        StationID(10),
        "Metropolis Harbor".to_string(),
        vec![TileIndex::new(12, 14)],
    );

    // Initial state: no goods registered
    assert_eq!(station.goods.len(), 0);

    // Add passenger cargo (CargoType 0) and mail cargo (CargoType 2)
    station.add_waiting_cargo(CargoType(0), CargoAmount(120));
    station.add_waiting_cargo(CargoType(2), CargoAmount(45));

    assert_eq!(station.goods.len(), 2);
    assert_eq!(station.get_goods(CargoType(0)).map(|g| g.amount), Some(CargoAmount(120)));
    assert_eq!(station.get_goods(CargoType(2)).map(|g| g.amount), Some(CargoAmount(45)));

    // Verify rating defaults to 130 (~50%)
    assert_eq!(station.get_goods(CargoType(0)).map(|g| g.rating), Some(130));

    // Simulate 120 ticks of inactivity -> rating must decay
    for _ in 0..120 {
        station.tick_ratings();
    }
    let decayed = station.get_goods(CargoType(0)).unwrap().rating;
    assert!(decayed < 130, "Station rating should decay over inactivity");

    // Ship arrives and picks up 80 units of passengers
    let taken = station.take_waiting_cargo(CargoType(0), CargoAmount(80));
    assert_eq!(taken, CargoAmount(80));
    assert_eq!(station.get_goods(CargoType(0)).unwrap().amount, CargoAmount(40));

    // On pickup, rating is boosted and time_since_pickup resets
    let after_pickup = station.get_goods(CargoType(0)).unwrap();
    assert_eq!(after_pickup.time_since_pickup, 0);
    assert!(after_pickup.rating > decayed, "Pickup must boost station rating");

    // Verify independent goods: mail cargo remains untouched at 45
    assert_eq!(station.get_goods(CargoType(2)).unwrap().amount, CargoAmount(45));
}

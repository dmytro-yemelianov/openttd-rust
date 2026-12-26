use transport_types::CargoType;
use transport_world::road::RoadVehicleDef;

#[test]
fn every_road_vehicle_carries_the_cargo_of_its_name() {
    assert_eq!(RoadVehicleDef::default_bus().cargo_type, CargoType::PASSENGERS);
    assert_eq!(RoadVehicleDef::default_truck().cargo_type, CargoType::COAL);
    assert_eq!(RoadVehicleDef::default_goods_truck().cargo_type, CargoType::GOODS);
}

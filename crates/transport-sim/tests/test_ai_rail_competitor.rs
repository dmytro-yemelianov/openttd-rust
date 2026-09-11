use transport_sim::drivers::AiCompanyDriver;
use transport_sim::kernel::Microkernel;
use transport_types::{CompanyID, TileIndex, TownID, VehicleKind};
use transport_world::map::MapSize;
use transport_world::town::Town;

#[test]
fn test_ai_company_driver_lifecycle() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));

    // Seed two towns in the world
    let t1_id = TownID(1);
    let t1 = Town::new(t1_id, "Oakhaven".into(), TileIndex::new(4, 8));
    kernel.world.towns.insert(t1_id, t1);

    let t2_id = TownID(2);
    let t2 = Town::new(t2_id, "Pine Bluff".into(), TileIndex::new(14, 8));
    kernel.world.towns.insert(t2_id, t2);

    // Register AI competitor driver for Company 2
    let ai_company_id = CompanyID(2);
    let ai_driver = AiCompanyDriver::new(ai_company_id, "Pacific Frontier Rail");
    kernel.register_driver(ai_driver);

    // Step 1: Initial tick triggers Surveying and starts building stations
    kernel.tick().unwrap();
    assert!(kernel.world.companies.contains_key(&ai_company_id));
    assert_eq!(kernel.world.stations.len(), 2);

    // Step 2..N: Construction of rail corridor across ticks
    // Corridor length is around 7-9 tiles between (5, 8) and (13, 8)
    for _ in 0..15 {
        kernel.tick().unwrap();
    }

    // Verify train deployed
    let ai_vehicles: Vec<_> = kernel
        .world
        .vehicles
        .values()
        .filter(|v| v.company_id == ai_company_id)
        .collect();
    assert_eq!(ai_vehicles.len(), 1);
    assert_eq!(ai_vehicles[0].kind, VehicleKind::Train);

    // Verify train consist with wagon
    let consist = kernel
        .world
        .train_consists
        .get(&ai_vehicles[0].id)
        .expect("AI train must have registered consist");
    assert_eq!(consist.wagons.len(), 1);

    // Verify AI company operating and earning revenue
    for _ in 0..30 {
        kernel.tick().unwrap();
    }

    let company = kernel.world.companies.get(&ai_company_id).unwrap();
    assert!(company.money.0 > 0, "AI company should maintain positive cash");
}

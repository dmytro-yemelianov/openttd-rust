use transport_sim::{Command, CommandResult, CommandSuccess, Simulator};
use transport_types::{
    EngineID, Money, RailType, TileIndex, Track, VehicleKind,
};
use transport_world::map::MapSize;
use transport_world::train::TrainWagonDef;

#[test]
fn test_train_purchase_populates_consist_and_attaches_wagons() {
    let mut sim = Simulator::new(MapSize::new(10, 10));

    // Setup company with funds
    let company_id = match sim.process_command(Command::CreateCompany {
        name: "Railways Ltd".into(),
        money: Money(100_000),
        color: 0x00FF00,
    }) {
        CommandResult::Success(CommandSuccess::CompanyCreated(id)) => id,
        _ => panic!("Expected company created"),
    };

    // Create an order list
    let order_list_id = match sim.process_command(Command::CreateOrderList {}) {
        CommandResult::Success(CommandSuccess::OrderListCreated(id)) => id,
        _ => panic!("Expected order list created"),
    };

    let track_tile = TileIndex::new(3, 3);
    // Build rail track X
    sim.process_command(Command::BuildRail {
        company_id,
        tile: track_tile,
        track: Track::X,
        rail_type: RailType::Normal,
    });

    // Purchase train vehicle
    let purchase_res = sim.process_command(Command::PurchaseVehicle {
        company_id,
        engine_id: EngineID(1),
        kind: VehicleKind::Train,
        position: track_tile,
        order_list_id,
    });

    let vid = match purchase_res {
        CommandResult::Success(CommandSuccess::VehiclePurchased(id)) => id,
        other => panic!("Expected vehicle purchased, got: {other:?}"),
    };

    // Verify train consist was automatically registered
    let consist = sim.world.train_consists.get(&vid).expect("TrainConsist must be registered");
    assert_eq!(consist.vehicle_id, vid);
    assert_eq!(consist.current_track, Track::X);
    assert_eq!(consist.wagons.len(), 0);

    // Attach a passenger coach wagon
    let attach_res = sim.process_command(Command::AttachWagon {
        company_id,
        vehicle_id: vid,
        wagon_def: TrainWagonDef::passenger_coach(),
    });
    assert_eq!(attach_res, CommandResult::Success(CommandSuccess::WagonAttached(vid)));

    // Verify wagon coupled into consist
    let updated_consist = sim.world.train_consists.get(&vid).unwrap();
    assert_eq!(updated_consist.wagons.len(), 1);
    assert_eq!(updated_consist.wagons[0].def.name, "Passenger Coach");
    assert_eq!(updated_consist.wagons[0].position, track_tile);
}

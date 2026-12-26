use transport_sim::{Command, CommandFailure, CommandResult, CommandSuccess, Simulator};
use transport_types::{
    EngineID, Money, RailType, TileIndex, Track, VehicleID, VehicleKind,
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
    assert_eq!(updated_consist.wagons[0].def.name, "Passenger Carriage");
    assert_eq!(updated_consist.wagons[0].position, track_tile);
}

/// Regression for Task 7d, Defect 2: `Simulator::process_command_unified`'s
/// `Command::AttachWagon` arm debited the company for `wagon_def.cost`
/// *before* confirming `vehicle_id` names a live entry in
/// `self.world.train_consists`. Attaching a wagon to a vehicle that was never
/// purchased as a train (or does not exist at all) therefore silently took
/// the player's money and attached nothing -- a `Failure(VehicleNotFound)`
/// that still mutated state, violating `memory/safeguards.md` section 4
/// ("Failed commands must mutate zero state"). Fixed by validating the
/// consist exists before checking affordability or charging.
#[test]
fn test_attach_wagon_to_nonexistent_consist_charges_nothing() {
    let mut sim = Simulator::new(MapSize::new(10, 10));

    let company_id = match sim.process_command(Command::CreateCompany {
        name: "Railways Ltd".into(),
        money: Money(100_000),
        color: 0x00FF00,
    }) {
        CommandResult::Success(CommandSuccess::CompanyCreated(id)) => id,
        other => panic!("Expected company created, got {other:?}"),
    };

    let money_before = sim.world.companies[&company_id].money;
    assert!(sim.world.train_consists.is_empty());

    // No vehicle was ever purchased, so VehicleID(0) names no train consist.
    let bogus_vehicle_id = VehicleID(0);
    let result = sim.process_command(Command::AttachWagon {
        company_id,
        vehicle_id: bogus_vehicle_id,
        wagon_def: TrainWagonDef::passenger_coach(),
    });

    assert_eq!(
        result,
        CommandResult::Failure(CommandFailure::VehicleNotFound(bogus_vehicle_id)),
        "attaching a wagon to a nonexistent consist must fail, not succeed"
    );
    assert_eq!(
        sim.world.companies[&company_id].money, money_before,
        "a rejected AttachWagon must leave the company's balance EXACTLY unchanged \
         -- under the defect, the wagon's cost was debited before the consist's \
         existence was checked"
    );
    assert!(
        sim.world.train_consists.is_empty(),
        "a rejected AttachWagon must not create or mutate any TrainConsist"
    );
}

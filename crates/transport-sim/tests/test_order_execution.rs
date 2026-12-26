use transport_sim::{Command, CommandResult, CommandSuccess, Simulator};
use transport_types::enum_::{OrderType, VehicleKind, VehicleState};
use transport_types::unit::Money;
use transport_types::{EngineID, OrderIndex, StationID, TileIndex};
use transport_world::map::MapSize;

fn unwrap_success(result: CommandResult) -> CommandSuccess {
    match result {
        CommandResult::Success(s) => s,
        CommandResult::Failure(f) => panic!("Command failed: {f:?}"),
    }
}

#[test]
fn test_order_execution_delete_and_clone_commands() {
    let mut sim = Simulator::new(MapSize::new(16, 16));
    let r_comp = unwrap_success(sim.process_command(Command::CreateCompany {
        name: "Freight Co".to_string(),
        money: Money(100_000),
        color: 1,
    }));
    let cid = match r_comp {
        CommandSuccess::CompanyCreated(id) => id,
        other => panic!("Expected CompanyCreated, got {other:?}"),
    };

    // Create Order List
    let r1 = unwrap_success(sim.process_command(Command::CreateOrderList {}));
    let olid = match r1 {
        CommandSuccess::OrderListCreated(id) => id,
        other => panic!("Expected OrderListCreated, got {other:?}"),
    };

    // Add 3 orders
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id: olid,
        order: OrderType::GoToStation {
            station_id: StationID(1),
            conditions: None,
        },
    }));
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id: olid,
        order: OrderType::GoToStation {
            station_id: StationID(2),
            conditions: None,
        },
    }));
    unwrap_success(sim.process_command(Command::AddOrderToList {
        order_list_id: olid,
        order: OrderType::GoToStation {
            station_id: StationID(3),
            conditions: None,
        },
    }));

    assert_eq!(sim.world.order_lists.get(&olid).unwrap().len(), 3);

    // Delete middle order (index 1)
    let r_del = unwrap_success(sim.process_command(Command::DeleteOrderFromList {
        order_list_id: olid,
        order_index: OrderIndex(1),
    }));
    assert_eq!(r_del, CommandSuccess::OrderDeleted);

    let list = sim.world.order_lists.get(&olid).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(
        list[0],
        OrderType::GoToStation {
            station_id: StationID(1),
            conditions: None,
        }
    );
    assert_eq!(
        list[1],
        OrderType::GoToStation {
            station_id: StationID(3),
            conditions: None,
        }
    );

    // Clone order list
    let r_clone = unwrap_success(sim.process_command(Command::CloneOrderList { source_id: olid }));
    let cloned_id = match r_clone {
        CommandSuccess::OrderListCloned(id) => id,
        other => panic!("Expected OrderListCloned, got {other:?}"),
    };
    assert_ne!(cloned_id, olid);

    let cloned_list = sim.world.order_lists.get(&cloned_id).unwrap();
    assert_eq!(cloned_list.len(), 2);
    assert_eq!(
        cloned_list[0],
        OrderType::GoToStation {
            station_id: StationID(1),
            conditions: None,
        }
    );
    assert_eq!(
        cloned_list[1],
        OrderType::GoToStation {
            station_id: StationID(3),
            conditions: None,
        }
    );

    // Purchase vehicle sharing cloned list
    let r_veh = unwrap_success(sim.process_command(Command::PurchaseVehicle {
        company_id: cid,
        engine_id: EngineID(1),
        kind: VehicleKind::Ship,
        position: TileIndex::new(0, 0),
        order_list_id: cloned_id,
    }));
    let vid = match r_veh {
        CommandSuccess::VehiclePurchased(v) => v,
        other => panic!("Expected VehiclePurchased, got {other:?}"),
    };

    // Vehicle starts with None until first scheduled order advance
    assert_eq!(sim.world.vehicles.get(&vid).unwrap().current_order, None);
    // When destination station does not exist, advance_vehicle_orders skips it and sets next order (1)
    sim.advance_vehicle_orders(vid);
    assert_eq!(
        sim.world.vehicles.get(&vid).unwrap().current_order,
        Some(OrderIndex(1))
    );
    // When order 1 station also does not exist, it wraps around to next order (0)
    sim.advance_vehicle_orders(vid);
    assert_eq!(
        sim.world.vehicles.get(&vid).unwrap().current_order,
        Some(OrderIndex(0))
    );
    // And next skips again to (1)
    sim.advance_vehicle_orders(vid);
    assert_eq!(
        sim.world.vehicles.get(&vid).unwrap().current_order,
        Some(OrderIndex(1))
    );

    // Tick simulation once and verify vehicle state remains valid
    sim.tick();
    assert_eq!(
        sim.world.vehicles.get(&vid).unwrap().state,
        VehicleState::Idle
    );
}

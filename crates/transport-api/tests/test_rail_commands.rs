use std::sync::Arc;
use transport_api::driver::ApiSubsystemDriver;
use transport_api::ingress::CommandQueue;
use transport_api::ring::EventRingBuffer;
use transport_api::Event;
use transport_sim::kernel::Microkernel;
use transport_sim::{Command, CommandResult, CommandSuccess, Simulator};
use transport_types::{
    CapabilityToken, CompanyID, Money, RailType, SignalType, TileIndex, TileKind, Track, TrackBits,
};
use transport_world::map::{MapSize, RailTileInfo};

#[test]
fn test_rail_commands_api_driver_integration() {
    let mut kernel = Microkernel::new(MapSize::new(20, 20));
    let command_queue = Arc::new(CommandQueue::new());
    let event_ring = Arc::new(EventRingBuffer::new(64));

    let driver = ApiSubsystemDriver::new(Arc::clone(&command_queue), Arc::clone(&event_ring));
    kernel.register_driver(driver);

    let mut consumer = event_ring.consumer();

    // 1. Create company
    let company_id = CompanyID(1);
    command_queue.submit(
        1,
        company_id,
        Command::CreateCompany {
            name: "Iron Rail Co".into(),
            money: Money(100_000),
            color: 0x00FF00,
        },
        CapabilityToken::System,
    );

    kernel.tick().unwrap();
    let (events, _) = consumer.drain_available();
    assert_eq!(events.len(), 1);
    // Allocated by `World::next_company_id_checked` (Task 7d) from the
    // highest existing `CompanyID`, i.e. `CompanyID(0)` in an empty world --
    // NOT the `CompanyID(1)` used above purely to route/authorize the
    // command.
    let company_id = *kernel
        .world
        .companies
        .keys()
        .next()
        .expect("company must exist");

    // 2. Build Rail tracks
    let tile_a = TileIndex::new(5, 5);
    let tile_b = TileIndex::new(5, 6);

    command_queue.submit(
        2,
        company_id,
        Command::BuildRail {
            company_id,
            tile: tile_a,
            track: Track::X,
            rail_type: RailType::Normal,
        },
        CapabilityToken::Company(company_id),
    );
    command_queue.submit(
        3,
        company_id,
        Command::BuildRail {
            company_id,
            tile: tile_b,
            track: Track::X,
            rail_type: RailType::Normal,
        },
        CapabilityToken::Company(company_id),
    );

    kernel.tick().unwrap();
    let (events, _) = consumer.drain_available();
    assert_eq!(events.len(), 2);

    match &*events[0] {
        Event::RailBuilt {
            tile,
            track,
            rail_type,
            ..
        } => {
            assert_eq!(*tile, tile_a);
            assert_eq!(*track, Track::X);
            assert_eq!(*rail_type, RailType::Normal);
        }
        _ => panic!("Expected RailBuilt event"),
    }

    // Verify world map updated
    let tile_ref = kernel.world.map.get(tile_a).unwrap();
    assert_eq!(tile_ref.base.kind, TileKind::Rail);
    let info = RailTileInfo::decode(tile_ref.extension.data);
    assert_eq!(info.tracks, TrackBits::X);

    // 3. Build Signal
    command_queue.submit(
        4,
        company_id,
        Command::BuildSignal {
            company_id,
            tile: tile_a,
            signal: SignalType::PathSignal,
            one_way: false,
        },
        CapabilityToken::Company(company_id),
    );

    kernel.tick().unwrap();
    let (events, _) = consumer.drain_available();
    assert_eq!(events.len(), 1);

    match &*events[0] {
        Event::SignalBuilt {
            tile,
            signal,
            one_way,
            ..
        } => {
            assert_eq!(*tile, tile_a);
            assert_eq!(*signal, SignalType::PathSignal);
            assert!(!one_way);
        }
        _ => panic!("Expected SignalBuilt event"),
    }

    // 4. Remove Rail
    command_queue.submit(
        5,
        company_id,
        Command::RemoveRail {
            company_id,
            tile: tile_b,
            track: Track::X,
        },
        CapabilityToken::Company(company_id),
    );

    kernel.tick().unwrap();
    let (events, _) = consumer.drain_available();
    assert_eq!(events.len(), 1);

    match &*events[0] {
        Event::RailRemoved { tile, track, .. } => {
            assert_eq!(*tile, tile_b);
            assert_eq!(*track, Track::X);
        }
        _ => panic!("Expected RailRemoved event"),
    }

    let tile_ref_b = kernel.world.map.get(tile_b).unwrap();
    assert_eq!(tile_ref_b.base.kind, TileKind::Clear);
}

#[test]
fn test_simulator_unified_rail_command_economics() {
    let mut sim = Simulator::new(MapSize::new(10, 10));
    // Setup company with 500 money
    let create_res = sim.process_command_unified(&Command::CreateCompany {
        name: "Budget Rail".into(),
        money: Money(500),
        color: 0x123456,
    });
    let company_id = match create_res {
        CommandResult::Success(CommandSuccess::CompanyCreated(id)) => id,
        _ => panic!("Expected company created"),
    };

    let tile = TileIndex::new(3, 3);

    // 1. Build Rail (electrified costs 150)
    let res = sim.process_command_unified(&Command::BuildRail {
        company_id,
        tile,
        track: Track::Y,
        rail_type: RailType::Electrified,
    });
    assert_eq!(
        res,
        CommandResult::Success(CommandSuccess::RailBuilt {
            tile,
            track: Track::Y
        })
    );
    assert_eq!(sim.world.companies.get(&company_id).unwrap().money, Money(350));

    // 2. Build Signal (costs 65)
    let res = sim.process_command_unified(&Command::BuildSignal {
        company_id,
        tile,
        signal: SignalType::PathSignal,
        one_way: true,
    });
    assert_eq!(
        res,
        CommandResult::Success(CommandSuccess::SignalBuilt {
            tile,
            signal: SignalType::PathSignal
        })
    );
    assert_eq!(sim.world.companies.get(&company_id).unwrap().money, Money(285));

    // 3. Remove Rail
    let res = sim.process_command_unified(&Command::RemoveRail {
        company_id,
        tile,
        track: Track::Y,
    });
    assert_eq!(
        res,
        CommandResult::Success(CommandSuccess::RailRemoved {
            tile,
            track: Track::Y
        })
    );
}

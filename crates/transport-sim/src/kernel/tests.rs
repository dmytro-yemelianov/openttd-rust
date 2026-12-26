use crate::drivers::{EconomyDriver, LogisticsDriver, MovementDriver};
use crate::kernel::*;
use std::sync::Arc;
use transport_types::enum_::{OrderType, VehicleKind, VehicleState};
use transport_types::{
    CapabilityToken, CargoAmount, CargoPacketID, CargoType, CompanyID, EngineID, Money,
    OrderListID, ServiceId, ServicePriority, StationID, TileIndex, Ticks, VehicleID,
};
use transport_world::cargo_packet::CargoPacket;
use transport_world::definitions::{GoodsEntry, Station};
use transport_world::entities::{Company, Vehicle};
use transport_world::map::MapSize;

struct TraceDriver {
    id: ServiceId,
    priority: ServicePriority,
    execution_trace: Arc<std::sync::Mutex<Vec<ServiceId>>>,
}

impl SubsystemDriver for TraceDriver {
    fn id(&self) -> ServiceId {
        self.id
    }

    fn priority(&self) -> ServicePriority {
        self.priority
    }

    fn execute_phase(&mut self, phase: Phase, _ctx: &mut KernelContext) -> Result<(), DriverError> {
        if phase == Phase::Drivers {
            self.execution_trace.lock().unwrap().push(self.id);
        }
        Ok(())
    }
}

#[test]
fn test_microkernel_deterministic_driver_priority_order() {
    let mut kernel = Microkernel::new(MapSize::new(10, 10));
    let trace = Arc::new(std::sync::Mutex::new(Vec::new()));

    // Register drivers out of priority order: Low, Critical, High
    kernel.register_driver(TraceDriver {
        id: ServiceId::Economy,
        priority: ServicePriority::LOW,
        execution_trace: Arc::clone(&trace),
    });
    kernel.register_driver(TraceDriver {
        id: ServiceId::Storage,
        priority: ServicePriority::CRITICAL,
        execution_trace: Arc::clone(&trace),
    });
    kernel.register_driver(TraceDriver {
        id: ServiceId::Movement,
        priority: ServicePriority::HIGH,
        execution_trace: Arc::clone(&trace),
    });

    kernel.tick().expect("Microkernel tick failed");

    let recorded = trace.lock().unwrap().clone();
    assert_eq!(
        recorded,
        vec![ServiceId::Storage, ServiceId::Movement, ServiceId::Economy],
        "Drivers must execute strictly in priority order (Critical -> High -> Low)"
    );
}

#[test]
fn test_microkernel_capability_enforcement_rejects_unauthorized_mutation() {
    let mut kernel = Microkernel::new(MapSize::new(10, 10));
    kernel.world.companies.insert(
        CompanyID(1),
        Company::new(CompanyID(1), "Co 1".into(), Money(1000), 0x0000FF),
    );
    kernel.world.companies.insert(
        CompanyID(2),
        Company::new(CompanyID(2), "Co 2".into(), Money(1000), 0xFF0000),
    );

    struct RogueDriver;
    impl SubsystemDriver for RogueDriver {
        fn id(&self) -> ServiceId {
            ServiceId::Custom(99)
        }
        fn priority(&self) -> ServicePriority {
            ServicePriority::NORMAL
        }
        fn execute_phase(
            &mut self,
            phase: Phase,
            ctx: &mut KernelContext,
        ) -> Result<(), DriverError> {
            if phase == Phase::Drivers {
                // Token for Company 1 trying to deduct money from Company 2
                ctx.stage_intent(
                    CapabilityToken::Company(CompanyID(1)),
                    KernelIntent::DeductCost {
                        company_id: CompanyID(2),
                        amount: Money(500),
                    },
                );
            }
            Ok(())
        }
    }

    kernel.register_driver(RogueDriver);
    let res = kernel.tick();

    assert!(
        res.is_err(),
        "Rogue driver attempting unauthorized cross-company mutation must be rejected"
    );
    assert_eq!(
        kernel.world.companies.get(&CompanyID(2)).unwrap().money,
        Money(1000),
        "Company 2 treasury must remain untouched"
    );
}

#[test]
fn test_microkernel_movement_and_logistics_slice() {
    let mut kernel = Microkernel::new(MapSize::new(30, 30));
    let comp_id = CompanyID(0);
    kernel.world.companies.insert(
        comp_id,
        Company::new(comp_id, "Marine Ltd".into(), Money(50000), 0x0000FF),
    );

    // Create 2 dock stations: (5, 5) and (8, 5)
    let st1_id = StationID(0);
    let st2_id = StationID(1);
    let mut st1 = Station::new(st1_id, "Dock Alpha".into(), vec![TileIndex::new(5, 5)]);
    st1.company_id = Some(comp_id);
    let mut goods1 = GoodsEntry::new(CargoType(1));
    goods1.amount = CargoAmount(40);
    st1.goods.push(goods1);

    let mut st2 = Station::new(st2_id, "Dock Beta".into(), vec![TileIndex::new(8, 5)]);
    st2.company_id = Some(comp_id);

    kernel.world.stations.insert(st1_id, st1);
    kernel.world.stations.insert(st2_id, st2);
    kernel
        .world
        .map
        .set_station_at(TileIndex::new(5, 5), st1_id, Some(comp_id))
        .unwrap();
    kernel
        .world
        .map
        .set_station_at(TileIndex::new(8, 5), st2_id, Some(comp_id))
        .unwrap();
    kernel
        .world
        .tile_to_station
        .insert(TileIndex::new(5, 5), st1_id);
    kernel
        .world
        .tile_to_station
        .insert(TileIndex::new(8, 5), st2_id);

    // Schedule: First visit Dock Alpha (load), then Go to Dock Beta (unload)
    let o_list_id = OrderListID(0);
    kernel.world.order_lists.insert(
        o_list_id,
        vec![
            OrderType::GoToStation {
                station_id: st1_id,
                conditions: None,
            },
            OrderType::GoToStation {
                station_id: st2_id,
                conditions: None,
            },
        ],
    );

    let ship_id = VehicleID(0);
    let mut ship = Vehicle::new(
        ship_id,
        comp_id,
        EngineID(0),
        VehicleKind::Ship,
        TileIndex::new(5, 5),
        o_list_id,
    );
    ship.state = VehicleState::Idle;
    kernel.world.vehicles.insert(ship_id, ship);

    kernel.register_driver(MovementDriver::new());
    kernel.register_driver(LogisticsDriver::new());
    kernel.register_driver(EconomyDriver::new());

    // Tick 1: Ship at Dock Alpha: order 0 targets Dock Alpha -> transitions to Loading and loads 40 units
    kernel.tick().unwrap();
    let loaded = kernel.world.vehicles.get(&ship_id).unwrap().cargo.clone();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].1, CargoAmount(40));

    // Ticks: Ship travels towards Dock Beta until it reaches (8, 5)
    for _ in 0..10 {
        kernel.tick().unwrap();
        if kernel.world.vehicles.get(&ship_id).unwrap().position == TileIndex::new(8, 5) {
            break;
        }
    }

    let ship_pos = kernel.world.vehicles.get(&ship_id).unwrap().position;
    assert_eq!(
        ship_pos,
        TileIndex::new(8, 5),
        "Ship should reach Dock Beta"
    );

    // When at Dock Beta: Unload has happened and company earned delivery revenue
    let company_money = kernel.world.companies.get(&comp_id).unwrap().money;
    assert!(
        company_money.0 > 50000,
        "Company must earn delivery revenue on cargo delivery"
    );
}

/// `KernelIntent::TransferCargo` is a second mutation path for
/// `vehicle.cargo`, separate from the tick-driven `LogisticsDriver` covered
/// above -- it is how `Command::LoadCargo`/`Command::UnloadCargo` reach the
/// `Microkernel` (via `transport-api`'s `CommandDriver`, which stages exactly
/// this intent). Unlike the `Simulator::process_command` handling of those
/// same commands, this commit path did not maintain `vehicle.packets`
/// alongside `vehicle.cargo`, so the invariant documented on `Vehicle::packets`
/// (`packets` accounts for exactly the cargo in `cargo`) did not hold here.
/// This test guards the fix: loading must create a matching packet, and
/// unloading must remove the same amount from `packets`, oldest packet
/// first.
#[test]
fn kernel_transfer_cargo_keeps_packets_in_step_with_cargo() {
    let mut kernel = Microkernel::new(MapSize::new(16, 16));
    let company_id = CompanyID(1);
    kernel.world.companies.insert(
        company_id,
        Company::new(company_id, "Kernel Freight".into(), Money(100_000), 0x00FF00),
    );

    let station_id = StationID(1);
    let mut station = Station::new(station_id, "Harbor".into(), vec![TileIndex::new(3, 3)]);
    station.company_id = Some(company_id);
    let mut goods = GoodsEntry::new(CargoType(0));
    goods.amount = CargoAmount(100);
    station.goods.push(goods);
    kernel.world.stations.insert(station_id, station);

    let vehicle_id = VehicleID(1);
    let vehicle = Vehicle::new(
        vehicle_id,
        company_id,
        EngineID(1),
        VehicleKind::Ship,
        TileIndex::new(3, 3),
        OrderListID(0),
    );
    kernel.world.vehicles.insert(vehicle_id, vehicle);

    /// Stages a `TransferCargo` load on tick 0 and a partial unload on tick 1,
    /// exactly as `transport-api`'s `CommandDriver` would in response to
    /// `Command::LoadCargo`/`Command::UnloadCargo`.
    struct CargoCommandDriver {
        vehicle_id: VehicleID,
        station_id: StationID,
    }
    impl SubsystemDriver for CargoCommandDriver {
        fn id(&self) -> ServiceId {
            ServiceId::Custom(42)
        }
        fn priority(&self) -> ServicePriority {
            ServicePriority::NORMAL
        }
        fn execute_phase(
            &mut self,
            phase: Phase,
            ctx: &mut KernelContext,
        ) -> Result<(), DriverError> {
            if phase != Phase::Drivers {
                return Ok(());
            }
            if ctx.tick.0 == 0 {
                ctx.stage_intent(
                    CapabilityToken::System,
                    KernelIntent::TransferCargo {
                        vehicle_id: self.vehicle_id,
                        station_id: self.station_id,
                        cargo_type: CargoType(0),
                        amount: CargoAmount(50),
                        is_load: true,
                    },
                );
            } else if ctx.tick.0 == 1 {
                ctx.stage_intent(
                    CapabilityToken::System,
                    KernelIntent::TransferCargo {
                        vehicle_id: self.vehicle_id,
                        station_id: self.station_id,
                        cargo_type: CargoType(0),
                        amount: CargoAmount(20),
                        is_load: false,
                    },
                );
            }
            Ok(())
        }
    }

    kernel.register_driver(CargoCommandDriver {
        vehicle_id,
        station_id,
    });

    // Tick 0: load 50 units through the TransferCargo intent.
    kernel.tick().expect("microkernel tick failed");
    let vehicle = kernel.world.vehicles.get(&vehicle_id).unwrap();
    let loaded: u32 = vehicle.cargo.iter().map(|(_, a)| a.0).sum();
    assert_eq!(loaded, 50, "TransferCargo load must have loaded cargo");
    let mut cargo_after_load = vehicle.cargo.clone();
    cargo_after_load.sort_by_key(|(t, _)| t.0);
    assert_eq!(
        vehicle.packets.totals(),
        cargo_after_load,
        "Kernel TransferCargo load must create a matching packet, not just update the aggregate"
    );
    let packet_units_after_load = vehicle.packets.total_count();

    // Tick 1: partially unload 20 of the 50 units through the same intent path.
    kernel.tick().expect("microkernel tick failed");
    let vehicle = kernel.world.vehicles.get(&vehicle_id).unwrap();
    let remaining: u32 = vehicle.cargo.iter().map(|(_, a)| a.0).sum();
    assert_eq!(remaining, 30, "sanity check: 50 - 20 == 30 in cargo");
    let mut cargo_after_unload = vehicle.cargo.clone();
    cargo_after_unload.sort_by_key(|(t, _)| t.0);
    assert_eq!(
        vehicle.packets.totals(),
        cargo_after_unload,
        "Kernel TransferCargo unload must remove the same amount from packets as it \
         removes from cargo, not leave stale packets behind"
    );
    let packet_units_after_unload = vehicle.packets.total_count();
    assert!(
        packet_units_after_unload < packet_units_after_load,
        "packets must shrink on unload: {packet_units_after_unload} was not less than {packet_units_after_load}"
    );
}

/// Task 3 fix round 2: `kernel_transfer_cargo_keeps_packets_in_step_with_cargo`
/// (above) only checks packet/cargo bookkeeping, never a balance delta -- of
/// the four revenue-crediting sites Task 3 exists to fix, the Kernel
/// `TransferCargo` unload commit was the only one pinned by assumption
/// rather than by a value-asserting test. This test closes that gap: it
/// asserts the company's balance moves by the *exact*, hand-computed
/// `delivery_revenue` result for a known count/distance/transit, not a
/// recomputation of the formula inside the test (which could not catch a
/// wrong argument being passed at the call site). It also drives an
/// identical delivery through the automatic `LogisticsDriver` path and
/// asserts the two pay the same fare -- both harnesses are the same
/// `Microkernel`, so a direct parity assertion is practical here (unlike the
/// `Simulator` vs. `Command::UnloadCargo` comparison in
/// `test_delivery_revenue.rs`, which compares two different engines).
#[test]
fn kernel_transfer_cargo_unload_pays_the_expected_revenue_and_matches_the_logistics_path() {
    // 25 units of CargoType(0), loaded at a station 7 tiles from the
    // delivery tile, delivered 7 ticks after loading. CargoType(0) is
    // unregistered in both scenarios below, so `delivery_revenue` resolves
    // its payment fields to the tuning defaults: payment_factor 150,
    // payment_factor_percentage 100, penalty_factor 0.
    //
    // Hand-computed expected revenue, following delivery_revenue's exact
    // order of operations (count * distance * factor * percentage /
    // PERCENT_BASE * decay / PERMILLE_BASE / REVENUE_SCALE_DIVISOR), with
    // transit_ticks = 7 falling in the "< 50 ticks" decay bucket (1300
    // permille):
    //   25 * 7               = 175
    //   175 * 150             = 26250
    //   26250 * 100 / 100     = 26250     (percentage, no-op)
    //   26250 * 1300 / 1000   = 34125     (decay)
    //   34125 / 1000          = 34        (REVENUE_SCALE_DIVISOR; truncates)
    const EXPECTED_REVENUE: i64 = 34;

    let source = StationID(1);
    let source_tile = TileIndex::new(2, 2);
    let destination = StationID(2);
    let destination_tile = TileIndex::new(9, 2); // 7 tiles east of source_tile

    // --- Scenario A: an explicit TransferCargo unload intent, staged directly. ---
    let mut kernel_a = Microkernel::new(MapSize::new(16, 16));
    let company_a = CompanyID(1);
    kernel_a.world.companies.insert(
        company_a,
        Company::new(company_a, "Kernel Revenue Co".into(), Money(100_000), 0x00FF00),
    );
    kernel_a.world.stations.insert(
        source,
        Station::new(source, "Source".into(), vec![source_tile]),
    );
    kernel_a.world.stations.insert(
        destination,
        Station::new(destination, "Destination".into(), vec![destination_tile]),
    );

    let vehicle_a = VehicleID(1);
    let mut vehicle = Vehicle::new(
        vehicle_a,
        company_a,
        EngineID(1),
        VehicleKind::Ship,
        destination_tile,
        OrderListID(0),
    );
    vehicle.cargo.push((CargoType(0), CargoAmount(25)));
    vehicle
        .packets
        .push(CargoPacket::new(CargoPacketID(1), CargoType(0), 25, source, Ticks(3)));
    kernel_a.world.vehicles.insert(vehicle_a, vehicle);
    kernel_a.world.tick = Ticks(10); // loaded on tick 3, unloaded on tick 10: transit 7

    struct TransferCargoUnloadDriver {
        vehicle_id: VehicleID,
        station_id: StationID,
    }
    impl SubsystemDriver for TransferCargoUnloadDriver {
        fn id(&self) -> ServiceId {
            ServiceId::Custom(43)
        }
        fn priority(&self) -> ServicePriority {
            ServicePriority::NORMAL
        }
        fn execute_phase(
            &mut self,
            phase: Phase,
            ctx: &mut KernelContext,
        ) -> Result<(), DriverError> {
            if phase != Phase::Drivers {
                return Ok(());
            }
            ctx.stage_intent(
                CapabilityToken::System,
                KernelIntent::TransferCargo {
                    vehicle_id: self.vehicle_id,
                    station_id: self.station_id,
                    cargo_type: CargoType(0),
                    amount: CargoAmount(25),
                    is_load: false,
                },
            );
            Ok(())
        }
    }
    kernel_a.register_driver(TransferCargoUnloadDriver {
        vehicle_id: vehicle_a,
        station_id: destination,
    });

    let before_a = kernel_a.world.companies[&company_a].money;
    kernel_a.tick().expect("microkernel tick failed");
    let after_a = kernel_a.world.companies[&company_a].money;
    let revenue_a = after_a.0 - before_a.0;

    assert_eq!(
        revenue_a, EXPECTED_REVENUE,
        "Kernel TransferCargo unload must pay exactly delivery_revenue(25, 7, 7, defaults) \
         = {EXPECTED_REVENUE}, got {revenue_a}"
    );

    // --- Scenario B: the same delivery through the automatic LogisticsDriver
    // path, for parity. Cargo waits at the source station; the vehicle
    // starts there and travels to the destination under its own orders, so
    // both distance and transit time come out to 7 exactly as in Scenario A
    // (1 tile per tick in this movement model, loaded the instant the
    // vehicle is found at the source station).
    let mut kernel_b = Microkernel::new(MapSize::new(16, 16));
    let company_b = CompanyID(1);
    kernel_b.world.companies.insert(
        company_b,
        Company::new(company_b, "Logistics Revenue Co".into(), Money(100_000), 0x00FF00),
    );
    let mut source_station = Station::new(source, "Source".into(), vec![source_tile]);
    source_station.company_id = Some(company_b);
    source_station.add_waiting_cargo(CargoType(0), CargoAmount(25));
    kernel_b.world.stations.insert(source, source_station);
    let mut destination_station =
        Station::new(destination, "Destination".into(), vec![destination_tile]);
    destination_station.company_id = Some(company_b);
    kernel_b.world.stations.insert(destination, destination_station);
    kernel_b.world.rebuild_derived_indexes();

    let order_list_id = OrderListID(0);
    kernel_b.world.order_lists.insert(
        order_list_id,
        vec![
            OrderType::GoToStation {
                station_id: source,
                conditions: None,
            },
            OrderType::GoToStation {
                station_id: destination,
                conditions: None,
            },
        ],
    );
    let vehicle_b = VehicleID(1);
    let mut ship = Vehicle::new(
        vehicle_b,
        company_b,
        EngineID(1),
        VehicleKind::Ship,
        source_tile,
        order_list_id,
    );
    ship.state = VehicleState::Idle;
    kernel_b.world.vehicles.insert(vehicle_b, ship);
    kernel_b.register_driver(MovementDriver::new());
    kernel_b.register_driver(LogisticsDriver::new());

    let before_b = kernel_b.world.companies[&company_b].money;
    let mut loaded_at_tick = None;
    let mut delivered_tick = None;
    for _ in 0..30 {
        let tick_before = kernel_b.world.tick;
        kernel_b.tick().expect("microkernel tick failed");
        let vehicle = &kernel_b.world.vehicles[&vehicle_b];
        if loaded_at_tick.is_none() && !vehicle.cargo.is_empty() {
            loaded_at_tick = Some(tick_before);
        }
        if loaded_at_tick.is_some() && vehicle.cargo.is_empty() && delivered_tick.is_none() {
            delivered_tick = Some(tick_before);
            break;
        }
    }
    let loaded_at_tick =
        loaded_at_tick.expect("the driver must have loaded cargo for this test to mean anything");
    let delivered_tick = delivered_tick
        .expect("the vehicle must have delivered its cargo for this test to mean anything");
    assert_eq!(
        delivered_tick.0 - loaded_at_tick.0,
        7,
        "sanity check: 1 tile per tick over 7 tiles must take 7 ticks"
    );

    let after_b = kernel_b.world.companies[&company_b].money;
    let revenue_b = after_b.0 - before_b.0;

    assert_eq!(
        revenue_b, EXPECTED_REVENUE,
        "the automatic LogisticsDriver path must pay the same {EXPECTED_REVENUE} for an \
         identical delivery, got {revenue_b}"
    );
    assert_eq!(
        revenue_a, revenue_b,
        "Kernel TransferCargo unload and the automatic LogisticsDriver path must pay \
         identical revenue for an identical delivery: {revenue_a} vs {revenue_b}"
    );
}

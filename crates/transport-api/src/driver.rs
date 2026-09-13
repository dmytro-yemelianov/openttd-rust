use std::sync::Arc;
use transport_sim::kernel::{DriverError, KernelContext, Phase, SubsystemDriver};
use transport_sim::Command;
use transport_types::enum_::VehicleState;
use transport_types::{
    CapabilityToken, Money, OrderListID, ServiceId, ServicePriority, StationID, Ticks, TileIndex,
    VehicleID,
};
use transport_world::definitions::Station;
use transport_world::entities::{Company, Vehicle};

use crate::ingress::CommandQueue;
use crate::ring::EventRingBuffer;
use crate::Event;

/// API subsystem driver integrating client command ingress and event egress
/// into the microkernel tick cycle.
pub struct ApiSubsystemDriver {
    command_queue: Arc<CommandQueue>,
    event_ring: Arc<EventRingBuffer<Event>>,
}

impl ApiSubsystemDriver {
    /// Create a new API driver with shared command queue and event ring buffer.
    pub fn new(
        command_queue: Arc<CommandQueue>,
        event_ring: Arc<EventRingBuffer<Event>>,
    ) -> Self {
        Self {
            command_queue,
            event_ring,
        }
    }

    /// Access the shared command queue for external submissions.
    pub fn command_queue(&self) -> &Arc<CommandQueue> {
        &self.command_queue
    }

    /// Access the shared event ring buffer for external subscribers.
    pub fn event_ring(&self) -> &Arc<EventRingBuffer<Event>> {
        &self.event_ring
    }

    /// Execute command ingress during `Phase::Ingress`.
    fn handle_ingress(&self, ctx: &mut KernelContext) -> Result<(), DriverError> {
        let commands = self.command_queue.drain_for_tick();

        for cmd in commands {
            // 1. Verify capability token
            if !cmd.capability_token.can_mutate_company(cmd.company_id)
                && !cmd.capability_token.is_system()
            {
                // Unauthorized command: rejected deterministically without mutating world
                continue;
            }

            // 2. Execute authorized command
            self.execute_command(&cmd.command, ctx);
        }

        Ok(())
    }

    /// Execute command mutations against the world state.
    fn execute_command(&self, command: &Command, ctx: &mut KernelContext) {
        match command {
            Command::CreateCompany { name, money, color } => {
                // Allocated from the highest existing `CompanyID`, not
                // `self.companies.len()`: no command removes a company
                // today, but a future bankruptcy command would, and a
                // length-based id would then collide with (and silently
                // overwrite via `insert`) a still-live company -- the same
                // bug class fixed for `VehicleID` and `StationID` below
                // (Task 7d).
                let id = match ctx.world.next_company_id_checked() {
                    Ok(id) => id,
                    Err(_) => return,
                };
                let company = Company::new(id, name.clone(), *money, *color);
                ctx.world.companies.insert(id, company);
                self.event_ring.push(Event::CompanyCreated {
                    company_id: id,
                    name: name.clone(),
                    money: *money,
                    color: *color,
                    tick: ctx.tick,
                });
            }
            Command::BuildStation {
                company_id,
                name,
                tiles,
            } => {
                if !ctx.world.companies.contains_key(company_id) || tiles.is_empty() {
                    return;
                }
                // Mirrors `Simulator::process_command_unified`'s `BuildStation`
                // arm: EVERY tile must be validated -- in bounds and not
                // already station-occupied -- BEFORE any cost is computed or
                // charged (Task 7c, Problem 1: a prior version of this arm
                // charged the full per-tile cost first and only then silently
                // skipped invalid tiles while still mutating, so a company
                // paid for a station that was never, or only partially,
                // built). See the matching comment on `BuildBridge` in this
                // file for why this path discards rather than returns a typed
                // failure.
                for t in tiles {
                    if !ctx.world.map.size().is_valid_index(*t) {
                        return;
                    }
                    if ctx.world.tile_to_station.contains_key(t) || ctx.world.map.station_at(*t).is_some()
                    {
                        return;
                    }
                }
                let cost = Money(
                    transport_economy::costs::construction_cost(
                        transport_economy::costs::ConstructionKind::Station,
                    )
                    .0
                    .saturating_mul(tiles.len() as i64),
                );
                let company = match ctx.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => return,
                };
                if company.money.0 < cost.0 {
                    return;
                }
                company.money = company.money.sub_checked(cost).unwrap_or(Money(0));

                // CRITICAL (Task 7d, Defect 1): allocated from the highest
                // existing `StationID` via the same checked allocator
                // `Simulator::process_command_unified`'s `BuildStation` arm
                // already used, not `self.stations.len()`.
                // `Command::DemolishAirport` (below) removes a station from
                // this very same `world.stations` map, so a length-based
                // scheme could recompute an id that collides with -- and
                // silently overwrites via `insert` -- a still-live station.
                let station_id = match ctx.world.next_station_id_checked() {
                    Ok(id) => id,
                    Err(_) => return,
                };
                let mut st = Station::new(station_id, name.clone(), tiles.clone());
                st.company_id = Some(*company_id);

                for tile in tiles {
                    let _ = ctx.world.map.set_station_at(*tile, station_id, Some(*company_id));
                    ctx.world.tile_to_station.insert(*tile, station_id);
                }
                ctx.world.stations.insert(station_id, st);
                self.event_ring.push(Event::StationBuilt {
                    station_id,
                    company_id: *company_id,
                    name: name.clone(),
                    tiles: tiles.clone(),
                    tick: ctx.tick,
                });
            }
            Command::PurchaseVehicle {
                company_id,
                engine_id,
                kind,
                position,
                order_list_id,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                // Mirrors `Simulator::process_command_unified`'s
                // `PurchaseVehicle` arm: the order list must exist and the
                // spawn position must be in bounds BEFORE any cost is
                // computed or charged (Task 7c, Problem 1: a prior version of
                // this arm validated neither, so an unknown `order_list_id`
                // -- or an out-of-bounds `position` -- still cost the
                // engine's full price and produced no vehicle).
                if !ctx.world.order_lists.contains_key(order_list_id) {
                    return;
                }
                if !ctx.world.map.size().is_valid_index(*position) {
                    return;
                }
                // Cost AND running-cost basis, from the concrete engine/def
                // this vehicle will actually be built with -- mirrors
                // `Simulator::process_command_unified`'s `PurchaseVehicle`
                // arm exactly (see the matching comment there for why a
                // `Train` cannot be priced from `world.engines.get(engine_id)`
                // -- it always instantiates `TrainEngineDef::default_steam()`
                // below regardless of `engine_id`, and `world.engines` never
                // held a Train entry at all). Ship and RoadVehicle keep the
                // `world.engines` lookup, falling back to `Money(5000)`/
                // `Money::ZERO` if the engine is unknown -- NOT a
                // construction constant. See the matching comment on
                // `BuildBridge` in this file for why this path discards
                // rather than returns a typed failure.
                let train_def = if *kind == transport_types::enum_::VehicleKind::Train {
                    Some(transport_world::train::TrainEngineDef::default_steam())
                } else {
                    None
                };
                let (cost, running_cost_basis) = match &train_def {
                    Some(def) => (def.cost, def.running_cost),
                    None => (
                        ctx.world
                            .engines
                            .get(engine_id)
                            .map(|e| e.cost)
                            .unwrap_or(Money(5000)),
                        ctx.world
                            .engines
                            .get(engine_id)
                            .map(|e| e.running_cost)
                            .unwrap_or(Money::ZERO),
                    ),
                };
                let company = match ctx.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => return,
                };
                if company.money.0 < cost.0 {
                    return;
                }
                company.money = match company.money.sub_checked(cost) {
                    Ok(m) => m,
                    Err(_) => return,
                };
                // Allocated from the highest existing `VehicleID`, not
                // `self.vehicles.len()`: `SellVehicle` (Task 5) can shrink
                // that count, so a length-based ID would collide with (and
                // silently overwrite via `insert`) a still-owned vehicle.
                let vehicle_id = match ctx.world.next_vehicle_id_checked() {
                    Ok(id) => id,
                    Err(_) => return,
                };
                let mut veh = Vehicle::new(
                    vehicle_id,
                    *company_id,
                    *engine_id,
                    *kind,
                    *position,
                    *order_list_id,
                );
                veh.built_at = ctx.tick;
                veh.purchase_price = cost;
                veh.running_cost_basis = running_cost_basis;
                ctx.world.vehicles.insert(vehicle_id, veh);

                // Task 7d, Defect 5: mirrors
                // `Simulator::process_command_unified`'s `PurchaseVehicle` arm
                // exactly -- a `Train` purchase must populate
                // `world.train_consists`, seeded from the rail track under
                // the spawn tile (falling back to `Track::X` when there is
                // none). This path previously never did, silently leaving a
                // `Vehicle` with no matching `TrainConsist`.
                if let Some(def) = train_def {
                    let track = ctx
                        .world
                        .map
                        .get_rail_tracks(*position)
                        .map(|tb| {
                            if tb.contains(transport_types::Track::X) {
                                transport_types::Track::X
                            } else if tb.contains(transport_types::Track::Y) {
                                transport_types::Track::Y
                            } else {
                                transport_types::Track::X
                            }
                        })
                        .unwrap_or(transport_types::Track::X);
                    let consist =
                        transport_world::train::TrainConsist::new(vehicle_id, def, *position, track);
                    ctx.world.train_consists.insert(vehicle_id, consist);
                }

                self.event_ring.push(Event::VehiclePurchased {
                    vehicle_id,
                    company_id: *company_id,
                    engine_id: *engine_id,
                    position: *position,
                    tick: ctx.tick,
                });
            }
            Command::SellVehicle {
                company_id,
                vehicle_id,
            } => {
                let vehicle = match ctx.world.vehicles.get(vehicle_id) {
                    Some(v) => v.clone(),
                    None => return,
                };
                if vehicle.company_id != *company_id {
                    return;
                }
                let purchase_price =
                    transport_sim::running_costs::vehicle_purchase_price(ctx.world, &vehicle);
                // `Ticks(ctx.tick.0 + 1)`, not `ctx.tick`: `Microkernel`
                // dispatches `Phase::Ingress` -- where this handler runs --
                // with the tick from *before* its own end-of-cycle
                // `advance_tick()`. `Simulator::process_command_unified`'s
                // `SellVehicle` arm is normally invoked directly by callers
                // between `Simulator::tick()` calls, so it observes the tick
                // counter already advanced through the same number of
                // elapsed ticks. Left as `ctx.tick`, a vehicle sold in the
                // cycle that crosses a period boundary priced one fewer
                // depreciation step here than the identical sale would on
                // the Simulator path (see `running_costs::age_periods`'s doc
                // comment for the general rule `EconomyDriver` already
                // follows for periodic running costs).
                let age = transport_sim::running_costs::age_periods(
                    Ticks(ctx.tick.0.saturating_add(1)),
                    vehicle.built_at,
                );
                let proceeds = transport_economy::costs::resale_value(purchase_price, age);

                match ctx.world.companies.get_mut(company_id) {
                    Some(company) => company.money = company.money.saturating_add(proceeds),
                    None => return,
                }

                ctx.world.vehicles.remove(vehicle_id);
                ctx.world.train_consists.remove(vehicle_id);
                ctx.world.road_vehicles.remove(vehicle_id);
                ctx.world.aircraft.remove(vehicle_id);

                // See the matching comment in `transport_sim::process_command_unified`:
                // an aircraft's gate/runway reservation must be released or it is stuck
                // forever, since only this exact (now-deleted) `VehicleID` could release it.
                for airport in ctx.world.airports.values_mut() {
                    for slot in airport.runway_reserved.iter_mut() {
                        if *slot == Some(*vehicle_id) {
                            *slot = None;
                        }
                    }
                    for slot in airport.gate_occupied.iter_mut() {
                        if *slot == Some(*vehicle_id) {
                            *slot = None;
                        }
                    }
                }
            }
            Command::CreateOrderList {} => {
                // No command removes an `OrderList` today, but allocated via
                // the checked, max-id-based allocator rather than
                // `self.order_lists.len()` anyway, for the same reason as
                // `CompanyID` above (Task 7d): a length-based scheme is a
                // latent collision waiting for the first command that does.
                let id = match ctx.world.next_order_list_id_checked() {
                    Ok(id) => id,
                    Err(_) => return,
                };
                ctx.world.order_lists.insert(id, Vec::new());
            }
            Command::AddOrderToList {
                order_list_id,
                order,
            } => {
                if let Some(list) = ctx.world.order_lists.get_mut(order_list_id) {
                    list.push(order.clone());
                }
            }
            Command::DeleteOrderFromList {
                order_list_id,
                order_index,
            } => {
                if let Some(list) = ctx.world.order_lists.get_mut(order_list_id) {
                    if (order_index.0 as usize) < list.len() {
                        list.remove(order_index.0 as usize);
                    }
                }
            }
            Command::CloneOrderList { source_id } => {
                if let Some(source_list) = ctx.world.order_lists.get(source_id).cloned() {
                    let id = match ctx.world.next_order_list_id_checked() {
                        Ok(id) => id,
                        Err(_) => return,
                    };
                    ctx.world.order_lists.insert(id, source_list);
                }
            }
            Command::LoadCargo {
                vehicle_id,
                station_id,
                cargo_type,
                amount,
            } => {
                ctx.stage_intent(
                    CapabilityToken::System,
                    transport_sim::KernelIntent::TransferCargo {
                        vehicle_id: *vehicle_id,
                        station_id: *station_id,
                        cargo_type: *cargo_type,
                        amount: *amount,
                        is_load: true,
                    },
                );
            }
            Command::UnloadCargo {
                vehicle_id,
                station_id,
                cargo_type,
                amount,
            } => {
                ctx.stage_intent(
                    CapabilityToken::System,
                    transport_sim::KernelIntent::TransferCargo {
                        vehicle_id: *vehicle_id,
                        station_id: *station_id,
                        cargo_type: *cargo_type,
                        amount: *amount,
                        is_load: false,
                    },
                );
            }
            Command::BuildRail {
                company_id,
                tile,
                track,
                rail_type,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                // Same cost, same no-mutation-on-failure guarantee as
                // `Simulator::process_command_unified`'s `BuildRail` arm: the
                // affordability check happens before attempting the mutation,
                // but the charge itself is only applied once `build_rail`
                // actually succeeds (an occupied/invalid tile must not be
                // charged for). See the matching comment on `BuildBridge` in
                // this file for why this path discards rather than returns a
                // typed failure.
                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::RailTile,
                );
                let can_afford = ctx
                    .world
                    .companies
                    .get(company_id)
                    .map(|c| c.money.0 >= cost.0)
                    .unwrap_or(false);
                if !can_afford {
                    return;
                }
                if ctx
                    .world
                    .map
                    .build_rail(*tile, *track, *rail_type, Some(*company_id))
                    .is_ok()
                {
                    let company = ctx.world.companies.get_mut(company_id).unwrap();
                    company.money = company.money.sub_checked(cost).unwrap_or(Money(0));
                    self.event_ring.push(Event::RailBuilt {
                        company_id: *company_id,
                        tile: *tile,
                        track: *track,
                        rail_type: *rail_type,
                        tick: ctx.tick,
                    });
                }
            }
            Command::RemoveRail {
                company_id,
                tile,
                track,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                if ctx.world.map.remove_rail(*tile, *track).is_ok() {
                    self.event_ring.push(Event::RailRemoved {
                        company_id: *company_id,
                        tile: *tile,
                        track: *track,
                        tick: ctx.tick,
                    });
                }
            }
            Command::BuildSignal {
                company_id,
                tile,
                signal,
                one_way,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                // Same flat cost, same no-mutation-on-failure guarantee as
                // `Simulator::process_command_unified`'s `BuildSignal` arm
                // (Task 7c, Problem 2: this was one of four commands
                // executing for free through this path). Affordability is
                // checked before attempting the mutation, but the charge
                // itself is only applied once `build_signal` actually
                // succeeds. See the matching comment on `BuildBridge` in this
                // file for why this path discards rather than returns a
                // typed failure.
                let cost = Money(50);
                let can_afford = ctx
                    .world
                    .companies
                    .get(company_id)
                    .map(|c| c.money.0 >= cost.0)
                    .unwrap_or(false);
                if !can_afford {
                    return;
                }
                if ctx.world.map.build_signal(*tile, *signal, *one_way).is_ok() {
                    let company = ctx.world.companies.get_mut(company_id).unwrap();
                    company.money = company.money.sub_checked(cost).unwrap_or(Money(0));
                    self.event_ring.push(Event::SignalBuilt {
                        company_id: *company_id,
                        tile: *tile,
                        signal: *signal,
                        one_way: *one_way,
                        tick: ctx.tick,
                    });
                }
            }
            Command::AttachWagon {
                company_id,
                vehicle_id,
                wagon_def,
            } => {
                // Cost derivation mirrors `Simulator::process_command_unified`'s
                // `AttachWagon` arm exactly: the wagon definition's own
                // declared `cost` (Task 7c, Problem 2: this was one of four
                // commands executing for free through this path). The ORDER
                // of checks does NOT mirror that arm, though: there, the
                // wagon's cost is charged before `vehicle_id` is confirmed to
                // be a live train consist, so an unknown `vehicle_id` is a
                // paid no-op on the Simulator path too (see the task report --
                // that is a pre-existing bug on the reference path, reported
                // there rather than fixed). This arm validates the consist
                // exists FIRST, so a rejected command here costs nothing and
                // mutates nothing, per this task's ordering requirement.
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                if !ctx.world.train_consists.contains_key(vehicle_id) {
                    return;
                }
                let cost = wagon_def.cost;
                let can_afford = ctx
                    .world
                    .companies
                    .get(company_id)
                    .map(|c| c.money.0 >= cost.0)
                    .unwrap_or(false);
                if !can_afford {
                    return;
                }
                let company = ctx.world.companies.get_mut(company_id).unwrap();
                company.money = match company.money.sub_checked(cost) {
                    Ok(m) => m,
                    Err(_) => return,
                };

                let consist = ctx.world.train_consists.get_mut(vehicle_id).unwrap();
                let (last_pos, last_track) = consist
                    .wagons
                    .last()
                    .map(|w| (w.position, w.track))
                    .unwrap_or_else(|| {
                        let pos = ctx
                            .world
                            .vehicles
                            .get(vehicle_id)
                            .map(|v| v.position)
                            .unwrap_or(transport_types::TileIndex::new(0, 0));
                        (pos, consist.current_track)
                    });
                consist.wagons.push(transport_world::train::TrainWagon::new(
                    wagon_def.clone(),
                    last_pos,
                    last_track,
                ));
            }
            Command::BuildRoad {
                company_id,
                tile,
                road_bits,
                road_type,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                // Same cost, same no-mutation-on-failure guarantee as
                // `Simulator::process_command_unified`'s `BuildRoad` arm:
                // affordability is checked before attempting the mutation,
                // but the charge is only applied once `build_road` actually
                // succeeds. See the matching comment on `BuildBridge` in this
                // file for why this path discards rather than returns a
                // typed failure.
                let cost = Money(
                    transport_economy::costs::construction_cost(
                        transport_economy::costs::ConstructionKind::RoadTile,
                    )
                    .0
                    .saturating_mul(road_bits.count() as i64),
                );
                let can_afford = ctx
                    .world
                    .companies
                    .get(company_id)
                    .map(|c| c.money.0 >= cost.0)
                    .unwrap_or(false);
                if !can_afford {
                    return;
                }
                if ctx
                    .world
                    .map
                    .build_road(*tile, *road_bits, *road_type, Some(*company_id))
                    .is_ok()
                {
                    let company = ctx.world.companies.get_mut(company_id).unwrap();
                    company.money = company.money.sub_checked(cost).unwrap_or(Money(0));
                }
            }
            Command::RemoveRoad {
                company_id,
                tile,
                road_bits,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                let _ = ctx.world.map.remove_road(*tile, *road_bits);
            }
            Command::BuildRoadStop {
                company_id,
                tile,
                stop_type,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                // Same flat cost as `Simulator::process_command_unified`'s
                // `BuildRoadStop` arm (Task 7c, Problem 2: this was one of
                // four commands executing for free through this path). The
                // ORDER of checks improves on that arm, though: there, the
                // backing `Station` is created/mutated BEFORE
                // `Map::build_road_stop` is even called, so an ultimately
                // invalid placement can still mutate `world.stations` (see
                // the task report -- reported, not fixed, since it is on the
                // Simulator side). Here, the tile is validated against
                // `build_road_stop`'s own accepted tile kinds FIRST, so a
                // rejected command touches neither `world.stations` nor the
                // company's money.
                let tile_buildable = matches!(
                    ctx.world.map.get(*tile).map(|t| t.base.kind),
                    Some(transport_types::enum_::TileKind::Road)
                        | Some(transport_types::enum_::TileKind::Clear)
                        | Some(transport_types::enum_::TileKind::Grass)
                );
                if !tile_buildable {
                    return;
                }
                let cost = Money(250);
                let company = match ctx.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => return,
                };
                if company.money.0 < cost.0 {
                    return;
                }
                company.money = company.money.sub_checked(cost).unwrap_or(Money(0));

                // Find every existing station owned by the company with a
                // tile within range, and deterministically pick the lowest
                // `StationID` among them (Task 7d, Defect 4:
                // `memory/safeguards.md` section 1 forbids letting `HashMap`
                // iteration order -- which varies between `HashMap`
                // instances -- decide which station a new stop attaches to;
                // this must produce the same answer as
                // `Simulator::process_command_unified`'s copy of this same
                // search in `transport-sim`).
                let mut nearby_candidates: Vec<StationID> = ctx
                    .world
                    .stations
                    .iter()
                    .filter(|(_, station)| {
                        station.company_id == Some(*company_id)
                            && station.tiles.iter().any(|s_tile| {
                                let dx = (s_tile.x as i32 - tile.x as i32).abs();
                                let dy = (s_tile.y as i32 - tile.y as i32).abs();
                                dx <= 2 && dy <= 2
                            })
                    })
                    .map(|(&sid, _)| sid)
                    .collect();
                nearby_candidates.sort_by_key(|sid| sid.0);
                let existing_station_id = nearby_candidates.first().copied();
                let station_id = match existing_station_id {
                    Some(sid) => sid,
                    None => {
                        let max_id = ctx.world.stations.keys().map(|id| id.0).max();
                        let next_val = match max_id {
                            None => 0,
                            Some(v) => v.saturating_add(1),
                        };
                        let sid = transport_types::StationID(next_val);
                        let mut station = transport_world::Station::new(
                            sid,
                            format!("Road Stop #{}", sid.0),
                            vec![*tile],
                        );
                        station.company_id = Some(*company_id);
                        ctx.world.stations.insert(sid, station);
                        sid
                    }
                };
                // `tile_buildable` above already matches `build_road_stop`'s
                // own accepted tile kinds, so this cannot fail; it remains
                // the single source of truth for the tile's actual
                // mutation/encoding.
                let _ = ctx
                    .world
                    .map
                    .build_road_stop(*tile, *stop_type, station_id, Some(*company_id));
                ctx.world.tile_to_station.insert(*tile, station_id);
            }
            Command::BuildBridge {
                company_id,
                start_tile,
                end_tile,
                transport_mode,
                bridge_type,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                if !ctx.world.map.size().is_valid_index(*start_tile)
                    || !ctx.world.map.size().is_valid_index(*end_tile)
                {
                    return;
                }
                let start_h_raw = ctx.world.map.get(*start_tile).unwrap().base.height;
                let end_h_raw = ctx.world.map.get(*end_tile).unwrap().base.height;
                if start_h_raw != end_h_raw {
                    return;
                }
                let start_h = start_h_raw.clamp(0, 127) as u8;
                let max_id = ctx.world.bridges.keys().map(|id| id.0).max();
                let next_val = match max_id {
                    None => 0,
                    Some(v) => v.saturating_add(1),
                };
                let bridge_id = transport_types::BridgeID(next_val);
                let span = match transport_world::BridgeSpan::new(
                    bridge_id,
                    *company_id,
                    *transport_mode,
                    *bridge_type,
                    *start_tile,
                    *end_tile,
                    start_h,
                ) {
                    Ok(s) => s,
                    Err(_) => return,
                };

                let all_tiles = span.all_tiles();

                // Mirrors `Simulator::process_command_unified`'s `BuildBridge`
                // arm's occupancy/terrain validation exactly (Task: this path
                // previously charged and built with NO such validation at
                // all): every tile the span crosses must be in bounds and
                // unoccupied by an existing bridge/tunnel; a ramp tile (start
                // or end) must not be water, a station, or an industry; an
                // intermediate tile must not be a station/industry or taller
                // than the deck. A rejected bridge must cost nothing and
                // mutate nothing, so this runs BEFORE the cost is computed or
                // charged below.
                for t in &all_tiles {
                    if !ctx.world.map.size().is_valid_index(*t) {
                        return;
                    }
                    if ctx.world.tile_to_bridge.contains_key(t) || ctx.world.tile_to_tunnel.contains_key(t)
                    {
                        return;
                    }
                    let tv = ctx.world.map.get(*t).unwrap();
                    if *t == span.start_tile || *t == span.end_tile {
                        if matches!(
                            tv.base.kind,
                            transport_types::enum_::TileKind::Water
                                | transport_types::enum_::TileKind::Station
                                | transport_types::enum_::TileKind::Industry
                        ) {
                            return;
                        }
                    } else {
                        if tv.base.height > start_h_raw {
                            return;
                        }
                        if matches!(
                            tv.base.kind,
                            transport_types::enum_::TileKind::Station
                                | transport_types::enum_::TileKind::Industry
                        ) {
                            return;
                        }
                    }
                }

                // Same cost, same no-mutation-on-failure guarantee as
                // `Simulator::process_command_unified`'s `BuildBridge` arm:
                // this path has no `CommandFailure` to return, so an
                // unaffordable bridge is discarded the same way every other
                // invalid command on this path already is -- silently, and
                // before anything is touched.
                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::Bridge {
                        length: all_tiles.len() as u32,
                        bridge_type: *bridge_type,
                    },
                );
                let company = match ctx.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => return,
                };
                if company.money.0 < cost.0 {
                    return;
                }
                company.money = company.money.sub_checked(cost).unwrap_or(Money(0));

                for t in &all_tiles {
                    let piece = if *t == span.start_tile {
                        transport_types::BridgePiece::RampStart
                    } else if *t == span.end_tile {
                        transport_types::BridgePiece::RampEnd
                    } else {
                        transport_types::BridgePiece::Middle
                    };
                    let info = transport_types::TunnelBridgeTileInfo::new_bridge(
                        *transport_mode,
                        span.axis,
                        piece,
                        *bridge_type,
                        Some(bridge_id),
                        start_h,
                    );
                    if let Some(tile_mut) = ctx.world.map.get_mut(*t) {
                        tile_mut.base.kind = transport_types::enum_::TileKind::TunnelBridge;
                        tile_mut.extension.data = info.encode();
                    }
                    ctx.world.tile_to_bridge.insert(*t, bridge_id);
                }
                ctx.world.bridges.insert(bridge_id, span);
            }
            Command::RemoveBridge { company_id, tile } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                if let Some(bridge_id) = ctx.world.tile_to_bridge.get(tile).copied() {
                    if let Some(span) = ctx.world.bridges.remove(&bridge_id) {
                        for t in span.all_tiles() {
                            ctx.world.tile_to_bridge.remove(&t);
                            if let Some(tile_mut) = ctx.world.map.get_mut(t) {
                                if tile_mut.base.height == 0 {
                                    tile_mut.base.kind = transport_types::enum_::TileKind::Water;
                                } else {
                                    tile_mut.base.kind = transport_types::enum_::TileKind::Clear;
                                }
                                tile_mut.extension.data = 0;
                            }
                        }
                    }
                }
            }
            Command::BuildTunnel {
                company_id,
                start_tile,
                end_tile,
                transport_mode,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                if !ctx.world.map.size().is_valid_index(*start_tile) {
                    return;
                }
                let start_h_raw = ctx.world.map.get(*start_tile).unwrap().base.height;
                let start_h = start_h_raw.clamp(0, 127) as u8;
                let target_end = match end_tile {
                    Some(et) => *et,
                    None => {
                        let dirs = [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)];
                        let mut found = None;
                        for (dx, dy) in dirs {
                            let mut cur_x = start_tile.x as i32 + dx;
                            let mut cur_y = start_tile.y as i32 + dy;
                            let mut step = 0;
                            while cur_x >= 0
                                && cur_y >= 0
                                && (cur_x as u16) < ctx.world.map.size().width
                                && (cur_y as u16) < ctx.world.map.size().height
                                && step < 32
                            {
                                step += 1;
                                let cand_tile = transport_types::TileIndex::new(cur_x as u16, cur_y as u16);
                                if let Some(ct_val) = ctx.world.map.get(cand_tile) {
                                    if step >= 2 && ct_val.base.height == start_h_raw {
                                        found = Some(cand_tile);
                                        break;
                                    }
                                    if ct_val.base.height < start_h_raw {
                                        break;
                                    }
                                }
                                cur_x += dx;
                                cur_y += dy;
                            }
                            if found.is_some() {
                                break;
                            }
                        }
                        match found {
                            Some(t) => t,
                            None => return,
                        }
                    }
                };
                // Mirrors `Simulator::process_command_unified`'s `BuildTunnel`
                // arm: an explicitly-supplied `end_tile` (the auto-search
                // branch above already only ever picks a tile with matching
                // elevation) must still be in bounds and at the SAME
                // elevation as `start_tile` -- this path previously accepted
                // any `Some(et)` unchecked.
                if !ctx.world.map.size().is_valid_index(target_end) {
                    return;
                }
                if ctx.world.map.get(target_end).unwrap().base.height != start_h_raw {
                    return;
                }
                let max_id = ctx.world.tunnels.keys().map(|id| id.0).max();
                let next_val = match max_id {
                    None => 0,
                    Some(v) => v.saturating_add(1),
                };
                let tunnel_id = transport_types::TunnelID(next_val);
                let tunnel = match transport_world::Tunnel::new(
                    tunnel_id,
                    *company_id,
                    *transport_mode,
                    *start_tile,
                    target_end,
                    start_h,
                ) {
                    Ok(t) => t,
                    Err(_) => return,
                };

                let all_tiles = tunnel.all_tiles();

                // Mirrors `Simulator::process_command_unified`'s `BuildTunnel`
                // arm's occupancy/terrain validation exactly (Task: this path
                // previously charged and bored with NO such validation at
                // all): every tile the bore crosses must be in bounds and
                // unoccupied by an existing bridge/tunnel; a portal tile
                // (start or end) must not be water, a station, or an
                // industry; an intermediate tile must not be lower than the
                // bore. A rejected tunnel must cost nothing and mutate
                // nothing, so this runs BEFORE the cost is computed or
                // charged below.
                for t in &all_tiles {
                    if !ctx.world.map.size().is_valid_index(*t) {
                        return;
                    }
                    if ctx.world.tile_to_bridge.contains_key(t) || ctx.world.tile_to_tunnel.contains_key(t)
                    {
                        return;
                    }
                    let tv = ctx.world.map.get(*t).unwrap();
                    if *t == tunnel.start_portal || *t == tunnel.end_portal {
                        if matches!(
                            tv.base.kind,
                            transport_types::enum_::TileKind::Water
                                | transport_types::enum_::TileKind::Station
                                | transport_types::enum_::TileKind::Industry
                        ) {
                            return;
                        }
                    } else if tv.base.height < start_h_raw {
                        return;
                    }
                }

                // Same cost, same no-mutation-on-failure guarantee as
                // `Simulator::process_command_unified`'s `BuildTunnel` arm;
                // see the matching comment on `BuildBridge` above for why
                // this path discards rather than returns a typed failure.
                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::Tunnel {
                        length: all_tiles.len() as u32,
                    },
                );
                let company = match ctx.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => return,
                };
                if company.money.0 < cost.0 {
                    return;
                }
                company.money = company.money.sub_checked(cost).unwrap_or(Money(0));

                for t in &all_tiles {
                    let info = if *t == tunnel.start_portal {
                        transport_types::TunnelBridgeTileInfo::new_tunnel(
                            *transport_mode,
                            tunnel.axis,
                            transport_types::TunnelPortal::Entrance,
                            Some(tunnel_id),
                            start_h,
                        )
                    } else if *t == tunnel.end_portal {
                        transport_types::TunnelBridgeTileInfo::new_tunnel(
                            *transport_mode,
                            tunnel.axis,
                            transport_types::TunnelPortal::Exit,
                            Some(tunnel_id),
                            start_h,
                        )
                    } else {
                        transport_types::TunnelBridgeTileInfo {
                            is_tunnel: true,
                            transport_mode: *transport_mode,
                            axis: tunnel.axis,
                            piece: transport_types::TunnelBridgePiece::Bridge(
                                transport_types::BridgePiece::Middle,
                            ),
                            bridge_type: transport_types::BridgeType::Wooden,
                            span_id: Some(tunnel_id.0),
                            height: start_h,
                        }
                    };
                    if let Some(tile_mut) = ctx.world.map.get_mut(*t) {
                        tile_mut.base.kind = transport_types::enum_::TileKind::TunnelBridge;
                        tile_mut.extension.data = info.encode();
                    }
                    ctx.world.tile_to_tunnel.insert(*t, tunnel_id);
                }
                ctx.world.tunnels.insert(tunnel_id, tunnel);
            }
            Command::RemoveTunnel { company_id, tile } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                if let Some(tunnel_id) = ctx.world.tile_to_tunnel.get(tile).copied() {
                    if let Some(tunnel) = ctx.world.tunnels.remove(&tunnel_id) {
                        for t in tunnel.all_tiles() {
                            ctx.world.tile_to_tunnel.remove(&t);
                            if let Some(tile_mut) = ctx.world.map.get_mut(t) {
                                tile_mut.base.kind = transport_types::enum_::TileKind::Clear;
                                tile_mut.extension.data = 0;
                            }
                        }
                    }
                }
            }
            Command::BuildAirport {
                company_id,
                top_left,
                airport_type,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                let (width, height) = airport_type.dimensions();
                for dy in 0..height {
                    for dx in 0..width {
                        let t = TileIndex::new(top_left.x + dx, top_left.y + dy);
                        if !ctx.world.map.size().is_valid_index(t) {
                            return;
                        }
                    }
                }

                // Same cost, same no-mutation-on-failure guarantee as
                // `Simulator::process_command_unified`'s `BuildAirport` arm;
                // see the matching comment on `BuildBridge` above for why
                // this path discards rather than returns a typed failure.
                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::Airport {
                        airport_type: *airport_type,
                    },
                );
                let company = match ctx.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => return,
                };
                if company.money.0 < cost.0 {
                    return;
                }
                company.money = company.money.sub_checked(cost).unwrap_or(Money(0));

                let max_id = ctx.world.airports.keys().map(|id| id.0).max();
                let next_apt = match max_id {
                    None => 0,
                    Some(v) => v.saturating_add(1),
                };
                let airport_id = transport_types::AirportID(next_apt);

                let max_st = ctx.world.stations.keys().map(|id| id.0).max();
                let next_st = match max_st {
                    None => 0,
                    Some(v) => v.saturating_add(1),
                };
                let station_id = StationID(next_st);

                let airport = transport_world::Airport::new(
                    airport_id,
                    station_id,
                    Some(*company_id),
                    *airport_type,
                    *top_left,
                );

                let station = Station::new(
                    station_id,
                    format!("{airport_type:?} Airport"),
                    airport.tiles.clone(),
                );

                for t in &airport.tiles {
                    if let Some(info) = airport.tile_info_at(*t) {
                        if let Some(tile_mut) = ctx.world.map.get_mut(*t) {
                            tile_mut.base.kind = transport_types::enum_::TileKind::Airport;
                            tile_mut.base.owner = Some(*company_id);
                            tile_mut.extension.data = info.encode();
                        }
                    }
                    ctx.world.tile_to_station.insert(*t, station_id);
                    ctx.world.tile_to_airport.insert(*t, airport_id);
                }

                ctx.world.stations.insert(station_id, station);
                ctx.world.airports.insert(airport_id, airport);
            }
            Command::DemolishAirport { company_id, airport_id } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                if let Some(airport) = ctx.world.airports.remove(airport_id) {
                    for t in &airport.tiles {
                        ctx.world.tile_to_airport.remove(t);
                        ctx.world.tile_to_station.remove(t);
                        if let Some(tile_mut) = ctx.world.map.get_mut(*t) {
                            tile_mut.base.kind = transport_types::enum_::TileKind::Clear;
                            tile_mut.base.owner = None;
                            tile_mut.extension.data = 0;
                        }
                    }
                    ctx.world.stations.remove(&airport.station_id);
                }
            }
            Command::PurchaseAircraft {
                company_id,
                airport_id,
                aircraft_type,
            } => {
                if !ctx.world.companies.contains_key(company_id) {
                    return;
                }
                let (gate_idx, spawn_pos) = match ctx.world.airports.get(airport_id) {
                    Some(a) => {
                        if !aircraft_type.can_land_at(a.airport_type) {
                            return;
                        }
                        match a.find_available_gate() {
                            Some(idx) => (idx, a.gate_tile(idx).unwrap_or(a.top_left)),
                            None => return,
                        }
                    }
                    None => return,
                };

                // Same cost derivation as `Simulator::process_command_unified`'s
                // `PurchaseAircraft` arm (Task 7c, Problem 2: this was one of
                // four commands executing for free through this path): the
                // aircraft type's own declared `base_cost()`. Affordability
                // is checked -- and the company charged -- before any of
                // vehicle/order-list id allocation, gate reservation, or
                // world mutation.
                let cost = aircraft_type.base_cost();
                let company = match ctx.world.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => return,
                };
                if company.money.0 < cost.0 {
                    return;
                }
                company.money = company.money.sub_checked(cost).unwrap_or(Money(0));

                let max_vid = ctx.world.vehicles.keys().map(|id| id.0).max();
                let next_vid = match max_vid {
                    None => 0,
                    Some(v) => v.saturating_add(1),
                };
                let vehicle_id = VehicleID(next_vid);

                let max_oid = ctx.world.order_lists.keys().map(|id| id.0).max();
                let next_oid = match max_oid {
                    None => 0,
                    Some(v) => v.saturating_add(1),
                };
                let order_list_id = OrderListID(next_oid);

                let def = match aircraft_type {
                    transport_types::AircraftType::SmallPropeller => {
                        transport_world::AircraftDef::default_propeller()
                    }
                    transport_types::AircraftType::PassengerJetliner => {
                        transport_world::AircraftDef::default_jetliner()
                    }
                    transport_types::AircraftType::Helicopter => {
                        transport_world::AircraftDef::default_helicopter()
                    }
                };

                if let Some(airport_mut) = ctx.world.airports.get_mut(airport_id) {
                    airport_mut.reserve_gate(gate_idx, vehicle_id);
                }

                let mut consist = transport_world::AircraftConsist::new(vehicle_id, def.clone());
                consist.origin_airport = Some(*airport_id);
                consist.assigned_gate = Some(gate_idx as u8);
                consist.flight_state = transport_types::AircraftFlightState::ParkedAtGate {
                    gate_idx: gate_idx as u8,
                };

                let vehicle = Vehicle {
                    id: vehicle_id,
                    company_id: *company_id,
                    engine_id: def.engine_id,
                    kind: transport_types::enum_::VehicleKind::Aircraft,
                    position: spawn_pos,
                    velocity: 0,
                    sub_tile_position: (8, 8),
                    current_order: None,
                    state: VehicleState::Idle,
                    cargo: Vec::new(),
                    packets: transport_world::cargo_packet::CargoPacketQueue::new(),
                    orders: order_list_id,
                    next_waypoint: None,
                    built_at: ctx.tick,
                    // From the SAME `AircraftDef` this consist was just
                    // built with -- mirrors `Simulator::process_command_
                    // unified`'s `PurchaseAircraft` arm; see that arm's
                    // matching comment for why `world.engines` (which has
                    // never had an entry for any aircraft `EngineID`) is
                    // the wrong source here.
                    purchase_price: def.cost,
                    running_cost_basis: def.running_cost,
                };

                ctx.world.order_lists.insert(order_list_id, Vec::new());
                ctx.world.vehicles.insert(vehicle_id, vehicle);
                ctx.world.aircraft.insert(vehicle_id, consist);
            }
        }
    }

    /// Publish simulation events into the ring buffer during `Phase::Egress`.
    fn handle_egress(&self, ctx: &mut KernelContext) -> Result<(), DriverError> {
        for ke in ctx.events.iter() {
            let event = match ke {
                transport_sim::KernelEvent::VehicleMoved {
                    vehicle_id,
                    old_tile,
                    new_tile,
                    tick,
                } => Event::VehicleMoved {
                    vehicle_id: *vehicle_id,
                    old_tile: *old_tile,
                    new_tile: *new_tile,
                    tick: *tick,
                },
                transport_sim::KernelEvent::CargoTransferred {
                    vehicle_id,
                    station_id,
                    cargo_type,
                    amount,
                    is_load: true,
                    tick,
                } => Event::CargoLoaded {
                    vehicle_id: *vehicle_id,
                    station_id: *station_id,
                    cargo_type: *cargo_type,
                    amount: *amount,
                    tick: *tick,
                },
                transport_sim::KernelEvent::CargoTransferred {
                    vehicle_id,
                    station_id,
                    cargo_type,
                    amount,
                    is_load: false,
                    tick,
                } => Event::CargoUnloaded {
                    vehicle_id: *vehicle_id,
                    station_id: *station_id,
                    cargo_type: *cargo_type,
                    amount: *amount,
                    tick: *tick,
                },
            };

            self.event_ring.push(event);
        }

        Ok(())
    }
}

impl SubsystemDriver for ApiSubsystemDriver {
    fn id(&self) -> ServiceId {
        ServiceId::Api
    }

    fn priority(&self) -> ServicePriority {
        // High priority: executes first in Ingress, and first in Egress
        ServicePriority::HIGH
    }

    fn execute_phase(&mut self, phase: Phase, ctx: &mut KernelContext) -> Result<(), DriverError> {
        match phase {
            Phase::Ingress => self.handle_ingress(ctx),
            Phase::Egress => self.handle_egress(ctx),
            _ => Ok(()),
        }
    }
}

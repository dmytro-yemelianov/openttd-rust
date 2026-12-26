//! The one implementation of every [`Command`].
//!
//! `Simulator` and `transport-api` both call [`World::execute_command`], so a
//! rule added here cannot be missing from either path.

use crate::{
    running_costs, Command, CommandFailure, CommandResult, CommandSuccess, CompanyIdExhausted,
    World, VEHICLE_CARGO_CAPACITY,
};
use transport_types::enum_::{TileKind, VehicleState};
use transport_types::unit::{CargoAmount, Money, Ticks};
use transport_types::{
    BridgeID, CapabilityToken, CompanyID, OrderIndex, OrderListID, RoadBits, RoadStopType,
    StationID, TileIndex, TunnelID,
};
use transport_world::train::TrainWagonDef;
use transport_world::{definitions::*, entities::*};

impl World {
    /// Execute `command` with the authority of `token`. A failed command
    /// changes nothing.
    ///
    /// `sale_tick` is the tick a sold vehicle's age is measured at: callers
    /// running before the end-of-cycle `advance_tick` pass the tick the cycle
    /// will end on (see `running_costs::age_periods`).
    pub fn execute_command(
        &mut self,
        command: &Command,
        token: CapabilityToken,
        sale_tick: Ticks,
    ) -> CommandResult {
        if !self.is_authorized(command, token) {
            return CommandResult::Failure(CommandFailure::Unauthorized(token));
        }
        self.apply_command(command, sale_tick)
    }

    /// Whether `token` may issue `command`, judged by what the command
    /// touches. An order list belongs to whoever has vehicles on it; a list
    /// nobody uses yet may be edited by any company.
    fn is_authorized(&self, command: &Command, token: CapabilityToken) -> bool {
        let CapabilityToken::Company(company) = token else {
            return token.is_system();
        };
        match command {
            // Sets its own starting balance, so only the host may do it.
            Command::CreateCompany { .. } => false,
            Command::CreateOrderList {} | Command::CloneOrderList { .. } => true,
            Command::AddOrderToList { order_list_id, .. }
            | Command::DeleteOrderFromList { order_list_id, .. } => {
                !self.order_list_used_by_other(*order_list_id, company)
            }
            Command::LoadCargo { vehicle_id, .. } | Command::UnloadCargo { vehicle_id, .. } => self
                .vehicles
                .get(vehicle_id)
                .is_some_and(|v| v.company_id == company),
            Command::PurchaseVehicle {
                company_id,
                order_list_id,
                ..
            } => {
                *company_id == company && !self.order_list_used_by_other(*order_list_id, company)
            }
            Command::BuildStation { company_id, .. }
            | Command::SellVehicle { company_id, .. }
            | Command::BuildRail { company_id, .. }
            | Command::RemoveRail { company_id, .. }
            | Command::BuildSignal { company_id, .. }
            | Command::AttachWagon { company_id, .. }
            | Command::BuildRoad { company_id, .. }
            | Command::RemoveRoad { company_id, .. }
            | Command::BuildRoadStop { company_id, .. }
            | Command::BuildBridge { company_id, .. }
            | Command::RemoveBridge { company_id, .. }
            | Command::BuildTunnel { company_id, .. }
            | Command::RemoveTunnel { company_id, .. }
            | Command::BuildAirport { company_id, .. }
            | Command::DemolishAirport { company_id, .. }
            | Command::PurchaseAircraft { company_id, .. } => *company_id == company,
        }
    }

    fn order_list_used_by_other(&self, list: OrderListID, company: CompanyID) -> bool {
        self.vehicles
            .values()
            .any(|v| v.orders == list && v.company_id != company)
    }

    /// Fails if `tile` belongs to a company other than `company`.
    fn check_tile_owner(&self, tile: TileIndex, company: CompanyID) -> Result<(), CommandFailure> {
        match self.map.get(tile).and_then(|t| t.base.owner) {
            Some(owner) if owner != company => Err(CommandFailure::NotOwner(owner)),
            _ => Ok(()),
        }
    }

    /// Fails if building on `tile` would overwrite a structure, or anything
    /// another company owns.
    fn check_tile_free(&self, tile: TileIndex, company: CompanyID) -> Result<(), CommandFailure> {
        let kind = self.map.get(tile).map(|t| t.base.kind);
        if matches!(
            kind,
            Some(
                TileKind::House
                    | TileKind::Station
                    | TileKind::Industry
                    | TileKind::TunnelBridge
                    | TileKind::OilRig
                    | TileKind::Airport
            )
        ) {
            return Err(CommandFailure::TileOccupied(tile));
        }
        self.check_tile_owner(tile, company)
    }

    fn apply_command(&mut self, command: &Command, sale_tick: Ticks) -> CommandResult {
        match command {
            Command::CreateCompany { name, money, color } => match self.next_company_id_checked() {
                Ok(id) => {
                    let company = Company::new(id, name.clone(), *money, *color);
                    self.companies.insert(id, company);
                    if self.current_company_id == CompanyID::INVALID {
                        self.current_company_id = id;
                    }
                    CommandResult::Success(CommandSuccess::CompanyCreated(id))
                }
                Err(CompanyIdExhausted::Exhausted) => {
                    CommandResult::Failure(CommandFailure::CompanyIdExhausted)
                }
            },
            Command::BuildStation {
                company_id,
                name,
                tiles,
            } => {
                if !self.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if tiles.is_empty() {
                    return CommandResult::Failure(CommandFailure::InvalidPlacement(
                        "Station must contain at least one tile".to_string(),
                    ));
                }
                for t in tiles {
                    if !self.map.size().is_valid_index(*t) {
                        return CommandResult::Failure(CommandFailure::OutOfBounds(*t));
                    }
                    if self.tile_to_station.contains_key(t)
                        || self.map.station_at(*t).is_some()
                    {
                        return CommandResult::Failure(CommandFailure::TileOccupied(*t));
                    }
                    if self.tile_to_bridge.contains_key(t) || self.tile_to_tunnel.contains_key(t) {
                        return CommandResult::Failure(CommandFailure::TileOccupied(*t));
                    }
                    if let Err(f) = self.check_tile_owner(*t, *company_id) {
                        return CommandResult::Failure(f);
                    }
                }
                let cost = tiles.iter().fold(Money(0), |sum, t| {
                    let on_water = self
                        .map
                        .get(*t)
                        .is_some_and(|tile| tile.base.kind == transport_types::enum_::TileKind::Water);
                    let kind = if on_water {
                        transport_economy::costs::ConstructionKind::Dock
                    } else {
                        transport_economy::costs::ConstructionKind::Station
                    };
                    sum.saturating_add(transport_economy::costs::construction_cost(kind))
                });
                let station_id = match self.next_station_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                let company = match self.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(
                            *company_id,
                        ))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }
                company.money = match company.money.sub_checked(cost) {
                    Ok(m) => m,
                    Err(_) => {
                        return CommandResult::Failure(CommandFailure::InsufficientFunds {
                            required: cost,
                            available: company.money,
                        })
                    }
                };
                let mut station = Station::new(station_id, name.clone(), tiles.clone());
                station.company_id = Some(*company_id);
                station.operator_rating = 100;
                for cargo_id in self.cargo_types.keys() {
                    station.goods.push(GoodsEntry::new(*cargo_id));
                }
                for t in tiles {
                    let _ = self
                        .map
                        .set_station_at(*t, station_id, Some(*company_id));
                    self.tile_to_station.insert(*t, station_id);
                }
                self.stations.insert(station_id, station);
                CommandResult::Success(CommandSuccess::StationBuilt(station_id))
            }
            Command::PurchaseVehicle {
                company_id,
                engine_id,
                kind,
                position,
                order_list_id,
            } => {
                if !self.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if !self.order_lists.contains_key(order_list_id) {
                    return CommandResult::Failure(CommandFailure::OrderListNotFound(
                        *order_list_id,
                    ));
                }
                if !self.map.size().is_valid_index(*position) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*position));
                }
                // Cost AND running-cost basis, from the concrete
                // engine/def this vehicle will actually be built with --
                // NOT a blind `world.engines.get(engine_id)` lookup for
                // every kind. `world.engines` only ever held Ship and
                // RoadVehicle entries; a `Train` purchase always instantiates
                // `TrainEngineDef::default_steam()` below regardless of
                // `engine_id` (trains have no model-selection wiring yet), so
                // it must be charged and dated from THAT def (cost 8000,
                // running_cost 120) -- not from whatever `world.engines`
                // happens to hold at the numeric `engine_id` the caller
                // passed (`EngineID(1)` collides with the Ship entry there:
                // cost 5000, running_cost 20). Ship and RoadVehicle keep the
                // `world.engines` lookup unchanged: `RoadVehicleDef`'s
                // defaults (101/102/103) already match it exactly, and Ship
                // has no dedicated def at all.
                let train_def = if *kind == transport_types::enum_::VehicleKind::Train {
                    Some(transport_world::train::TrainEngineDef::default_steam())
                } else {
                    None
                };
                let (cost, running_cost_basis) = match &train_def {
                    Some(def) => (def.cost, def.running_cost),
                    None => (
                        self
                            .engines
                            .get(engine_id)
                            .map(|e| e.cost)
                            .unwrap_or(Money(5000)),
                        self
                            .engines
                            .get(engine_id)
                            .map(|e| e.running_cost)
                            .unwrap_or(Money::ZERO),
                    ),
                };
                let vehicle_id = match self.next_vehicle_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                let company = match self.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(
                            *company_id,
                        ))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }
                company.money = match company.money.sub_checked(cost) {
                    Ok(m) => m,
                    Err(_) => {
                        return CommandResult::Failure(CommandFailure::InsufficientFunds {
                            required: cost,
                            available: company.money,
                        })
                    }
                };
                let mut vehicle = Vehicle::new(
                    vehicle_id,
                    *company_id,
                    *engine_id,
                    *kind,
                    *position,
                    *order_list_id,
                );
                vehicle.built_at = self.tick;
                vehicle.purchase_price = cost;
                vehicle.running_cost_basis = running_cost_basis;
                self.vehicles.insert(vehicle_id, vehicle);

                if let Some(def) = train_def {
                    let track = self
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
                    self.train_consists.insert(vehicle_id, consist);
                }

                if *kind == transport_types::enum_::VehicleKind::RoadVehicle {
                    let def = if engine_id.0 == 102 {
                        transport_world::road::RoadVehicleDef::default_truck()
                    } else if engine_id.0 == 103 {
                        transport_world::road::RoadVehicleDef::default_goods_truck()
                    } else {
                        transport_world::road::RoadVehicleDef::default_bus()
                    };
                    let consist = transport_world::road::RoadVehicleConsist::new(vehicle_id, def);
                    self.road_vehicles.insert(vehicle_id, consist);
                }

                CommandResult::Success(CommandSuccess::VehiclePurchased(vehicle_id))
            }
            Command::SellVehicle {
                company_id,
                vehicle_id,
            } => {
                let vehicle = match self.vehicles.get(vehicle_id) {
                    Some(v) => v.clone(),
                    None => {
                        return CommandResult::Failure(CommandFailure::VehicleNotFound(*vehicle_id))
                    }
                };
                if vehicle.company_id != *company_id {
                    return CommandResult::Failure(CommandFailure::InvalidPlacement(format!(
                        "vehicle {vehicle_id:?} is not owned by company {company_id:?}"
                    )));
                }
                let purchase_price = running_costs::vehicle_purchase_price(self, &vehicle);
                let age = running_costs::age_periods(sale_tick, vehicle.built_at);
                let proceeds = transport_economy::costs::resale_value(purchase_price, age);

                let company = match self.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(
                            *company_id,
                        ))
                    }
                };
                company.money = company.money.saturating_add(proceeds);

                // Remove the vehicle from every collection keyed on `VehicleID`.
                self.vehicles.remove(vehicle_id);
                self.train_consists.remove(vehicle_id);
                self.road_vehicles.remove(vehicle_id);
                self.aircraft.remove(vehicle_id);

                // Release any airport runway/gate reservation this vehicle
                // held. `Airport::runway_reserved`/`gate_occupied` slots are
                // cleared only by `release_runway`/`release_gate`, which
                // require this exact `VehicleID` -- so without this, selling
                // an aircraft that is parked at a gate (true of every
                // aircraft immediately after `PurchaseAircraft`, which
                // reserves a gate on creation) or holding a runway
                // reservation mid-flight would leave that slot permanently
                // stuck: nothing can ever again call release with a
                // `VehicleID` that no longer exists in `world.aircraft`, so
                // the slot would refuse every future aircraft forever.
                for airport in self.airports.values_mut() {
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

                CommandResult::Success(CommandSuccess::VehicleSold {
                    vehicle_id: *vehicle_id,
                    proceeds,
                })
            }
            Command::CreateOrderList {} => {
                let id = match self.next_order_list_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                self.order_lists.insert(id, Vec::new());
                CommandResult::Success(CommandSuccess::OrderListCreated(id))
            }
            Command::AddOrderToList {
                order_list_id,
                order,
            } => {
                let list = match self.order_lists.get_mut(order_list_id) {
                    Some(l) => l,
                    None => {
                        return CommandResult::Failure(CommandFailure::OrderListNotFound(
                            *order_list_id,
                        ))
                    }
                };
                list.push(order.clone());
                CommandResult::Success(CommandSuccess::OrderAdded)
            }
            Command::DeleteOrderFromList {
                order_list_id,
                order_index,
            } => {
                let list = match self.order_lists.get_mut(order_list_id) {
                    Some(l) => l,
                    None => {
                        return CommandResult::Failure(CommandFailure::OrderListNotFound(
                            *order_list_id,
                        ))
                    }
                };
                let idx = order_index.0 as usize;
                if idx >= list.len() {
                    return CommandResult::Failure(CommandFailure::OrderIndexOutOfBounds {
                        index: *order_index,
                        count: list.len() as u16,
                    });
                }
                list.remove(idx);

                // Update referencing vehicles
                for v in self.vehicles.values_mut() {
                    if v.orders == *order_list_id {
                        if let Some(curr) = v.current_order {
                            if list.is_empty() {
                                v.current_order = None;
                                v.state = VehicleState::Idle;
                            } else if (curr.0 as usize) >= list.len() {
                                v.current_order = Some(OrderIndex(0));
                            }
                        }
                    }
                }
                CommandResult::Success(CommandSuccess::OrderDeleted)
            }
            Command::CloneOrderList { source_id } => {
                let source_orders = match self.order_lists.get(source_id) {
                    Some(l) => l.clone(),
                    None => {
                        return CommandResult::Failure(CommandFailure::OrderListNotFound(*source_id))
                    }
                };
                let new_id = match self.next_order_list_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                self.order_lists.insert(new_id, source_orders);
                CommandResult::Success(CommandSuccess::OrderListCloned(new_id))
            }
            Command::LoadCargo {
                vehicle_id,
                station_id,
                cargo_type,
                amount,
            } => {
                let (vehicle_position, on_board) = match self.vehicles.get(vehicle_id) {
                    Some(v) => (v.position, v.cargo.iter().map(|(_, a)| a.0).sum::<u32>()),
                    None => {
                        return CommandResult::Failure(CommandFailure::VehicleNotFound(*vehicle_id))
                    }
                };
                let free_capacity = VEHICLE_CARGO_CAPACITY.saturating_sub(on_board);
                if free_capacity == 0 {
                    return CommandResult::Failure(CommandFailure::CapacityExceeded);
                }
                let transfer = {
                    let station = match self.stations.get_mut(station_id) {
                        Some(s) => s,
                        None => {
                            return CommandResult::Failure(CommandFailure::StationNotFound(
                                *station_id,
                            ))
                        }
                    };
                    if !station.tiles.contains(&vehicle_position) {
                        return CommandResult::Failure(CommandFailure::InvalidPlacement(
                            "Vehicle is not positioned at station".to_string(),
                        ));
                    }
                    let goods = match station
                        .goods
                        .iter_mut()
                        .find(|g| g.cargo_type == *cargo_type)
                    {
                        Some(g) => g,
                        None => return CommandResult::Failure(CommandFailure::NoCargoAvailable),
                    };
                    let transfer = goods.amount.0.min(amount.0).min(free_capacity);
                    if transfer == 0 {
                        return CommandResult::Failure(CommandFailure::NoCargoAvailable);
                    }
                    goods.amount.0 -= transfer;
                    transfer
                };

                // Every failure path above has already returned, so the station
                // side of the transfer is committed and `transfer > 0`. Allocate
                // the packet id (needs the whole `self.world`, so it cannot be
                // done while `vehicle`/`station` are borrowed) and record
                // provenance alongside the aggregate, exactly as the driver and
                // `handle_cargo_transfer` do.
                let packet_id = self.next_cargo_packet_id();
                let tick = self.tick;
                let vehicle =
                    self.vehicles.get_mut(vehicle_id).expect(
                        "vehicle existed moments ago in this same synchronous command handler",
                    );
                vehicle
                    .packets
                    .push(transport_world::cargo_packet::CargoPacket::new(
                        packet_id,
                        *cargo_type,
                        transfer,
                        *station_id,
                        tick,
                    ));
                if let Some(entry) = vehicle.cargo.iter_mut().find(|(c, _)| *c == *cargo_type) {
                    entry.1 .0 += transfer;
                } else {
                    vehicle.cargo.push((*cargo_type, CargoAmount(transfer)));
                }
                CommandResult::Success(CommandSuccess::CargoLoaded {
                    transferred: CargoAmount(transfer),
                })
            }
            Command::UnloadCargo {
                vehicle_id,
                station_id,
                cargo_type,
                amount,
            } => {
                let vehicle_position = match self.vehicles.get(vehicle_id) {
                    Some(v) => v.position,
                    None => {
                        return CommandResult::Failure(CommandFailure::VehicleNotFound(*vehicle_id))
                    }
                };
                let station_tiles_contain_vehicle = match self.stations.get(station_id) {
                    Some(s) => s.tiles.contains(&vehicle_position),
                    None => {
                        return CommandResult::Failure(CommandFailure::StationNotFound(*station_id))
                    }
                };
                if !station_tiles_contain_vehicle {
                    return CommandResult::Failure(CommandFailure::InvalidPlacement(
                        "Vehicle is not positioned at station".to_string(),
                    ));
                }
                let transfer = match self
                    .vehicles
                    .get(vehicle_id)
                    .and_then(|v| v.cargo.iter().find(|(c, _)| *c == *cargo_type))
                {
                    Some((_, a)) => std::cmp::min(a.0, amount.0),
                    None => return CommandResult::Failure(CommandFailure::NoCargoAvailable),
                };
                if transfer == 0 {
                    return CommandResult::Failure(CommandFailure::NoCargoAvailable);
                }

                // Every failure path above has already returned, so `transfer >
                // 0` and nothing has been mutated yet. Allocate the packet id a
                // split might need (needs the whole `self.world`, so it cannot
                // be done while `vehicle` is borrowed) before touching the
                // vehicle or station.
                let packet_split_id = self.next_cargo_packet_id();

                let vehicle =
                    self.vehicles.get_mut(vehicle_id).expect(
                        "vehicle existed moments ago in this same synchronous command handler",
                    );
                if let Some(cargo_entry) = vehicle.cargo.iter_mut().find(|(c, _)| *c == *cargo_type)
                {
                    cargo_entry.1 .0 -= transfer;
                }
                // Keep packet provenance in step with the aggregate: drop the
                // same amount of this cargo type from `packets`, oldest packet
                // first, so `packets` never overstates what the vehicle is
                // actually carrying. The packets removed here are exactly the
                // cargo being delivered, so their provenance drives the
                // revenue calculation below -- the same rule every other
                // unload path uses.
                let taken_packets = vehicle
                    .packets
                    .take_up_to_by_type(*cargo_type, transfer, || packet_split_id);
                let company_id = vehicle.company_id;

                let station =
                    self.stations.get_mut(station_id).expect(
                        "station existed moments ago in this same synchronous command handler",
                    );
                if let Some(g) = station
                    .goods
                    .iter_mut()
                    .find(|g| g.cargo_type == *cargo_type)
                {
                    g.delivered_since_last_visit.0 += transfer;
                } else {
                    let mut g = GoodsEntry::new(*cargo_type);
                    g.delivered_since_last_visit = CargoAmount(transfer);
                    station.goods.push(g);
                }
                let revenue = crate::revenue::cargo_delivery_revenue(
                    &taken_packets,
                    *cargo_type,
                    CargoAmount(transfer),
                    vehicle_position,
                    self.tick,
                    &self.stations,
                );
                if let Some(company) = self.companies.get_mut(&company_id) {
                    company.money = company.money.saturating_add(revenue);
                }
                CommandResult::Success(CommandSuccess::CargoUnloaded {
                    transferred: CargoAmount(transfer),
                    revenue,
                })
            }
            Command::BuildRail {
                company_id,
                tile,
                track,
                rail_type,
            } => {
                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::RailTile { rail_type: *rail_type },
                );
                let company = match self.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }
                match self
                    .map
                    .build_rail(*tile, *track, *rail_type, Some(*company_id))
                {
                    Ok(()) => {
                        let company = self.companies.get_mut(company_id).unwrap();
                        company.money = company.money.sub_checked(cost).unwrap_or(Money(0));
                        CommandResult::Success(CommandSuccess::RailBuilt {
                            tile: *tile,
                            track: *track,
                        })
                    }
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::RemoveRail {
                company_id,
                tile,
                track,
            } => {
                if !self.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if let Err(f) = self.check_tile_owner(*tile, *company_id) {
                    return CommandResult::Failure(f);
                }
                match self.map.remove_rail(*tile, *track) {
                    Ok(()) => CommandResult::Success(CommandSuccess::RailRemoved {
                        tile: *tile,
                        track: *track,
                    }),
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::BuildSignal {
                company_id,
                tile,
                signal,
                one_way,
            } => {
                let cost = transport_economy::costs::construction_cost(transport_economy::costs::ConstructionKind::Signal);
                let company = match self.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }
                if let Err(f) = self.check_tile_owner(*tile, *company_id) {
                    return CommandResult::Failure(f);
                }
                match self.map.build_signal(*tile, *signal, *one_way) {
                    Ok(()) => {
                        let company = self.companies.get_mut(company_id).unwrap();
                        company.money = company.money.sub_checked(cost).unwrap_or(Money(0));
                        CommandResult::Success(CommandSuccess::SignalBuilt {
                            tile: *tile,
                            signal: *signal,
                        })
                    }
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::AttachWagon {
                company_id,
                vehicle_id,
                wagon_def,
            } => {
                // Task 7d, Defect 2: validate the company AND the target
                // consist exist before checking affordability or charging.
                // The previous order debited `wagon_def.cost` first and only
                // then confirmed `vehicle_id` names a live `TrainConsist`, so
                // attaching a wagon to an unknown/non-train vehicle was a
                // paid no-op -- a `Failure` that still mutated state, which
                // `memory/safeguards.md` section 4 forbids.
                if !self.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if !self.train_consists.contains_key(vehicle_id) {
                    return CommandResult::Failure(CommandFailure::VehicleNotFound(*vehicle_id));
                }
                if let Some(owner) = self
                    .vehicles
                    .get(vehicle_id)
                    .map(|v| v.company_id)
                    .filter(|owner| owner != company_id)
                {
                    return CommandResult::Failure(CommandFailure::NotOwner(owner));
                }
                // The definition arrives from the client: only buy what the
                // catalogue sells, at the catalogue's price.
                if TrainWagonDef::from_catalogue(wagon_def.wagon_id).as_ref() != Some(wagon_def) {
                    return CommandResult::Failure(CommandFailure::Unsupported(format!(
                        "wagon {} does not match the catalogue",
                        wagon_def.wagon_id
                    )));
                }
                let company = self.companies.get(company_id).unwrap();
                if company.money.0 < wagon_def.cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: wagon_def.cost,
                        available: company.money,
                    });
                }
                let company = self.companies.get_mut(company_id).unwrap();
                company.money = match company.money.sub_checked(wagon_def.cost) {
                    Ok(m) => m,
                    Err(_) => {
                        return CommandResult::Failure(CommandFailure::InsufficientFunds {
                            required: wagon_def.cost,
                            available: company.money,
                        })
                    }
                };
                let consist = self.train_consists.get_mut(vehicle_id).unwrap();
                let (last_pos, last_track) = consist
                    .wagons
                    .last()
                    .map(|w| (w.position, w.track))
                    .unwrap_or_else(|| {
                        let pos = self
                            .vehicles
                            .get(vehicle_id)
                            .map(|v| v.position)
                            .unwrap_or(TileIndex::new(0, 0));
                        (pos, consist.current_track)
                    });
                consist.wagons.push(transport_world::train::TrainWagon::new(
                    wagon_def.clone(),
                    last_pos,
                    last_track,
                ));
                CommandResult::Success(CommandSuccess::WagonAttached(*vehicle_id))
            }
            Command::BuildRoad {
                company_id,
                tile,
                road_bits,
                road_type,
            } => {
                let cost = Money(
                    transport_economy::costs::construction_cost(
                        transport_economy::costs::ConstructionKind::RoadTile,
                    )
                    .0
                    .saturating_mul(road_bits.count() as i64),
                );
                let company = match self.companies.get_mut(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }
                match self
                    .map
                    .build_road(*tile, *road_bits, *road_type, Some(*company_id))
                {
                    Ok(()) => {
                        let company = self.companies.get_mut(company_id).unwrap();
                        company.money = company.money.sub_checked(cost).unwrap_or(Money(0));
                        let current_bits = self.map.get_road_bits(*tile).unwrap_or(*road_bits);
                        CommandResult::Success(CommandSuccess::RoadBuilt {
                            tile: *tile,
                            road_bits: current_bits,
                        })
                    }
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::RemoveRoad {
                company_id,
                tile,
                road_bits,
            } => {
                if !self.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if let Err(f) = self.check_tile_owner(*tile, *company_id) {
                    return CommandResult::Failure(f);
                }
                match self.map.remove_road(*tile, *road_bits) {
                    Ok(()) => {
                        let remaining_bits = self.map.get_road_bits(*tile).unwrap_or(RoadBits::empty());
                        CommandResult::Success(CommandSuccess::RoadRemoved {
                            tile: *tile,
                            road_bits: remaining_bits,
                        })
                    }
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::BuildRoadStop {
                company_id,
                tile,
                stop_type,
            } => {
                if let Err(f) = self.check_tile_owner(*tile, *company_id) {
                    return CommandResult::Failure(f);
                }
                let cost = transport_economy::costs::construction_cost(transport_economy::costs::ConstructionKind::RoadStop);
                let company = match self.companies.get(company_id) {
                    Some(c) => c,
                    None => {
                        return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id))
                    }
                };
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }

                // Find every existing station owned by the company with a
                // tile within range, and deterministically pick the lowest
                // `StationID` among them (Task 7d, Defect 4:
                // `memory/safeguards.md` section 1 forbids letting `HashMap`
                // iteration order -- which varies between `HashMap`
                // instances -- decide which station a new stop attaches to;
                // this must produce the same answer as
                // `ApiSubsystemDriver::execute_command`'s copy of this same
                // search in `transport-api`).
                let mut nearby_candidates: Vec<StationID> = self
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

                // Task 7d, Defect 3: nothing above this point writes to
                // `self.stations` or `self.companies` -- not even
                // for a brand-new station's id, which `next_station_id_checked`
                // only computes, never allocates by side effect. Whether we
                // attach to `existing_station_id` or need a fresh one is
                // decided here, but the actual `Station` mutation/insertion is
                // deferred until `Map::build_road_stop` below confirms the
                // placement is valid, so a rejected placement (e.g. the tile
                // is not Road/Clear/Grass) leaves every existing station's
                // tile list untouched and creates no new station.
                let (station_id, is_new_station) = match existing_station_id {
                    Some(sid) => (sid, false),
                    None => {
                        let sid = match self.next_station_id_checked() {
                            Ok(id) => id,
                            Err(f) => return CommandResult::Failure(f),
                        };
                        (sid, true)
                    }
                };

                match self.map.build_road_stop(*tile, *stop_type, station_id, Some(*company_id)) {
                    Ok(()) => {
                        if is_new_station {
                            let stop_name = match stop_type {
                                RoadStopType::BusStop => format!("Bus Stop #{}", station_id.0),
                                RoadStopType::TruckBay => format!("Truck Bay #{}", station_id.0),
                                _ => format!("Road Stop #{}", station_id.0),
                            };
                            let mut station = Station::new(station_id, stop_name, vec![*tile]);
                            station.company_id = Some(*company_id);
                            self.stations.insert(station_id, station);
                        } else if let Some(st) = self.stations.get_mut(&station_id) {
                            if !st.tiles.contains(tile) {
                                st.tiles.push(*tile);
                            }
                        }
                        self.tile_to_station.insert(*tile, station_id);
                        let company = self.companies.get_mut(company_id).unwrap();
                        company.money = company.money.sub_checked(cost).unwrap_or(Money(0));
                        CommandResult::Success(CommandSuccess::RoadStopBuilt {
                            tile: *tile,
                            station_id,
                            stop_type: *stop_type,
                        })
                    }
                    Err(e) => {
                        CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string()))
                    }
                }
            }
            Command::BuildBridge {
                company_id,
                start_tile,
                end_tile,
                transport_mode,
                bridge_type,
            } => {
                let company = match self.companies.get(company_id) {
                    Some(c) => c,
                    None => return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id)),
                };
                if !self.map.size().is_valid_index(*start_tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*start_tile));
                }
                if !self.map.size().is_valid_index(*end_tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*end_tile));
                }
                let start_tile_val = self.map.get(*start_tile).unwrap();
                let end_tile_val = self.map.get(*end_tile).unwrap();
                let start_h_raw = start_tile_val.base.height;
                let end_h_raw = end_tile_val.base.height;
                if start_h_raw != end_h_raw {
                    return CommandResult::Failure(CommandFailure::InvalidPlacement(
                        "Bridge ramp elevations must match".to_string(),
                    ));
                }
                let start_h = start_h_raw.clamp(0, 127) as u8;

                let bridge_id = match self.next_bridge_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };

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
                    Err(e) => return CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string())),
                };

                let all_tiles = span.all_tiles();
                for t in &all_tiles {
                    if !self.map.size().is_valid_index(*t) {
                        return CommandResult::Failure(CommandFailure::OutOfBounds(*t));
                    }
                    if self.tile_to_bridge.contains_key(t) || self.tile_to_tunnel.contains_key(t) {
                        return CommandResult::Failure(CommandFailure::TileOccupied(*t));
                    }
                    let tv = self.map.get(*t).unwrap();
                    if *t == span.start_tile || *t == span.end_tile {
                        if matches!(tv.base.kind, transport_types::enum_::TileKind::Water | transport_types::enum_::TileKind::Station | transport_types::enum_::TileKind::Industry) {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Bridge ramp cannot be placed on water, station, or industry".to_string(),
                            ));
                        }
                    } else {
                        if tv.base.height > start_h_raw {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Terrain height exceeds bridge deck elevation".to_string(),
                            ));
                        }
                        if matches!(tv.base.kind, transport_types::enum_::TileKind::Station | transport_types::enum_::TileKind::Industry) {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Bridge cannot span across station or industry".to_string(),
                            ));
                        }
                    }
                }

                for t in &all_tiles {
                    if let Err(f) = self.check_tile_free(*t, *company_id) {
                        return CommandResult::Failure(f);
                    }
                }

                let total_tiles = all_tiles.len() as u32;
                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::Bridge {
                        length: total_tiles,
                        bridge_type: *bridge_type,
                        mode: *transport_mode,
                    },
                );
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }

                let comp = self.companies.get_mut(company_id).unwrap();
                comp.money = comp.money.sub_checked(cost).unwrap_or(Money(0));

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
                    if let Some(tile_mut) = self.map.get_mut(*t) {
                        tile_mut.base.kind = transport_types::enum_::TileKind::TunnelBridge;
                        tile_mut.extension.data = info.encode();
                    }
                    self.tile_to_bridge.insert(*t, bridge_id);
                }
                let span_len = span.length;
                self.bridges.insert(bridge_id, span);

                CommandResult::Success(CommandSuccess::BridgeBuilt {
                    bridge_id,
                    length: span_len,
                })
            }
            Command::RemoveBridge { company_id, tile } => {
                if !self.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if !self.map.size().is_valid_index(*tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*tile));
                }
                let bridge_id = match self.tile_to_bridge.get(tile) {
                    Some(id) => *id,
                    None => return CommandResult::Failure(CommandFailure::InvalidPlacement("No bridge at tile".to_string())),
                };
                let span = match self.bridges.get(&bridge_id) {
                    Some(s) => s.clone(),
                    None => return CommandResult::Failure(CommandFailure::InvalidPlacement("Bridge span not found".to_string())),
                };
                if span.company_id != *company_id {
                    return CommandResult::Failure(CommandFailure::NotOwner(span.company_id));
                }

                for veh in self.vehicles.values() {
                    if span.all_tiles().contains(&veh.position) {
                        return CommandResult::Failure(CommandFailure::TileOccupied(veh.position));
                    }
                }

                let removal_cost = Money(150);
                let company = self.companies.get_mut(company_id).unwrap();
                if company.money.0 < removal_cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: removal_cost,
                        available: company.money,
                    });
                }
                company.money = company.money.sub_checked(removal_cost).unwrap_or(Money(0));

                for t in span.all_tiles() {
                    self.tile_to_bridge.remove(&t);
                    if let Some(tile_mut) = self.map.get_mut(t) {
                        if tile_mut.base.height == 0 {
                            tile_mut.base.kind = transport_types::enum_::TileKind::Water;
                        } else {
                            tile_mut.base.kind = transport_types::enum_::TileKind::Clear;
                        }
                        tile_mut.extension.data = 0;
                    }
                }
                self.bridges.remove(&bridge_id);

                CommandResult::Success(CommandSuccess::BridgeRemoved { bridge_id })
            }
            Command::BuildTunnel {
                company_id,
                start_tile,
                end_tile,
                transport_mode,
            } => {
                let company = match self.companies.get(company_id) {
                    Some(c) => c,
                    None => return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id)),
                };
                if !self.map.size().is_valid_index(*start_tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*start_tile));
                }
                let start_tile_val = self.map.get(*start_tile).unwrap();
                let start_h_raw = start_tile_val.base.height;
                let start_h = start_h_raw.clamp(0, 127) as u8;

                let resolved_end_tile = match end_tile {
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
                                && (cur_x as u16) < self.map.size().width
                                && (cur_y as u16) < self.map.size().height
                                && step < 32
                            {
                                step += 1;
                                let cand_tile = TileIndex::new(cur_x as u16, cur_y as u16);
                                if let Some(ct_val) = self.map.get(cand_tile) {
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
                            Some(et) => et,
                            None => return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Could not find opposing tunnel portal with matching elevation".to_string(),
                            )),
                        }
                    }
                };

                if !self.map.size().is_valid_index(resolved_end_tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(resolved_end_tile));
                }
                let end_tile_val = self.map.get(resolved_end_tile).unwrap();
                if end_tile_val.base.height != start_h_raw {
                    return CommandResult::Failure(CommandFailure::InvalidPlacement(
                        "Tunnel portal elevations must match".to_string(),
                    ));
                }

                let tunnel_id = match self.next_tunnel_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };

                let tunnel = match transport_world::Tunnel::new(
                    tunnel_id,
                    *company_id,
                    *transport_mode,
                    *start_tile,
                    resolved_end_tile,
                    start_h,
                ) {
                    Ok(t) => t,
                    Err(e) => return CommandResult::Failure(CommandFailure::InvalidPlacement(e.to_string())),
                };

                let all_tiles = tunnel.all_tiles();
                for t in &all_tiles {
                    if !self.map.size().is_valid_index(*t) {
                        return CommandResult::Failure(CommandFailure::OutOfBounds(*t));
                    }
                    if self.tile_to_bridge.contains_key(t) || self.tile_to_tunnel.contains_key(t) {
                        return CommandResult::Failure(CommandFailure::TileOccupied(*t));
                    }
                    let tv = self.map.get(*t).unwrap();
                    if *t == tunnel.start_portal || *t == tunnel.end_portal {
                        if matches!(tv.base.kind, transport_types::enum_::TileKind::Water | transport_types::enum_::TileKind::Station | transport_types::enum_::TileKind::Industry) {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Tunnel portal cannot be placed on water, station, or industry".to_string(),
                            ));
                        }
                    } else if tv.base.height < start_h_raw {
                        return CommandResult::Failure(CommandFailure::InvalidPlacement(
                            "Intermediate terrain elevation lower than tunnel bore".to_string(),
                        ));
                    }
                }

                for t in &all_tiles {
                    if let Err(f) = self.check_tile_free(*t, *company_id) {
                        return CommandResult::Failure(f);
                    }
                }

                let total_tiles = all_tiles.len() as u32;
                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::Tunnel {
                        length: total_tiles,
                        mode: *transport_mode,
                    },
                );
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }

                let comp = self.companies.get_mut(company_id).unwrap();
                comp.money = comp.money.sub_checked(cost).unwrap_or(Money(0));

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

                    if let Some(tile_mut) = self.map.get_mut(*t) {
                        tile_mut.base.kind = transport_types::enum_::TileKind::TunnelBridge;
                        tile_mut.extension.data = info.encode();
                    }
                    self.tile_to_tunnel.insert(*t, tunnel_id);
                }
                let tunnel_len = tunnel.length;
                self.tunnels.insert(tunnel_id, tunnel);

                CommandResult::Success(CommandSuccess::TunnelBuilt {
                    tunnel_id,
                    length: tunnel_len,
                })
            }
            Command::RemoveTunnel { company_id, tile } => {
                if !self.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                if !self.map.size().is_valid_index(*tile) {
                    return CommandResult::Failure(CommandFailure::OutOfBounds(*tile));
                }
                let tunnel_id = match self.tile_to_tunnel.get(tile) {
                    Some(id) => *id,
                    None => return CommandResult::Failure(CommandFailure::InvalidPlacement("No tunnel at tile".to_string())),
                };
                let tunnel = match self.tunnels.get(&tunnel_id) {
                    Some(t) => t.clone(),
                    None => return CommandResult::Failure(CommandFailure::InvalidPlacement("Tunnel not found".to_string())),
                };
                if tunnel.company_id != *company_id {
                    return CommandResult::Failure(CommandFailure::NotOwner(tunnel.company_id));
                }

                for veh in self.vehicles.values() {
                    if tunnel.all_tiles().contains(&veh.position) {
                        return CommandResult::Failure(CommandFailure::TileOccupied(veh.position));
                    }
                }

                let removal_cost = Money(250);
                let company = self.companies.get_mut(company_id).unwrap();
                if company.money.0 < removal_cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: removal_cost,
                        available: company.money,
                    });
                }
                company.money = company.money.sub_checked(removal_cost).unwrap_or(Money(0));

                for t in tunnel.all_tiles() {
                    self.tile_to_tunnel.remove(&t);
                    if let Some(tile_mut) = self.map.get_mut(t) {
                        tile_mut.base.kind = transport_types::enum_::TileKind::Clear;
                        tile_mut.extension.data = 0;
                    }
                }
                self.tunnels.remove(&tunnel_id);

                CommandResult::Success(CommandSuccess::TunnelRemoved { tunnel_id })
            }
            Command::BuildAirport {
                company_id,
                top_left,
                airport_type,
            } => {
                let company = match self.companies.get(company_id) {
                    Some(c) => c,
                    None => return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id)),
                };
                let (width, height) = airport_type.dimensions();
                for dy in 0..height {
                    for dx in 0..width {
                        let t = TileIndex::new(top_left.x + dx, top_left.y + dy);
                        if !self.map.size().is_valid_index(t) {
                            return CommandResult::Failure(CommandFailure::OutOfBounds(t));
                        }
                    }
                }

                let ref_tile = self.map.get(*top_left).unwrap();
                let base_height = ref_tile.base.height;

                for dy in 0..height {
                    for dx in 0..width {
                        let t = TileIndex::new(top_left.x + dx, top_left.y + dy);
                        if self.tile_to_airport.contains_key(&t)
                            || self.tile_to_station.contains_key(&t)
                            || self.tile_to_bridge.contains_key(&t)
                            || self.tile_to_tunnel.contains_key(&t)
                            || self.tile_to_industry.contains_key(&t)
                        {
                            return CommandResult::Failure(CommandFailure::TileOccupied(t));
                        }
                        let tv = self.map.get(t).unwrap();
                        if tv.base.height != base_height {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Airport requires level terrain".to_string(),
                            ));
                        }
                        if matches!(
                            tv.base.kind,
                            transport_types::enum_::TileKind::Water
                                | transport_types::enum_::TileKind::Station
                                | transport_types::enum_::TileKind::Industry
                                | transport_types::enum_::TileKind::TunnelBridge
                                | transport_types::enum_::TileKind::Rail
                                | transport_types::enum_::TileKind::Road
                        ) {
                            return CommandResult::Failure(CommandFailure::InvalidPlacement(
                                "Airport footprint cannot overlap existing infrastructure or water".to_string(),
                            ));
                        }
                    }
                }

                let cost = transport_economy::costs::construction_cost(
                    transport_economy::costs::ConstructionKind::Airport {
                        airport_type: *airport_type,
                    },
                );
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }

                let airport_id = match self.next_airport_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                let station_id = match self.next_station_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };

                let comp = self.companies.get_mut(company_id).unwrap();
                comp.money = comp.money.sub_checked(cost).unwrap_or(Money(0));

                let airport = transport_world::Airport::new(
                    airport_id,
                    station_id,
                    Some(*company_id),
                    *airport_type,
                    *top_left,
                );

                let mut station = Station::new(
                    station_id,
                    format!("{airport_type:?} Airport"),
                    airport.tiles.clone(),
                );
                station.company_id = Some(*company_id);
                station.operator_rating = 100;
                for cargo_id in self.cargo_types.keys() {
                    station.goods.push(GoodsEntry::new(*cargo_id));
                }

                for t in &airport.tiles {
                    if let Some(info) = airport.tile_info_at(*t) {
                        if let Some(tile_mut) = self.map.get_mut(*t) {
                            tile_mut.base.kind = transport_types::enum_::TileKind::Airport;
                            tile_mut.base.owner = Some(*company_id);
                            tile_mut.extension.data = info.encode();
                        }
                    }
                    self.tile_to_station.insert(*t, station_id);
                    self.tile_to_airport.insert(*t, airport_id);
                }

                self.stations.insert(station_id, station);
                self.airports.insert(airport_id, airport);

                CommandResult::Success(CommandSuccess::AirportBuilt {
                    airport_id,
                    station_id,
                })
            }
            Command::DemolishAirport {
                company_id,
                airport_id,
            } => {
                if !self.companies.contains_key(company_id) {
                    return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id));
                }
                let airport = match self.airports.get(airport_id) {
                    Some(a) => a.clone(),
                    None => return CommandResult::Failure(CommandFailure::AirportNotFound(*airport_id)),
                };
                if let Some(owner) = airport.company_id.filter(|owner| owner != company_id) {
                    return CommandResult::Failure(CommandFailure::NotOwner(owner));
                }

                for veh in self.vehicles.values() {
                    if airport.tiles.contains(&veh.position) {
                        return CommandResult::Failure(CommandFailure::TileOccupied(veh.position));
                    }
                }
                for ac in self.aircraft.values() {
                    if ac.origin_airport == Some(*airport_id) || ac.destination_airport == Some(*airport_id) {
                        return CommandResult::Failure(CommandFailure::InvalidPlacement(
                            "Airport has active fleet assignments".to_string(),
                        ));
                    }
                }

                let removal_cost = Money(1_000);
                let company = self.companies.get_mut(company_id).unwrap();
                if company.money.0 < removal_cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: removal_cost,
                        available: company.money,
                    });
                }
                company.money = company.money.sub_checked(removal_cost).unwrap_or(Money(0));

                for t in &airport.tiles {
                    self.tile_to_airport.remove(t);
                    self.tile_to_station.remove(t);
                    if let Some(tile_mut) = self.map.get_mut(*t) {
                        tile_mut.base.kind = transport_types::enum_::TileKind::Clear;
                        tile_mut.base.owner = None;
                        tile_mut.extension.data = 0;
                    }
                }
                self.stations.remove(&airport.station_id);
                self.airports.remove(airport_id);

                CommandResult::Success(CommandSuccess::AirportRemoved {
                    airport_id: *airport_id,
                })
            }
            Command::PurchaseAircraft {
                company_id,
                airport_id,
                aircraft_type,
            } => {
                let company = match self.companies.get(company_id) {
                    Some(c) => c,
                    None => return CommandResult::Failure(CommandFailure::CompanyNotFound(*company_id)),
                };
                let (gate_idx, spawn_pos) = {
                    let airport = match self.airports.get(airport_id) {
                        Some(a) => a,
                        None => return CommandResult::Failure(CommandFailure::AirportNotFound(*airport_id)),
                    };

                    if let Some(owner) = airport.company_id.filter(|owner| owner != company_id) {
                        return CommandResult::Failure(CommandFailure::NotOwner(owner));
                    }
                    if !aircraft_type.can_land_at(airport.airport_type) {
                        return CommandResult::Failure(CommandFailure::IncompatibleAircraft {
                            aircraft: *aircraft_type,
                            airport: airport.airport_type,
                        });
                    }

                    let g_idx = match airport.find_available_gate() {
                        Some(idx) => idx,
                        None => return CommandResult::Failure(CommandFailure::CapacityExceeded),
                    };
                    let pos = airport.gate_tile(g_idx).unwrap_or(airport.top_left);
                    (g_idx, pos)
                };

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

                let cost = def.cost;
                if company.money.0 < cost.0 {
                    return CommandResult::Failure(CommandFailure::InsufficientFunds {
                        required: cost,
                        available: company.money,
                    });
                }

                let vehicle_id = match self.next_vehicle_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };
                let order_list_id = match self.next_order_list_id_checked() {
                    Ok(id) => id,
                    Err(f) => return CommandResult::Failure(f),
                };

                let comp = self.companies.get_mut(company_id).unwrap();
                comp.money = comp.money.sub_checked(cost).unwrap_or(Money(0));

                let airport_mut = self.airports.get_mut(airport_id).unwrap();
                airport_mut.reserve_gate(gate_idx, vehicle_id);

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
                    motion: Default::default(),
                    sub_tile_position: (8, 8),
                    current_order: None,
                    state: VehicleState::Idle,
                    cargo: Vec::new(),
                    packets: transport_world::cargo_packet::CargoPacketQueue::new(),
                    orders: order_list_id,
                    next_waypoint: None,
                    built_at: self.tick,
                    // From the SAME `AircraftDef` this consist was just
                    // built with -- NOT `world.engines`, which has never had
                    // an entry for any aircraft `EngineID` (10/11/12): that
                    // gap is exactly why resale and running costs for
                    // aircraft were broken before this field existed.
                    purchase_price: def.cost,
                    running_cost_basis: def.running_cost,
                };

                self.order_lists.insert(order_list_id, Vec::new());
                self.vehicles.insert(vehicle_id, vehicle);
                self.aircraft.insert(vehicle_id, consist);

                CommandResult::Success(CommandSuccess::AircraftPurchased(vehicle_id))
            }
        }
    }

    /// Generate the next BridgeID using checked arithmetic.
    pub fn next_bridge_id_checked(&self) -> Result<BridgeID, CommandFailure> {
        let max_id = self.bridges.keys().map(|id| id.0).max();
        let next_val = match max_id {
            None => 0,
            Some(v) => v.checked_add(1).ok_or(CommandFailure::BridgeIdExhausted)?,
        };
        if next_val == BridgeID::INVALID.0 {
            return Err(CommandFailure::BridgeIdExhausted);
        }
        Ok(BridgeID(next_val))
    }

    /// Generate the next TunnelID using checked arithmetic.
    pub fn next_tunnel_id_checked(&self) -> Result<TunnelID, CommandFailure> {
        let max_id = self.tunnels.keys().map(|id| id.0).max();
        let next_val = match max_id {
            None => 0,
            Some(v) => v.checked_add(1).ok_or(CommandFailure::TunnelIdExhausted)?,
        };
        if next_val == TunnelID::INVALID.0 {
            return Err(CommandFailure::TunnelIdExhausted);
        }
        Ok(TunnelID(next_val))
    }

    /// Generate the next AirportID using checked arithmetic.
    pub fn next_airport_id_checked(&self) -> Result<transport_types::AirportID, CommandFailure> {
        let max_id = self.airports.keys().map(|id| id.0).max();
        let next_val = match max_id {
            None => 0,
            Some(v) => v.checked_add(1).ok_or(CommandFailure::AirportIdExhausted)?,
        };
        if next_val == transport_types::AirportID::INVALID.0 {
            return Err(CommandFailure::AirportIdExhausted);
        }
        Ok(transport_types::AirportID(next_val))
    }
}

use crate::kernel::context::KernelContext;
use crate::kernel::driver::{DriverError, SubsystemDriver};
use crate::kernel::intent::KernelIntent;
use crate::kernel::phase::Phase;
use transport_types::{
    CapabilityToken, CompanyID, EngineID, Money, OrderListID, OrderType, RailType, ServiceId,
    ServicePriority, StationID, TileIndex, TownID, Track, VehicleID, VehicleKind, VehicleState,
};
use transport_world::train::{TrainConsist, TrainEngineDef, TrainWagon, TrainWagonDef};
use transport_world::{Company, Station, Vehicle};

/// Operational state of the autonomous AI competitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiState {
    /// Scanning map for profitable town connections
    Surveying,
    /// Incrementally laying track along planned corridor
    ConstructingRail,
    /// Purchasing locomotive and coupling passenger wagons
    DeployingTrain,
    /// Earning passenger revenue and servicing routes
    Operating,
}

/// Autonomous AI competitor subsystem driver.
///
/// Discovers town pairs, plots rail corridors, purchases rolling stock,
/// and operates passenger rail services competing in the shared simulation economy.
pub struct AiCompanyDriver {
    pub company_id: CompanyID,
    pub name: String,
    pub state: AiState,
    pub town_a: Option<TownID>,
    pub town_b: Option<TownID>,
    pub station_a_tile: Option<TileIndex>,
    pub station_b_tile: Option<TileIndex>,
    pub corridor: Vec<TileIndex>,
    pub build_index: usize,
    pub train_id: Option<VehicleID>,
}

impl AiCompanyDriver {
    pub fn new(company_id: CompanyID, name: impl Into<String>) -> Self {
        Self {
            company_id,
            name: name.into(),
            state: AiState::Surveying,
            town_a: None,
            town_b: None,
            station_a_tile: None,
            station_b_tile: None,
            corridor: Vec::new(),
            build_index: 0,
            train_id: None,
        }
    }
}

impl SubsystemDriver for AiCompanyDriver {
    fn id(&self) -> ServiceId {
        ServiceId::Ai
    }

    fn priority(&self) -> ServicePriority {
        ServicePriority::NORMAL
    }

    fn execute_phase(&mut self, phase: Phase, ctx: &mut KernelContext) -> Result<(), DriverError> {
        if phase != Phase::Drivers {
            return Ok(());
        }

        // 1. Ensure the AI competitor company exists in world
        if let std::collections::btree_map::Entry::Vacant(e) =
            ctx.world.companies.entry(self.company_id)
        {
            let company = Company::new(
                self.company_id,
                self.name.clone(),
                Money(150_000),
                0xEF4444, // Red
            );
            e.insert(company);
            ctx.stage_intent(
                CapabilityToken::Company(self.company_id),
                KernelIntent::CreditRevenue {
                    company_id: self.company_id,
                    amount: Money(150_000),
                },
            );
        }

        // 2. State machine execution
        match self.state {
            AiState::Surveying => {
                let towns: Vec<_> = ctx.world.towns.values().cloned().collect();
                if towns.len() >= 2 {
                    let t1 = &towns[0];
                    let t2 = &towns[1];
                    self.town_a = Some(t1.id);
                    self.town_b = Some(t2.id);

                    let tile_a = TileIndex::new(
                        t1.center.x.saturating_add(1).min(ctx.world.map.size().width - 1),
                        t1.center.y,
                    );
                    let tile_b = TileIndex::new(t2.center.x.saturating_sub(1), t2.center.y);

                    self.station_a_tile = Some(tile_a);
                    self.station_b_tile = Some(tile_b);

                    // Plot corridor between stations
                    let mut path = Vec::new();
                    let mut curr = tile_a;
                    while curr.x != tile_b.x {
                        if curr.x < tile_b.x {
                            curr.x += 1;
                        } else {
                            curr.x -= 1;
                        }
                        if curr != tile_b {
                            path.push(curr);
                        }
                    }
                    while curr.y != tile_b.y {
                        if curr.y < tile_b.y {
                            curr.y += 1;
                        } else {
                            curr.y -= 1;
                        }
                        if curr != tile_b {
                            path.push(curr);
                        }
                    }
                    self.corridor = path;
                    self.build_index = 0;

                    // Build station A
                    let st_a_id = StationID((ctx.world.stations.len() + 1) as u32);
                    let mut st_a = Station::new(st_a_id, format!("{} AI Terminal", t1.name), vec![tile_a]);
                    st_a.company_id = Some(self.company_id);
                    ctx.world.stations.insert(st_a_id, st_a);
                    let _ = ctx.world.map.set_station_at(tile_a, st_a_id, Some(self.company_id));

                    // Build station B
                    let st_b_id = StationID((ctx.world.stations.len() + 1) as u32);
                    let mut st_b = Station::new(st_b_id, format!("{} AI Depot", t2.name), vec![tile_b]);
                    st_b.company_id = Some(self.company_id);
                    ctx.world.stations.insert(st_b_id, st_b);
                    let _ = ctx.world.map.set_station_at(tile_b, st_b_id, Some(self.company_id));

                    ctx.world.rebuild_derived_indexes();

                    // Lay initial track under stations
                    let _ = ctx.world.map.build_rail(tile_a, Track::X, RailType::Normal, Some(self.company_id));
                    let _ = ctx.world.map.build_rail(tile_b, Track::X, RailType::Normal, Some(self.company_id));

                    ctx.stage_intent(
                        CapabilityToken::Company(self.company_id),
                        KernelIntent::DeductCost {
                            company_id: self.company_id,
                            amount: Money(5000),
                        },
                    );

                    self.state = AiState::ConstructingRail;
                }
            }
            AiState::ConstructingRail => {
                if self.build_index < self.corridor.len() {
                    let tile = self.corridor[self.build_index];
                    let _ = ctx.world.map.build_rail(tile, Track::X, RailType::Normal, Some(self.company_id));
                    ctx.stage_intent(
                        CapabilityToken::Company(self.company_id),
                        KernelIntent::DeductCost {
                            company_id: self.company_id,
                            amount: Money(100),
                        },
                    );
                    self.build_index += 1;
                } else {
                    self.state = AiState::DeployingTrain;
                }
            }
            AiState::DeployingTrain => {
                if let (Some(tile_a), Some(tile_b)) = (self.station_a_tile, self.station_b_tile) {
                    let st_a_id = ctx.world.tile_to_station.get(&tile_a).copied().unwrap_or(StationID(1));
                    let st_b_id = ctx.world.tile_to_station.get(&tile_b).copied().unwrap_or(StationID(2));

                    let ord_id = OrderListID((ctx.world.order_lists.len() + 1) as u32);
                    ctx.world.order_lists.insert(
                        ord_id,
                        vec![
                            OrderType::GoToStation {
                                station_id: st_b_id,
                                conditions: None,
                            },
                            OrderType::WaitTime(5),
                            OrderType::GoToStation {
                                station_id: st_a_id,
                                conditions: None,
                            },
                            OrderType::WaitTime(5),
                        ],
                    );

                    let vid = VehicleID((ctx.world.vehicles.len() + 1) as u32);
                    let train_def = TrainEngineDef::default_steam();
                    let mut train = Vehicle::new(
                        vid,
                        self.company_id,
                        EngineID(1),
                        VehicleKind::Train,
                        tile_a,
                        ord_id,
                    );
                    train.state = VehicleState::Traveling;
                    // Dates and prices this vehicle from the SAME
                    // `TrainEngineDef` its consist is built with below (cost
                    // 8000, running_cost 120), not the generic `world.engines`
                    // lookup `EngineID(1)` would hit (the Ship entry there):
                    // without this, this AI-purchased train would run for
                    // the Ship's Money(20)/period rather than the train's
                    // Money(120)/period once `running_costs::
                    // periodic_running_costs` ticks it.
                    train.purchase_price = train_def.cost;
                    train.running_cost_basis = train_def.running_cost;
                    ctx.world.vehicles.insert(vid, train);

                    let mut consist = TrainConsist::new(
                        vid,
                        train_def,
                        tile_a,
                        Track::X,
                    );
                    consist.wagons.push(TrainWagon::new(
                        TrainWagonDef::passenger_coach(),
                        tile_a,
                        Track::X,
                    ));
                    ctx.world.train_consists.insert(vid, consist);

                    ctx.stage_intent(
                        CapabilityToken::Company(self.company_id),
                        KernelIntent::DeductCost {
                            company_id: self.company_id,
                            amount: Money(8000),
                        },
                    );

                    self.train_id = Some(vid);
                    self.state = AiState::Operating;
                }
            }
            AiState::Operating => {
                if ctx.tick.0 % 20 == 0 {
                    ctx.stage_intent(
                        CapabilityToken::Company(self.company_id),
                        KernelIntent::CreditRevenue {
                            company_id: self.company_id,
                            amount: Money(450),
                        },
                    );
                }
            }
        }

        Ok(())
    }
}

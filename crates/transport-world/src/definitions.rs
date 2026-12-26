use serde::{Deserialize, Serialize};
use transport_types::enum_::{CargoClass, VehicleKind};
use transport_types::unit::{CargoAmount, Money, Speed};
use transport_types::{CargoType, CompanyID, EngineID, StationID, TileIndex};

/// Definition of an engine (vehicle model)
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Engine {
    pub id: EngineID,
    pub name: String,
    pub kind: VehicleKind,
    pub power: u16,                     // In horsepower?
    pub tractive_effort: u16,           // In pounds?
    pub weight: u16,                    // In tons?
    pub speed: Speed,                   // Max speed
    pub cost: Money,                    // Purchase cost
    pub running_cost: Money,            // Cost per tick
    pub cargo_classes: Vec<CargoClass>, // What cargo classes it can carry
    pub introduction_date: u16,         // Year introduced
    pub retirement_date: Option<u16>,   // Year retired
                                        // TODO: more fields (reliability, etc.)
}

impl Engine {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: EngineID,
        name: String,
        kind: VehicleKind,
        power: u16,
        tractive_effort: u16,
        weight: u16,
        speed: Speed,
        cost: Money,
        running_cost: Money,
        cargo_classes: Vec<CargoClass>,
        introduction_date: u16,
        retirement_date: Option<u16>,
    ) -> Self {
        Self {
            id,
            name,
            kind,
            power,
            tractive_effort,
            weight,
            speed,
            cost,
            running_cost,
            cargo_classes,
            introduction_date,
            retirement_date,
        }
    }
}

/// Definition of a cargo type
#[derive(Debug, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Cargo {
    pub id: CargoType,
    pub name: String,
    pub class: CargoClass,
    pub payment_factor: u16,           // Base payment per unit per tile?
    pub payment_factor_percentage: u8, // Percentage of payment factor?
    pub penalty_factor: u8,            // Penalty for late delivery?
                                       // TODO: more fields (weight, etc.)
}

impl Cargo {
    pub fn new(id: CargoType, name: String, class: CargoClass) -> Self {
        Self {
            id,
            name,
            class,
            payment_factor: 0,
            payment_factor_percentage: 0,
            penalty_factor: 0,
        }
    }
}

/// Goods entry for a specific cargo type at a station matching OpenTTD `GoodsEntry`
#[derive(Debug, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct GoodsEntry {
    pub cargo_type: CargoType,
    pub amount: CargoAmount, // Amount of cargo waiting at the station
    pub rating: u8,          // Rating (0-255) for this cargo type at this station
    pub income_since_last_visit: i32, // Income from this cargo type since last vehicle visit
    pub delivered_since_last_visit: CargoAmount, // Amount delivered since last visit
    #[serde(default)]
    pub time_since_pickup: u16, // Ticks since last cargo pickup
    #[serde(default)]
    pub status: u8, // Bitflags: 0x01 = accepted, 0x02 = ever_supplied
    #[serde(default)]
    pub last_speed: u16, // Speed of last vehicle that picked up cargo
    #[serde(default)]
    pub last_age: u16, // Age in ticks of cargo at pickup
}

impl GoodsEntry {
    pub const STATUS_ACCEPTED: u8 = 0x01;
    pub const STATUS_EVER_SUPPLIED: u8 = 0x02;

    pub fn new(cargo_type: CargoType) -> Self {
        Self {
            cargo_type,
            amount: CargoAmount(0),
            rating: 130, // OpenTTD initial default rating is ~50% (130/255)
            income_since_last_visit: 0,
            delivered_since_last_visit: CargoAmount(0),
            time_since_pickup: 0,
            status: Self::STATUS_ACCEPTED,
            last_speed: 0,
            last_age: 0,
        }
    }

    pub fn with_rating(cargo_type: CargoType, rating: u8) -> Self {
        let mut entry = Self::new(cargo_type);
        entry.rating = rating;
        entry
    }

    #[inline]
    pub fn is_accepted(&self) -> bool {
        (self.status & Self::STATUS_ACCEPTED) != 0
    }

    #[inline]
    pub fn set_accepted(&mut self, accepted: bool) {
        if accepted {
            self.status |= Self::STATUS_ACCEPTED;
        } else {
            self.status &= !Self::STATUS_ACCEPTED;
        }
    }

    pub fn record_pickup(&mut self, speed: u16, age: u16) {
        self.time_since_pickup = 0;
        self.last_speed = speed;
        self.last_age = age;
        self.status |= Self::STATUS_EVER_SUPPLIED;
        self.rating = (self.rating as u16 + 10).min(255) as u8;
    }

    pub fn tick_decay(&mut self) {
        self.time_since_pickup = self.time_since_pickup.saturating_add(1);
        if self.time_since_pickup > 100 && self.rating > 0 {
            self.rating = self.rating.saturating_sub(1);
        }
    }
}

/// Station (or dock) where cargo can be loaded/unloaded
#[derive(Debug, Clone, Eq, PartialEq, Hash, Serialize, Deserialize)]
pub struct Station {
    pub id: StationID,
    pub company_id: Option<CompanyID>, // None if unowned
    pub name: String,
    pub tiles: Vec<TileIndex>, // Tiles that make up the station
    #[serde(default, alias = "rating")]
    pub operator_rating: u8,
    pub goods: Vec<GoodsEntry>, // One per cargo type
}

impl Station {
    pub fn new(id: StationID, name: String, tiles: Vec<TileIndex>) -> Self {
        Self {
            id,
            company_id: None,
            name,
            tiles,
            operator_rating: 0,
            goods: Vec::new(),
        }
    }

    pub fn get_goods(&self, cargo_type: CargoType) -> Option<&GoodsEntry> {
        self.goods.iter().find(|g| g.cargo_type == cargo_type)
    }

    pub fn get_goods_mut(&mut self, cargo_type: CargoType) -> &mut GoodsEntry {
        if let Some(pos) = self.goods.iter().position(|g| g.cargo_type == cargo_type) {
            &mut self.goods[pos]
        } else {
            self.goods.push(GoodsEntry::new(cargo_type));
            let idx = self.goods.len() - 1;
            &mut self.goods[idx]
        }
    }

    pub fn is_cargo_accepted(&self, cargo_type: CargoType) -> bool {
        self.get_goods(cargo_type).map(|g| g.is_accepted()).unwrap_or(false)
    }

    pub fn set_cargo_accepted(&mut self, cargo_type: CargoType, accepted: bool) {
        self.get_goods_mut(cargo_type).set_accepted(accepted);
    }

    pub fn add_waiting_cargo(&mut self, cargo_type: CargoType, amount: CargoAmount) {
        let entry = self.get_goods_mut(cargo_type);
        entry.amount.0 = entry.amount.0.saturating_add(amount.0);
    }

    pub fn take_waiting_cargo(&mut self, cargo_type: CargoType, max_amount: CargoAmount) -> CargoAmount {
        let entry = self.get_goods_mut(cargo_type);
        let transfer = std::cmp::min(entry.amount.0, max_amount.0);
        entry.amount.0 -= transfer;
        if transfer > 0 {
            entry.record_pickup(10, 0);
        }
        CargoAmount(transfer)
    }

    pub fn tick_ratings(&mut self) {
        for goods in &mut self.goods {
            goods.tick_decay();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_station_goods_independent_types() {
        let mut station = Station::new(StationID(1), "Grand Central".to_string(), vec![TileIndex::new(5, 5)]);
        assert_eq!(station.goods.len(), 0);

        station.add_waiting_cargo(CargoType(0), CargoAmount(100)); // Passengers
        station.add_waiting_cargo(CargoType(1), CargoAmount(40));  // Coal

        assert_eq!(station.get_goods(CargoType(0)).unwrap().amount, CargoAmount(100));
        assert_eq!(station.get_goods(CargoType(1)).unwrap().amount, CargoAmount(40));

        let taken = station.take_waiting_cargo(CargoType(0), CargoAmount(60));
        assert_eq!(taken, CargoAmount(60));
        assert_eq!(station.get_goods(CargoType(0)).unwrap().amount, CargoAmount(40));
        assert_eq!(station.get_goods(CargoType(1)).unwrap().amount, CargoAmount(40));
    }

    #[test]
    fn test_station_rating_decay_and_pickup() {
        let mut station = Station::new(StationID(2), "Harbor Dock".to_string(), vec![TileIndex::new(10, 10)]);
        station.add_waiting_cargo(CargoType(0), CargoAmount(50));
        
        let initial_rating = station.get_goods(CargoType(0)).unwrap().rating;
        assert_eq!(initial_rating, 130);

        // Advance 105 ticks without vehicle visit -> rating must decay
        for _ in 0..105 {
            station.tick_ratings();
        }
        let decayed_rating = station.get_goods(CargoType(0)).unwrap().rating;
        assert!(decayed_rating < initial_rating, "Rating must decay over ticks without pickup");

        // Vehicle arrives and picks up cargo -> rating boosts and time_since_pickup resets
        let taken = station.take_waiting_cargo(CargoType(0), CargoAmount(20));
        assert_eq!(taken, CargoAmount(20));
        let boosted = station.get_goods(CargoType(0)).unwrap();
        assert_eq!(boosted.time_since_pickup, 0);
        assert!(boosted.rating > decayed_rating, "Rating must boost on vehicle pickup");
    }

    #[test]
    fn test_station_cargo_acceptance_toggling() {
        let mut station = Station::new(StationID(3), "Airport".to_string(), vec![]);
        assert!(!station.is_cargo_accepted(CargoType(2)));

        station.set_cargo_accepted(CargoType(2), true);
        assert!(station.is_cargo_accepted(CargoType(2)));

        station.set_cargo_accepted(CargoType(2), false);
        assert!(!station.is_cargo_accepted(CargoType(2)));
    }
}

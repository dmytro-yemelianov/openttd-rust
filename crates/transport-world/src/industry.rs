use serde::{Deserialize, Serialize};
use transport_types::enum_::{IndustryBehavior, IndustryType};
use transport_types::unit::CargoAmount;
use transport_types::{CargoType, IndustryID, TileIndex, TownID};

/// A physical industrial facility on the map.
///
/// Follows OpenTTD's industry architecture:
/// - Multi-tile rectangular footprint
/// - Primary extractive production or secondary input conversion
/// - Dynamic production rate adjustments based on transport service ratio
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Industry {
    pub id: IndustryID,
    pub name: String,
    pub industry_type: IndustryType,
    /// Top-left anchor tile coordinate
    pub location: TileIndex,
    /// Dimensions (width, height) in tiles
    pub dimensions: (u16, u16),
    /// Nearest town governing this industry
    pub town_id: Option<TownID>,
    /// Cargo types produced by this industry
    pub produced_cargos: Vec<CargoType>,
    /// Cargo types accepted for processing or consumption
    pub accepted_cargos: Vec<CargoType>,
    /// Base monthly production quota per produced cargo type
    pub production_rate: u16,
    /// Units produced during the last monthly cycle
    pub last_month_produced: u16,
    /// Units successfully transported to stations during the last monthly cycle
    pub last_month_transported: u16,
    /// Internal stockpile of raw materials waiting to be processed
    pub stockpile: Vec<(CargoType, CargoAmount)>,
}

impl Industry {
    pub fn new(
        id: IndustryID,
        name: String,
        industry_type: IndustryType,
        location: TileIndex,
        dimensions: (u16, u16),
        town_id: Option<TownID>,
    ) -> Self {
        let produced_cargos = industry_type.default_produced_cargos();
        let accepted_cargos = industry_type.default_accepted_cargos();
        let production_rate = match industry_type.behavior() {
            IndustryBehavior::PrimaryProducer => 100,
            IndustryBehavior::SecondaryProcessor => 0, // Driven by input stockpile
            IndustryBehavior::Consumer => 0,
        };

        Self {
            id,
            name,
            industry_type,
            location,
            dimensions,
            town_id,
            produced_cargos,
            accepted_cargos,
            production_rate,
            last_month_produced: 0,
            last_month_transported: 0,
            stockpile: Vec::new(),
        }
    }

    /// Returns true if this tile is within the industry's footprint.
    pub fn contains_tile(&self, tile: TileIndex) -> bool {
        tile.x >= self.location.x
            && tile.x < self.location.x.saturating_add(self.dimensions.0)
            && tile.y >= self.location.y
            && tile.y < self.location.y.saturating_add(self.dimensions.1)
    }

    /// Enumerate all map tiles occupied by this industry.
    pub fn tiles(&self) -> Vec<TileIndex> {
        let mut tiles = Vec::with_capacity((self.dimensions.0 as usize) * (self.dimensions.1 as usize));
        for dy in 0..self.dimensions.1 {
            for dx in 0..self.dimensions.0 {
                tiles.push(TileIndex::new(
                    self.location.x.saturating_add(dx),
                    self.location.y.saturating_add(dy),
                ));
            }
        }
        tiles
    }

    /// Returns true if this industry accepts the specified cargo type.
    pub fn accepts_cargo(&self, cargo_type: CargoType) -> bool {
        self.accepted_cargos.contains(&cargo_type)
    }

    /// Deposit delivered cargo into the industry's stockpile.
    pub fn receive_cargo(&mut self, cargo_type: CargoType, amount: CargoAmount) {
        if !self.accepts_cargo(cargo_type) || amount.0 == 0 {
            return;
        }

        if let Some(entry) = self.stockpile.iter_mut().find(|(c, _)| *c == cargo_type) {
            entry.1 .0 = entry.1 .0.saturating_add(amount.0);
        } else {
            self.stockpile.push((cargo_type, amount));
        }
    }

    /// Execute the monthly production and conversion cycle.
    /// Returns the vector of newly produced cargos available for distribution to stations.
    pub fn process_cycle(&mut self) -> Vec<(CargoType, CargoAmount)> {
        let mut generated = Vec::new();

        match self.industry_type.behavior() {
            IndustryBehavior::PrimaryProducer => {
                for &cargo in &self.produced_cargos {
                    let amount = CargoAmount(self.production_rate as u32);
                    generated.push((cargo, amount));
                }
                self.last_month_produced = (self.production_rate as usize * self.produced_cargos.len()) as u16;
            }
            IndustryBehavior::SecondaryProcessor => {
                // Convert stockpiled raw materials into output goods (1:1 conversion ratio)
                let mut total_converted = 0u32;
                for (_, amount) in &mut self.stockpile {
                    if amount.0 > 0 {
                        let converted = amount.0;
                        amount.0 = 0;
                        total_converted = total_converted.saturating_add(converted);
                    }
                }

                if total_converted > 0 {
                    for &cargo in &self.produced_cargos {
                        generated.push((cargo, CargoAmount(total_converted)));
                    }
                }
                self.last_month_produced = total_converted.min(u16::MAX as u32) as u16;
            }
            IndustryBehavior::Consumer => {
                // Consumers simply drain their stockpile for power/city upkeep
                self.stockpile.clear();
                self.last_month_produced = 0;
            }
        }

        generated
    }

    /// Update monthly transport ratio and adjust dynamic production rate.
    pub fn update_production_fluctuation(&mut self, transported: u16) {
        self.last_month_transported = transported;

        if self.industry_type.behavior() != IndustryBehavior::PrimaryProducer {
            return;
        }

        if self.last_month_produced == 0 {
            return;
        }

        let ratio = (self.last_month_transported as f64) / (self.last_month_produced as f64);

        if ratio >= 0.60 {
            // Excellent service: increase production by 10% to 25% (up to 800)
            let increase = ((self.production_rate as u32 * 15) / 100).max(5) as u16;
            self.production_rate = self.production_rate.saturating_add(increase).min(800);
        } else if ratio < 0.40 {
            // Poor or neglected service: decrease production by 10% to 25% (down to 20 floor)
            let decrease = ((self.production_rate as u32 * 15) / 100).max(5) as u16;
            self.production_rate = self.production_rate.saturating_sub(decrease).max(20);
        }
    }
}

/// Bit-packed information stored in `TileExtension.data` for `TileKind::Industry`.
///
/// Bit layout (32 bits):
/// - bits 0..3: `industry_type` (4 bits: 0..15)
/// - bits 4..5: `sub_tile_x` (2 bits: 0..3)
/// - bits 6..7: `sub_tile_y` (2 bits: 0..3)
/// - bits 8..23: `industry_id + 1` (16 bits, 0 = None)
/// - bits 24..31: reserved (8 bits)
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct IndustryTileInfo {
    pub industry_type: IndustryType,
    pub sub_tile_x: u8,
    pub sub_tile_y: u8,
    pub industry_id: Option<IndustryID>,
}

impl IndustryTileInfo {
    pub fn new(
        industry_type: IndustryType,
        sub_tile_x: u8,
        sub_tile_y: u8,
        industry_id: Option<IndustryID>,
    ) -> Self {
        Self {
            industry_type,
            sub_tile_x: sub_tile_x & 0x03,
            sub_tile_y: sub_tile_y & 0x03,
            industry_id,
        }
    }

    pub fn encode(&self) -> u32 {
        let mut data = (self.industry_type.to_u8() as u32) & 0x0F;
        data |= ((self.sub_tile_x as u32) & 0x03) << 4;
        data |= ((self.sub_tile_y as u32) & 0x03) << 6;
        if let Some(id) = self.industry_id {
            let id_num = (id.0 + 1) & 0xFFFF;
            data |= id_num << 8;
        }
        data
    }

    pub fn decode(data: u32) -> Self {
        let type_num = (data & 0x0F) as u8;
        let industry_type = IndustryType::from_u8(type_num).unwrap_or(IndustryType::CoalMine);
        let sub_tile_x = ((data >> 4) & 0x03) as u8;
        let sub_tile_y = ((data >> 6) & 0x03) as u8;
        let id_val = (data >> 8) & 0xFFFF;
        let industry_id = if id_val > 0 {
            Some(IndustryID(id_val - 1))
        } else {
            None
        };

        Self {
            industry_type,
            sub_tile_x,
            sub_tile_y,
            industry_id,
        }
    }
}

//! ID 0 is a real airport and a real vehicle, never a stand-in for "none".

use transport_types::enum_::TileKind;
use transport_types::{Money, TileIndex};
use transport_wasm::WasmGameSession;

#[test]
fn the_first_airport_sells_the_first_aircraft() {
    let mut session = WasmGameSession::new(64, 64, 1);
    let company = session.world().current_company_id;
    let world = session.world_mut();
    world.companies.get_mut(&company).unwrap().money = Money(10_000_000);
    for y in 0..48 {
        for x in 0..48 {
            let tile = world.map.get_mut(TileIndex::new(x, y)).unwrap();
            if !matches!(tile.base.kind, TileKind::Industry | TileKind::Station) {
                tile.base.kind = TileKind::Grass;
                tile.base.height = 1;
            }
        }
    }
    assert!(session.build_airport(0, 0, 0));

    assert_eq!(session.airport_at(0, 0), Some(0));
    assert_eq!(session.airport_at(40, 40), None);
    assert_eq!(session.purchase_aircraft_at(0, 0, 0), Some(0));
    assert_eq!(session.purchase_aircraft_at(40, 40, 0), None);
}

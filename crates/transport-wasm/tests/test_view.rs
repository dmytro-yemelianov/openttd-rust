//! What the browser shows: real sprites, no gaps at any zoom, and a camera
//! that starts on the map.

use std::path::{Path, PathBuf};
use transport_types::TileIndex;
use transport_wasm::{WasmEngine, WasmGameSession};

const CLEAR: u32 = 0xFF14_1E2D;

fn web_sprites() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../web/assets/sprites")
}

fn session_with_sprites() -> WasmGameSession {
    let mut session = WasmGameSession::new(1200, 800, 42);
    for name in WasmEngine::sprite_names() {
        let bytes = std::fs::read(web_sprites().join(&name)).unwrap();
        session.load_sprite(&name, &bytes).unwrap();
    }
    session
}

/// Background pixels showing in the middle half of the screen.
fn holes(session: &mut WasmGameSession) -> usize {
    let pixels = session.render(1.0);
    (200..600)
        .flat_map(|y| (300..900).map(move |x| y * 1200 + x))
        .filter(|&i| pixels[i] == CLEAR)
        .count()
}

#[test]
fn sprites_served_to_the_browser_leave_no_holes_at_any_zoom() {
    for zoom in [1.0, 0.5, 0.7, 1.15, 1.8, 4.0] {
        let mut session = session_with_sprites();
        session.zoom(zoom);
        assert_eq!(holes(&mut session), 0, "zoom {zoom}");
        assert_eq!(session.framebuffer.pixels.len(), 1200 * 800);
    }
}

#[test]
fn an_unknown_or_damaged_sprite_is_refused() {
    let mut session = WasmGameSession::new(64, 64, 42);
    assert!(session.load_sprite("nope.png", &[]).is_err());
    assert!(session.load_sprite("tree.png", b"not a png").is_err());
}

#[test]
fn the_camera_starts_on_the_middle_of_the_map() {
    let session = WasmGameSession::new(1200, 800, 42);
    let middle = TileIndex::new(24, 24);
    let elevation = session.world().map.get(middle).unwrap().base.height;
    let screen = session.camera.world_to_screen(middle, (8, 8), elevation);
    assert_eq!((screen.x, screen.y), (600.0, 400.0));
}

#[test]
fn zooming_keeps_the_point_under_the_cursor_in_place() {
    let mut session = WasmGameSession::new(1200, 800, 42);
    for (x, y) in [(600.0, 400.0), (420.0, 530.0)] {
        for factor in [1.7, 0.6, 1.3] {
            let before = session.screen_to_tile(x, y);
            assert!(before.is_some());
            session.zoom_at(factor, x, y);
            assert_eq!(session.screen_to_tile(x, y), before);
        }
    }
}

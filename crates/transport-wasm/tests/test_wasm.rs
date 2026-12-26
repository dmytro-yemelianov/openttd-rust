use pretty_assertions::assert_eq;
use transport_wasm::{WasmEngine, WasmGameSession};

#[test]
fn test_wasm_game_session_initialization_and_render() {
    let mut session = WasmGameSession::new(320, 240, 42);

    assert_eq!(session.framebuffer.width, 320);
    assert_eq!(session.framebuffer.height, 240);
    assert_eq!(session.framebuffer.pixels.len(), 320 * 240);

    // Initial tick
    session.tick();
    assert_eq!(session.tick_count(), 1);
    assert_eq!(session.world().tick.0, 1);

    // Render frame
    let pixels = session.render(0.5);
    assert_eq!(pixels.len(), 320 * 240);
    assert_eq!(session.pixel_buffer_len(), 320 * 240 * 4);

    // Camera pan, zoom, and resize
    session.pan(10.0, -5.0);
    session.zoom(1.2);
    session.resize(400, 300);
    assert_eq!(session.framebuffer.width, 400);
    assert_eq!(session.framebuffer.height, 300);

    // Export telemetry JSON
    let json = session.telemetry_json();
    assert!(json.contains("latest_telemetry"));
}

#[test]
fn test_wasm_engine_exported_api() {
    let mut engine = WasmEngine::new(320, 240, 42);
    assert_eq!(engine.width(), 320);
    assert_eq!(engine.height(), 240);
    assert_eq!(engine.get_tick(), 0);

    // Advance tick
    engine.tick();
    assert_eq!(engine.get_tick(), 1);

    // Render RGBA pointer
    let ptr = engine.render(0.5);
    assert!(!ptr.is_null());
    assert_eq!(engine.pixel_buffer_len(), 320 * 240 * 4);

    // Camera transforms
    engine.pan(15.0, 25.0);
    engine.zoom(1.1);

    // Telemetry JSON export
    let telem = engine.telemetry_json();
    assert!(telem.contains("latest_telemetry"));

    // Submitting a valid command JSON
    let cmd_json = r#"{"CreateCompany":{"name":"Test WASM Corp","money":100000,"color":12345}}"#;
    let ok = engine.submit_command_json(cmd_json);
    assert!(ok);

    // Industry querying
    let ind_count = engine.get_industry_count();
    assert!(ind_count > 0, "World should contain generated industries");
    let ind_info = engine.get_industry_info_json(0);
    assert!(ind_info.contains("rate"), "Industry JSON must contain rate: {ind_info}");
}

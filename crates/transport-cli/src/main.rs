use std::env;
use std::thread::sleep;
use std::time::Duration;
use transport_cli::app::GameApp;
use transport_dashboard::{export_json, export_prometheus};
use transport_render::RenderBackend;
use transport_scenario::ScenarioDefinition;

fn print_help() {
    println!("openttd-rust CLI Simulation Runner");
    println!("Usage:");
    println!("  transport-cli [OPTIONS]");
    println!();
    println!("Options:");
    println!("  --ticks <N>      Run simulation headlessly for N ticks and display report");
    println!("  --demo           Run live simulation demo (360 ticks with animated screen refresh)");
    println!("  --demo-rail      Run live PBS railway demo (360 ticks with animated ASCII/ANSI train tracking)");
    println!("  --demo-road      Run live road transit demo (360 ticks with animated ASCII/ANSI bus & truck tracking)");
    println!("  --demo-aviation  Run live regional aviation demo (360 ticks with animated airport & aircraft flight)");
    println!("  --infrastructure-maintenance  Charge monthly upkeep for track, roads, stations and airports");
    println!("  --json           Run for 100 ticks and export state as JSON");
    println!("  --prometheus     Run for 100 ticks and export metrics in Prometheus format");
    println!("  --snapshot <P>   Render full isometric graphical viewport to PNG file at path P");
    println!("  --help, -h       Show this help message");
}

fn main() {
    let args: Vec<String> = env::args().collect();

    let mut ticks = 100;
    let mut is_demo = false;
    let mut is_demo_rail = false;
    let mut is_demo_road = false;
    let mut is_demo_aviation = false;
    let mut is_demo_scenic = false;
    let mut infrastructure_maintenance = false;
    let mut export_mode_json = false;
    let mut export_mode_prom = false;
    let mut snapshot_path: Option<String> = None;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print_help();
                return;
            }
            "--demo" => {
                is_demo = true;
                i += 1;
            }
            "--demo-rail" => {
                is_demo_rail = true;
                i += 1;
            }
            "--demo-road" => {
                is_demo_road = true;
                i += 1;
            }
            "--demo-aviation" => {
                is_demo_aviation = true;
                i += 1;
            }
            "--demo-scenic" | "--scenic" => {
                is_demo_scenic = true;
                i += 1;
            }
            "--infrastructure-maintenance" => {
                infrastructure_maintenance = true;
                i += 1;
            }
            "--json" => {
                export_mode_json = true;
                i += 1;
            }
            "--prometheus" => {
                export_mode_prom = true;
                i += 1;
            }
            "--snapshot" => {
                if i + 1 < args.len() {
                    snapshot_path = Some(args[i + 1].clone());
                    i += 2;
                } else {
                    eprintln!("Error: --snapshot requires an output PNG path");
                    return;
                }
            }
            "--ticks" => {
                if i + 1 < args.len() {
                    ticks = args[i + 1].parse().unwrap_or(100);
                    i += 2;
                } else {
                    eprintln!("Error: --ticks requires a positive integer argument");
                    return;
                }
            }
            other => {
                eprintln!("Unknown option: {other}");
                print_help();
                return;
            }
        }
    }

    let mut app = if is_demo_rail {
        GameApp::new_rail_demo()
    } else if is_demo_road {
        GameApp::new_road_demo()
    } else if is_demo_aviation {
        GameApp::new_aviation_demo()
    } else if is_demo_scenic {
        GameApp::new_scenic_showcase()
    } else {
        let scenario = ScenarioDefinition::default();
        GameApp::new(scenario)
    };
    app.world.infrastructure_maintenance = infrastructure_maintenance;

    if export_mode_json {
        app.run_ticks(ticks);
        match export_json(&app.telemetry, &app.ledger) {
            Ok(json_str) => println!("{json_str}"),
            Err(err) => eprintln!("JSON export error: {err}"),
        }
        return;
    }

    if export_mode_prom {
        app.run_ticks(ticks);
        let prom_str = export_prometheus(&app.telemetry, &app.ledger);
        println!("{prom_str}");
        return;
    }

    if let Some(path) = snapshot_path {
        app.run_ticks(ticks);
        let (w, h) = if is_demo_scenic { (2200, 1200) } else { (1200, 800) };
        let mut fb = transport_render::SoftwareFramebuffer::new(w, h);
        let assets_dir = std::path::Path::new("assets/sprites/curated");
        if assets_dir.exists() {
            let loaded = fb.atlas.load_curated_assets(assets_dir).unwrap_or(0);
            println!("Loaded {loaded} OpenGFX curated assets into framebuffer atlas.");
        }
        let mut camera = transport_render::Camera::new(w as f32, h as f32, transport_render::ProjectionMode::Isometric);
        let map_size = app.world.map.size();
        let center_tile = transport_types::TileIndex::new(map_size.width / 2, map_size.height / 2);
        let elev = app.world.map.get(center_tile).map(|t| t.base.height).unwrap_or(0);
        let screen_center = camera.world_to_screen(center_tile, (8, 8), elev);
        camera.offset.x = (w as f32 / 2.0) - screen_center.x;
        camera.offset.y = (h as f32 / 2.0) - screen_center.y;

        let mut scene = transport_render::SceneBuilder::new();
        let interpolator = transport_render::FrameInterpolator::new();
        scene.build(&app.world, &interpolator, &camera, 1.0);
        fb.begin_frame(w, h, transport_render::Color::rgb(20, 28, 40));
        for item in &scene.items {
            fb.draw_sprite(item.pos, item.sprite, item.depth, item.tint);
        }
        let png_bytes = fb.to_png().expect("PNG encoding failed");
        std::fs::write(&path, png_bytes).expect("Failed to write snapshot image");
        println!("Successfully rendered isometric snapshot ({w}x{h}) to: {path}");

        if is_demo_scenic {
            let detail_path = std::path::Path::new(&path)
                .parent()
                .unwrap_or_else(|| std::path::Path::new("."))
                .join("isometric_town_detail.png");
            let (dw, dh) = (1280, 720);
            let mut dfb = transport_render::SoftwareFramebuffer::new(dw, dh);
            if assets_dir.exists() {
                let _ = dfb.atlas.load_curated_assets(assets_dir);
            }
            let mut dcamera = transport_render::Camera::new(dw as f32, dh as f32, transport_render::ProjectionMode::Isometric);
            let focus_tile = transport_types::TileIndex::new(13, 11);
            let focus_elev = app.world.map.get(focus_tile).map(|t| t.base.height).unwrap_or(1);
            let focus_screen = dcamera.world_to_screen(focus_tile, (8, 8), focus_elev);
            dcamera.offset.x = (dw as f32 / 2.0) - focus_screen.x;
            dcamera.offset.y = (dh as f32 / 2.0) - focus_screen.y;

            let mut dscene = transport_render::SceneBuilder::new();
            dscene.build(&app.world, &interpolator, &dcamera, 1.0);
            dfb.begin_frame(dw, dh, transport_render::Color::rgb(20, 28, 40));
            for item in &dscene.items {
                dfb.draw_sprite(item.pos, item.sprite, item.depth, item.tint);
            }
            let dpng = dfb.to_png().expect("PNG encoding failed");
            std::fs::write(&detail_path, dpng).expect("Failed to write detail snapshot");
            println!("Successfully rendered town detail snapshot ({dw}x{dh}) to: {}", detail_path.display());
        }
        return;
    }

    if is_demo || is_demo_rail || is_demo_road || is_demo_aviation || is_demo_scenic {
        println!("\x1b[2J\x1b[H"); // Clear screen
        println!("Starting openttd-rust Live Simulation Demo...");
        // 12 ticks a frame: a bus needs about 37 ticks to cross a tile.
        let count = if ticks != 100 { ticks } else { 360 };
        for frame in 0..count.div_ceil(12) {
            app.run_ticks(12.min(count - frame * 12));
            print!("\x1b[H"); // Move cursor to home
            println!("{}", app.render_screen());
            sleep(Duration::from_millis(50));
        }
        println!("\nDemo finished successfully.");
        return;
    }

    // Default: run ticks and render final frame
    app.run_ticks(ticks);
    println!("{}", app.render_screen());

    // Task 9: per-period financial breakdown -- revenue, running costs,
    // maintenance, construction and net -- one line per accounting period,
    // built directly from `FinancialPeriod`'s own fields and its existing
    // `net_profit` sign convention (the same `+`/(nothing) idiom
    // `render_financial_table` already uses, so this does not introduce a
    // second style). Falls back to the in-progress current month when no
    // month has rolled yet, exactly like `render_financial_table` does.
    let monthly = app.ledger.monthly_history.to_vec();
    let periods: Vec<_> = if monthly.is_empty() {
        vec![app.ledger.current_month_acc]
    } else {
        monthly
    };
    let signed_cost = |v: i64| if v == 0 { "0".to_string() } else { format!("-{v}") };
    for (i, period) in periods.iter().enumerate() {
        let net = period.net_profit();
        let net_sign = if net >= 0 { "+" } else { "" };
        println!(
            "period {}  revenue {}  running {}  maintenance {}  construction {}  net {}{}",
            i + 1,
            period.total_revenue(),
            signed_cost(period.cost_running),
            signed_cost(period.cost_maintenance),
            signed_cost(period.cost_construction),
            net_sign,
            net
        );
    }
}

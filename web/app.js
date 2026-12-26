// openttd-rust Frontend Presentation & WebAssembly Canvas Host
import init, { WasmEngine } from "./pkg/transport_wasm.js";

async function main() {
  const canvas = document.getElementById("gameCanvas");
  const ctx = canvas.getContext("2d", { willReadFrequently: false });
  const statusEl = document.getElementById("engineStatus") || document.querySelector(".header-status");

  let wasmMemory;
  let engine;

  function resizeCanvas() {
    const rect = canvas.parentElement.getBoundingClientRect();
    if (rect.width > 0 && rect.height > 0) {
      const w = Math.floor(rect.width);
      const h = Math.floor(rect.height);
      if (canvas.width !== w || canvas.height !== h) {
        canvas.width = w;
        canvas.height = h;
        if (engine) {
          engine.resize(w, h);
        }
      }
    }
  }
  window.addEventListener("resize", resizeCanvas);
  resizeCanvas();

  // PNG bytes by sprite path, kept because every new engine needs them.
  let sprites = [];

  async function fetchSprites() {
    const results = await Promise.allSettled(
      WasmEngine.sprite_names().map(async (name) => {
        const response = await fetch(`./assets/sprites/${name}`);
        if (!response.ok) throw new Error(`${name}: HTTP ${response.status}`);
        return [name, new Uint8Array(await response.arrayBuffer())];
      })
    );
    for (const r of results) {
      // The engine draws a plain placeholder for a missing sprite.
      if (r.status === "rejected") console.warn("Sprite not loaded:", r.reason);
    }
    return results.filter((r) => r.status === "fulfilled").map((r) => r.value);
  }

  function createEngine(seed) {
    const created = new WasmEngine(canvas.width, canvas.height, seed);
    for (const [name, bytes] of sprites) {
      try {
        created.load_sprite(name, bytes);
      } catch (err) {
        console.warn(`Sprite not decoded: ${name}:`, err);
      }
    }
    return created;
  }

  try {
    const wasmModule = await init();
    wasmMemory = wasmModule.memory;
    sprites = await fetchSprites();
    engine = createEngine(42n);
    if (statusEl) {
      statusEl.innerHTML = `<span style="color: #4ade80; font-weight: 600;">● WASM Core Online</span>`;
    }
    console.log("WasmEngine initialized cleanly with map seed 42");
  } catch (err) {
    console.error("Failed to initialize WASM engine:", err);
    if (statusEl) {
      statusEl.innerHTML = `<span style="color: #ef4444; font-weight: 600;">⚠ Engine Fallback</span>`;
    }
    return;
  }

  let isPlaying = true;
  let isDragging = false;
  let lastMouseX = 0;
  let lastMouseY = 0;

  function renderFrame(alpha = 1.0) {
    if (!engine) return;
    const ptr = engine.render(alpha);
    const len = engine.pixel_buffer_len();
    const w = engine.width();
    const h = engine.height();

    // Zero-copy view into WASM linear memory
    const clampedArray = new Uint8ClampedArray(wasmMemory.buffer, ptr, len);
    const imgData = new ImageData(clampedArray, w, h);
    ctx.putImageData(imgData, 0, 0);
  }

  function updateTelemetry() {
    if (!engine) return;
    try {
      const jsonStr = engine.telemetry_json();
      const telem = JSON.parse(jsonStr);
      const tick = engine.get_tick();
      document.getElementById("tickVal").textContent = tick;

      if (telem.company_ledgers && telem.company_ledgers.length > 0) {
        const ledger = telem.company_ledgers[0];
        const treasury = ledger.balance || 100000;
        document.getElementById("treasuryVal").textContent = `$${treasury.toLocaleString()} / $120,000`;
        document.getElementById("revVal").textContent = `$${(ledger.income || 0).toLocaleString()}`;
        document.getElementById("expVal").textContent = `$${(ledger.operating_cost || 0).toLocaleString()}`;
        const surplus = (ledger.income || 0) - (ledger.operating_cost || 0);
        document.getElementById("surplusVal").textContent = `${surplus >= 0 ? "+" : ""}$${surplus.toLocaleString()}`;
      }

      if (telem.latest_telemetry) {
        const trips = Math.floor(tick / 30);
        document.getElementById("commuteVal").textContent = `${trips} / 100 Trips`;
      }
    } catch (e) {
      // ignore parse errors
    }
  }

  let lastTickTime = performance.now();
  const TICK_INTERVAL_MS = 33.3; // 30 Hz simulation

  function loop(time) {
    if (isPlaying && time - lastTickTime >= TICK_INTERVAL_MS) {
      engine.tick();
      updateTelemetry();
      lastTickTime = time;
    }
    const alpha = Math.min(1.0, (time - lastTickTime) / TICK_INTERVAL_MS);
    renderFrame(alpha);
    requestAnimationFrame(loop);
  }
  requestAnimationFrame(loop);

  let activeTool = "pan"; // "pan" | "railX" | "railY" | "signal" | "train" | "roadX" | "roadY" | "crossroad" | "busStop" | "truckBay" | "bus" | "truck"
  let dragDistance = 0;

  let bridgeStartTile = null;
  let tunnelStartTile = null;

  // Tool buttons configuration
  const toolButtons = {
    toolPan: "pan",
    toolRailX: "railX",
    toolRailY: "railY",
    toolSignal: "signal",
    toolSpawnTrain: "train",
    toolRoadX: "roadX",
    toolRoadY: "roadY",
    toolCrossroad: "crossroad",
    toolBusStop: "busStop",
    toolTruckBay: "truckBay",
    toolSpawnBus: "bus",
    toolSpawnTruck: "truck",
    toolBridgeRail: "bridgeRail",
    toolBridgeRoad: "bridgeRoad",
    toolTunnelRail: "tunnelRail",
    toolTunnelRoad: "tunnelRoad",
    toolAirportSmall: "airportSmall",
    toolAirportCity: "airportCity",
    toolAirportMetro: "airportMetro",
    toolHeliport: "heliport",
    toolSpawnPropeller: "propeller",
    toolSpawnJetliner: "jetliner",
    toolSpawnHelicopter: "helicopter",
  };

  const helpTexts = {
    pan: "Mode: Pan & Inspect. Click and drag to navigate the map.",
    railX: "Mode: Build Track ↗ (X). Click on grass or clear tiles to lay diagonal railway track.",
    railY: "Mode: Build Track ↖ (Y). Click on grass or clear tiles to lay diagonal railway track.",
    signal: "Mode: Place Signal 🚦. Click on railway tracks to place two-way PBS signals.",
    train: "Mode: Spawn Train 🚂. Click on a railway track to deploy a locomotive with passenger coaches.",
    roadX: "Mode: Build Road ↗ (NW-SE). Click on tiles to construct diagonal asphalt road.",
    roadY: "Mode: Build Road ↖ (NE-SW). Click on tiles to construct diagonal asphalt road.",
    crossroad: "Mode: Build Crossroads ┼. Click on tiles to construct a 4-way intersection.",
    busStop: "Mode: Build Bus Stop 🚏. Click on road tiles to build a passenger stop.",
    truckBay: "Mode: Build Truck Bay 📦. Click on road tiles to build a freight loading bay.",
    bus: "Mode: Spawn Bus 🚌. Click on a road tile to deploy a passenger bus.",
    truck: "Mode: Spawn Truck 🚚. Click on a road tile to deploy a freight cargo truck.",
    bridgeRail: "Mode: Build Rail Bridge 🌉. Click start ramp tile, then click end ramp tile across water/valley.",
    bridgeRoad: "Mode: Build Road Bridge 🌉. Click start ramp tile, then click end ramp tile across water/valley.",
    tunnelRail: "Mode: Build Rail Tunnel 🕳️. Click entrance hillside portal, then click exit hillside portal (or double-click to auto-bore).",
    tunnelRoad: "Mode: Build Road Tunnel 🕳️. Click entrance hillside portal, then click exit hillside portal (or double-click to auto-bore).",
    airportSmall: "Mode: Build Small Airfield 🛫 (4x3). Click top-left tile to construct grass runway, taxiway, and terminal.",
    airportCity: "Mode: Build City Airport ✈️ (6x6). Click top-left tile to construct paved runway, twin gates, and passenger terminal.",
    airportMetro: "Mode: Build Metropolitan Airport 🏢 (8x6). Click top-left tile to construct dual runways and heavy international terminal.",
    heliport: "Mode: Build Heliport 🚁 (1x1). Click tile to construct a dedicated VTOL pad.",
    propeller: "Mode: Purchase Small Propeller 🛩️. Click on an airport to spawn a regional aircraft at a gate.",
    jetliner: "Mode: Purchase Jetliner ✈️. Click on City/Metro airport with long runway to spawn a jetliner.",
    helicopter: "Mode: Purchase Helicopter 🚁. Click on any airport or heliport to spawn a VTOL aircraft.",
  };

  const helpEl = document.getElementById("toolHelpText");

  Object.entries(toolButtons).forEach(([id, tool]) => {
    const btn = document.getElementById(id);
    if (!btn) return;
    btn.addEventListener("click", () => {
      activeTool = tool;
      bridgeStartTile = null;
      tunnelStartTile = null;
      document.querySelectorAll(".tool-btn").forEach((b) => b.classList.remove("active"));
      btn.classList.add("active");
      if (helpEl) {
        helpEl.textContent = helpTexts[tool] || "";
      }
    });
  });

  // Mouse pan, zoom and tile interaction bound to WasmEngine
  canvas.addEventListener("mousedown", (e) => {
    isDragging = true;
    dragDistance = 0;
    lastMouseX = e.clientX;
    lastMouseY = e.clientY;
  });

  window.addEventListener("mouseup", () => (isDragging = false));

  window.addEventListener("mousemove", (e) => {
    if (!isDragging || !engine) return;
    const dx = e.clientX - lastMouseX;
    const dy = e.clientY - lastMouseY;
    dragDistance += Math.abs(dx) + Math.abs(dy);

    if (activeTool === "pan" || dragDistance > 5) {
      engine.pan(dx, dy);
    }
    lastMouseX = e.clientX;
    lastMouseY = e.clientY;
  });

  // Handle tile-targeted click actions (rail construction, signals, trains, roads, vehicles)
  canvas.addEventListener("click", (e) => {
    if (!engine || dragDistance > 5) return;
    if (activeTool === "pan") return;

    const rect = canvas.getBoundingClientRect();
    const scaleX = canvas.width / rect.width;
    const scaleY = canvas.height / rect.height;
    const clickX = (e.clientX - rect.left) * scaleX;
    const clickY = (e.clientY - rect.top) * scaleY;

    const packed = engine.screen_to_tile(clickX, clickY);
    if (packed === undefined || packed === null) return;
    const tileX = packed & 0xFFFF;
    const tileY = (packed >> 16) & 0xFFFF;

    let success = false;
    if (activeTool === "railX") {
      success = engine.build_rail(tileX, tileY, 0); // Track::X
    } else if (activeTool === "railY") {
      success = engine.build_rail(tileX, tileY, 1); // Track::Y
    } else if (activeTool === "signal") {
      success = engine.build_signal(tileX, tileY, 3, false); // PathSignal
    } else if (activeTool === "train") {
      success = engine.spawn_train(tileX, tileY);
    } else if (activeTool === "roadX") {
      success = engine.build_road(tileX, tileY, 5); // NW | SE
    } else if (activeTool === "roadY") {
      success = engine.build_road(tileX, tileY, 10); // NE | SW
    } else if (activeTool === "crossroad") {
      success = engine.build_road(tileX, tileY, 15); // ALL
    } else if (activeTool === "busStop") {
      success = engine.build_road_stop(tileX, tileY, 1); // BusStop
    } else if (activeTool === "truckBay") {
      success = engine.build_road_stop(tileX, tileY, 2); // TruckBay
    } else if (activeTool === "bus") {
      success = engine.spawn_bus(tileX, tileY);
    } else if (activeTool === "truck") {
      success = engine.spawn_truck(tileX, tileY);
    } else if (activeTool === "bridgeRail" || activeTool === "bridgeRoad") {
      if (!bridgeStartTile) {
        bridgeStartTile = { x: tileX, y: tileY };
        if (helpEl) {
          helpEl.textContent = `Bridge ramp set at (${tileX}, ${tileY}). Click target ramp tile to complete span.`;
        }
        return;
      } else {
        const mode = activeTool === "bridgeRail" ? 0 : 1;
        success = engine.build_bridge(bridgeStartTile.x, bridgeStartTile.y, tileX, tileY, mode, 1);
        bridgeStartTile = null;
        if (helpEl) {
          helpEl.textContent = helpTexts[activeTool];
        }
      }
    } else if (activeTool === "tunnelRail" || activeTool === "tunnelRoad") {
      if (!tunnelStartTile) {
        tunnelStartTile = { x: tileX, y: tileY };
        if (helpEl) {
          helpEl.textContent = `Tunnel portal set at (${tileX}, ${tileY}). Click opposite portal or click same tile to auto-bore.`;
        }
        return;
      } else {
        const mode = activeTool === "tunnelRail" ? 0 : 1;
        const endX = (tunnelStartTile.x === tileX && tunnelStartTile.y === tileY) ? 0xFFFF : tileX;
        const endY = (tunnelStartTile.x === tileX && tunnelStartTile.y === tileY) ? 0xFFFF : tileY;
        success = engine.build_tunnel(tunnelStartTile.x, tunnelStartTile.y, endX, endY, mode);
        tunnelStartTile = null;
        if (helpEl) {
          helpEl.textContent = helpTexts[activeTool];
        }
      }
    } else if (activeTool === "airportSmall") {
      success = engine.build_airport(tileX, tileY, 0);
    } else if (activeTool === "airportCity") {
      success = engine.build_airport(tileX, tileY, 1);
    } else if (activeTool === "airportMetro") {
      success = engine.build_airport(tileX, tileY, 2);
    } else if (activeTool === "heliport") {
      success = engine.build_airport(tileX, tileY, 3);
    } else if (activeTool === "propeller") {
      const vid = engine.purchase_aircraft_at(tileX, tileY, 0);
      success = vid !== undefined;
    } else if (activeTool === "jetliner") {
      const vid = engine.purchase_aircraft_at(tileX, tileY, 1);
      success = vid !== undefined;
    } else if (activeTool === "helicopter") {
      const vid = engine.purchase_aircraft_at(tileX, tileY, 2);
      success = vid !== undefined;
    }

    if (success) {
      updateTelemetry();
      renderFrame(1.0);
    }
  });

  canvas.addEventListener("wheel", (e) => {
    e.preventDefault();
    if (!engine) return;
    const factor = e.deltaY < 0 ? 1.15 : 0.85;
    const rect = canvas.getBoundingClientRect();
    const x = (e.clientX - rect.left) * (canvas.width / rect.width);
    const y = (e.clientY - rect.top) * (canvas.height / rect.height);
    engine.zoom_at(factor, x, y);
  });

  // Simulation controls
  document.getElementById("btnPlayPause").addEventListener("click", () => {
    isPlaying = !isPlaying;
    document.getElementById("btnPlayPause").textContent = isPlaying ? "Pause" : "Play";
  });

  document.getElementById("btnStep").addEventListener("click", () => {
    if (!engine) return;
    engine.tick();
    updateTelemetry();
    renderFrame(1.0);
  });

  document.getElementById("btnReset").addEventListener("click", () => {
    if (!engine) return;
    engine = createEngine(BigInt(Math.floor(Math.random() * 100000)));
    updateTelemetry();
    renderFrame(1.0);
  });
}

window.addEventListener("DOMContentLoaded", main);

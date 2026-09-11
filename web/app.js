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

  try {
    const wasmModule = await init();
    wasmMemory = wasmModule.memory;
    engine = new WasmEngine(canvas.width, canvas.height, 42n);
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

  let activeTool = "pan"; // "pan" | "railX" | "railY" | "signal" | "train"
  let dragDistance = 0;

  // Tool buttons configuration
  const toolButtons = {
    toolPan: "pan",
    toolRailX: "railX",
    toolRailY: "railY",
    toolSignal: "signal",
    toolSpawnTrain: "train",
  };

  const helpTexts = {
    pan: "Mode: Pan & Inspect. Click and drag to navigate the map.",
    railX: "Mode: Build Track ↗ (X). Click on grass or clear tiles to lay diagonal railway track.",
    railY: "Mode: Build Track ↖ (Y). Click on grass or clear tiles to lay diagonal railway track.",
    signal: "Mode: Place Signal 🚦. Click on railway tracks to place two-way PBS signals.",
    train: "Mode: Spawn Train 🚂. Click on a railway track to deploy a locomotive with passenger coaches.",
  };

  const helpEl = document.getElementById("toolHelpText");

  Object.entries(toolButtons).forEach(([id, tool]) => {
    const btn = document.getElementById(id);
    if (!btn) return;
    btn.addEventListener("click", () => {
      activeTool = tool;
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

  // Handle tile-targeted click actions (rail construction, signals, trains)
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
    engine.zoom(factor);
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
    engine = new WasmEngine(canvas.width, canvas.height, BigInt(Math.floor(Math.random() * 100000)));
    updateTelemetry();
    renderFrame(1.0);
  });
}

window.addEventListener("DOMContentLoaded", main);

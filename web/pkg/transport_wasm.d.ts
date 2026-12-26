/* tslint:disable */
/* eslint-disable */

/**
 * WebAssembly-exported game engine binding for canvas hosts and browser applications.
 */
export class WasmEngine {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Look up airport ID at tile coordinates, or None (0 is a valid ID).
     */
    airport_at(x: number, y: number): number | undefined;
    /**
     * Build a multi-tile airport facility (airport_type: 0=SmallAirfield, 1=CityAirport, 2=MetropolitanAirport, 3=Heliport).
     */
    build_airport(top_left_x: number, top_left_y: number, airport_type_val: number): boolean;
    /**
     * Build an elevated bridge (mode: 0=Rail, 1=Road; bridge_type: 0=Wooden, 1=Steel, 2=Suspension, 3=Tubular).
     */
    build_bridge(start_x: number, start_y: number, end_x: number, end_y: number, mode: number, bridge_type: number): boolean;
    /**
     * Build rail on a tile (0: X, 1: Y, 2: Upper, 3: Lower, 4: Left, 5: Right).
     */
    build_rail(x: number, y: number, track_dir: number): boolean;
    /**
     * Build road network on a tile (1: NW, 2: SW, 4: SE, 8: NE; e.g. 5 for X, 10 for Y, 15 for Crossroads).
     */
    build_road(x: number, y: number, road_bits: number): boolean;
    /**
     * Build a road stop on a tile (1: BusStop, 2: TruckBay).
     */
    build_road_stop(x: number, y: number, stop_type: number): boolean;
    /**
     * Build a signal on a rail tile (3: PathSignal).
     */
    build_signal(x: number, y: number, signal_type: number, one_way: boolean): boolean;
    /**
     * Build a subterranean tunnel (mode: 0=Rail, 1=Road; pass 0xFFFF for end coordinates to auto-scan).
     */
    build_tunnel(start_x: number, start_y: number, end_x: number, end_y: number, mode: number): boolean;
    /**
     * Total count of active industries.
     */
    get_industry_count(): number;
    /**
     * Query industry info at index as JSON.
     */
    get_industry_info_json(index: number): string;
    /**
     * Current tick count.
     */
    get_tick(): number;
    /**
     * Framebuffer height in pixels.
     */
    height(): number;
    /**
     * Replace a placeholder with a sprite from its PNG bytes.
     */
    load_sprite(name: string, bytes: Uint8Array): void;
    /**
     * Construct a new simulation engine instance.
     */
    constructor(width: number, height: number, seed: bigint);
    /**
     * Pan camera by pixel delta.
     */
    pan(dx: number, dy: number): void;
    /**
     * Total byte length of RGBA buffer (width * height * 4).
     */
    pixel_buffer_len(): number;
    /**
     * Pointer to zero-copy linear memory RGBA byte buffer.
     */
    pixel_buffer_ptr(): number;
    /**
     * Purchase an aircraft for an airport (aircraft_type: 0=SmallPropeller, 1=PassengerJetliner, 2=Helicopter).
     * Returns the vehicle ID (0 is a valid one), or None on failure.
     */
    purchase_aircraft(airport_id: number, aircraft_type_val: number): number | undefined;
    /**
     * Purchase an aircraft for an airport at the given tile coordinates.
     */
    purchase_aircraft_at(x: number, y: number, aircraft_type_val: number): number | undefined;
    /**
     * Render frame with sub-tick interpolation alpha and return pointer to RGBA byte array.
     */
    render(alpha: number): number;
    /**
     * Resize canvas viewport and underlying software framebuffer.
     */
    resize(width: number, height: number): void;
    /**
     * Unproject screen coordinate to encoded packed tile `(y << 16) | x`.
     */
    screen_to_tile(sx: number, sy: number): number | undefined;
    /**
     * Spawn a passenger bus at tile coordinates.
     */
    spawn_bus(x: number, y: number): boolean;
    /**
     * Spawn a train consist at the given tile coordinates.
     */
    spawn_train(x: number, y: number): boolean;
    /**
     * Spawn a freight cargo truck at tile coordinates.
     */
    spawn_truck(x: number, y: number): boolean;
    /**
     * Paths of the sprites to pass to `load_sprite`.
     */
    static sprite_names(): string[];
    /**
     * Submit a command JSON payload for authoritative simulation execution.
     */
    submit_command_json(cmd_json: string): boolean;
    /**
     * Export telemetry and ledger metrics as JSON string.
     */
    telemetry_json(): string;
    /**
     * Step simulation tick.
     */
    tick(): void;
    /**
     * Framebuffer width in pixels.
     */
    width(): number;
    /**
     * Zoom camera with relative factor.
     */
    zoom(factor: number): void;
    /**
     * Zoom camera, keeping the point at screen position (x, y) in place.
     */
    zoom_at(factor: number, x: number, y: number): void;
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_wasmengine_free: (a: number, b: number) => void;
    readonly wasmengine_new: (a: number, b: number, c: bigint) => number;
    readonly wasmengine_tick: (a: number) => void;
    readonly wasmengine_get_tick: (a: number) => number;
    readonly wasmengine_render: (a: number, b: number) => number;
    readonly wasmengine_pixel_buffer_ptr: (a: number) => number;
    readonly wasmengine_pixel_buffer_len: (a: number) => number;
    readonly wasmengine_width: (a: number) => number;
    readonly wasmengine_height: (a: number) => number;
    readonly wasmengine_resize: (a: number, b: number, c: number) => void;
    readonly wasmengine_pan: (a: number, b: number, c: number) => void;
    readonly wasmengine_zoom: (a: number, b: number) => void;
    readonly wasmengine_zoom_at: (a: number, b: number, c: number, d: number) => void;
    readonly wasmengine_sprite_names: () => [number, number];
    readonly wasmengine_load_sprite: (a: number, b: number, c: number, d: number, e: number) => [number, number];
    readonly wasmengine_screen_to_tile: (a: number, b: number, c: number) => number;
    readonly wasmengine_telemetry_json: (a: number) => [number, number];
    readonly wasmengine_submit_command_json: (a: number, b: number, c: number) => number;
    readonly wasmengine_build_rail: (a: number, b: number, c: number, d: number) => number;
    readonly wasmengine_build_signal: (a: number, b: number, c: number, d: number, e: number) => number;
    readonly wasmengine_spawn_train: (a: number, b: number, c: number) => number;
    readonly wasmengine_build_road: (a: number, b: number, c: number, d: number) => number;
    readonly wasmengine_build_road_stop: (a: number, b: number, c: number, d: number) => number;
    readonly wasmengine_spawn_bus: (a: number, b: number, c: number) => number;
    readonly wasmengine_spawn_truck: (a: number, b: number, c: number) => number;
    readonly wasmengine_get_industry_count: (a: number) => number;
    readonly wasmengine_get_industry_info_json: (a: number, b: number) => [number, number];
    readonly wasmengine_build_bridge: (a: number, b: number, c: number, d: number, e: number, f: number, g: number) => number;
    readonly wasmengine_build_tunnel: (a: number, b: number, c: number, d: number, e: number, f: number) => number;
    readonly wasmengine_build_airport: (a: number, b: number, c: number, d: number) => number;
    readonly wasmengine_purchase_aircraft: (a: number, b: number, c: number) => number;
    readonly wasmengine_airport_at: (a: number, b: number, c: number) => number;
    readonly wasmengine_purchase_aircraft_at: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __externref_drop_slice: (a: number, b: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;

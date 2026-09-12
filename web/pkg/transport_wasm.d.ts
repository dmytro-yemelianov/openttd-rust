/* tslint:disable */
/* eslint-disable */

/**
 * WebAssembly-exported game engine binding for canvas hosts and browser applications.
 */
export class WasmEngine {
    free(): void;
    [Symbol.dispose](): void;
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
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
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

/* tslint:disable */
/* eslint-disable */
export const memory: WebAssembly.Memory;
export const __wbg_wasmengine_free: (a: number, b: number) => void;
export const wasmengine_new: (a: number, b: number, c: bigint) => number;
export const wasmengine_tick: (a: number) => void;
export const wasmengine_get_tick: (a: number) => number;
export const wasmengine_render: (a: number, b: number) => number;
export const wasmengine_pixel_buffer_ptr: (a: number) => number;
export const wasmengine_pixel_buffer_len: (a: number) => number;
export const wasmengine_width: (a: number) => number;
export const wasmengine_height: (a: number) => number;
export const wasmengine_resize: (a: number, b: number, c: number) => void;
export const wasmengine_pan: (a: number, b: number, c: number) => void;
export const wasmengine_zoom: (a: number, b: number) => void;
export const wasmengine_screen_to_tile: (a: number, b: number, c: number) => number;
export const wasmengine_telemetry_json: (a: number) => [number, number];
export const wasmengine_submit_command_json: (a: number, b: number, c: number) => number;
export const wasmengine_build_rail: (a: number, b: number, c: number, d: number) => number;
export const wasmengine_build_signal: (a: number, b: number, c: number, d: number, e: number) => number;
export const wasmengine_spawn_train: (a: number, b: number, c: number) => number;
export const wasmengine_get_industry_count: (a: number) => number;
export const wasmengine_get_industry_info_json: (a: number, b: number) => [number, number];
export const __wbindgen_externrefs: WebAssembly.Table;
export const __wbindgen_free: (a: number, b: number, c: number) => void;
export const __wbindgen_malloc: (a: number, b: number) => number;
export const __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
export const __wbindgen_start: () => void;

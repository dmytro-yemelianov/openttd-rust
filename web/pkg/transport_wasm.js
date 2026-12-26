/* @ts-self-types="./transport_wasm.d.ts" */

/**
 * WebAssembly-exported game engine binding for canvas hosts and browser applications.
 */
export class WasmEngine {
    __destroy_into_raw() {
        const ptr = this.__wbg_ptr;
        this.__wbg_ptr = 0;
        WasmEngineFinalization.unregister(this);
        return ptr;
    }
    free() {
        const ptr = this.__destroy_into_raw();
        wasm.__wbg_wasmengine_free(ptr, 0);
    }
    /**
     * Look up airport ID at tile coordinates, or None (0 is a valid ID).
     * @param {number} x
     * @param {number} y
     * @returns {number | undefined}
     */
    airport_at(x, y) {
        const ret = wasm.wasmengine_airport_at(this.__wbg_ptr, x, y);
        return ret === Number.MAX_SAFE_INTEGER ? undefined : ret;
    }
    /**
     * Build a multi-tile airport facility (airport_type: 0=SmallAirfield, 1=CityAirport, 2=MetropolitanAirport, 3=Heliport).
     * @param {number} top_left_x
     * @param {number} top_left_y
     * @param {number} airport_type_val
     * @returns {boolean}
     */
    build_airport(top_left_x, top_left_y, airport_type_val) {
        const ret = wasm.wasmengine_build_airport(this.__wbg_ptr, top_left_x, top_left_y, airport_type_val);
        return ret !== 0;
    }
    /**
     * Build an elevated bridge (mode: 0=Rail, 1=Road; bridge_type: 0=Wooden, 1=Steel, 2=Suspension, 3=Tubular).
     * @param {number} start_x
     * @param {number} start_y
     * @param {number} end_x
     * @param {number} end_y
     * @param {number} mode
     * @param {number} bridge_type
     * @returns {boolean}
     */
    build_bridge(start_x, start_y, end_x, end_y, mode, bridge_type) {
        const ret = wasm.wasmengine_build_bridge(this.__wbg_ptr, start_x, start_y, end_x, end_y, mode, bridge_type);
        return ret !== 0;
    }
    /**
     * Build rail on a tile (0: X, 1: Y, 2: Upper, 3: Lower, 4: Left, 5: Right).
     * @param {number} x
     * @param {number} y
     * @param {number} track_dir
     * @returns {boolean}
     */
    build_rail(x, y, track_dir) {
        const ret = wasm.wasmengine_build_rail(this.__wbg_ptr, x, y, track_dir);
        return ret !== 0;
    }
    /**
     * Build road network on a tile (1: NW, 2: SW, 4: SE, 8: NE; e.g. 5 for X, 10 for Y, 15 for Crossroads).
     * @param {number} x
     * @param {number} y
     * @param {number} road_bits
     * @returns {boolean}
     */
    build_road(x, y, road_bits) {
        const ret = wasm.wasmengine_build_road(this.__wbg_ptr, x, y, road_bits);
        return ret !== 0;
    }
    /**
     * Build a road stop on a tile (1: BusStop, 2: TruckBay).
     * @param {number} x
     * @param {number} y
     * @param {number} stop_type
     * @returns {boolean}
     */
    build_road_stop(x, y, stop_type) {
        const ret = wasm.wasmengine_build_road_stop(this.__wbg_ptr, x, y, stop_type);
        return ret !== 0;
    }
    /**
     * Build a signal on a rail tile (3: PathSignal).
     * @param {number} x
     * @param {number} y
     * @param {number} signal_type
     * @param {boolean} one_way
     * @returns {boolean}
     */
    build_signal(x, y, signal_type, one_way) {
        const ret = wasm.wasmengine_build_signal(this.__wbg_ptr, x, y, signal_type, one_way);
        return ret !== 0;
    }
    /**
     * Build a subterranean tunnel (mode: 0=Rail, 1=Road; pass 0xFFFF for end coordinates to auto-scan).
     * @param {number} start_x
     * @param {number} start_y
     * @param {number} end_x
     * @param {number} end_y
     * @param {number} mode
     * @returns {boolean}
     */
    build_tunnel(start_x, start_y, end_x, end_y, mode) {
        const ret = wasm.wasmengine_build_tunnel(this.__wbg_ptr, start_x, start_y, end_x, end_y, mode);
        return ret !== 0;
    }
    /**
     * Total count of active industries.
     * @returns {number}
     */
    get_industry_count() {
        const ret = wasm.wasmengine_get_industry_count(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Query industry info at index as JSON.
     * @param {number} index
     * @returns {string}
     */
    get_industry_info_json(index) {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.wasmengine_get_industry_info_json(this.__wbg_ptr, index);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Current tick count.
     * @returns {number}
     */
    get_tick() {
        const ret = wasm.wasmengine_get_tick(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Framebuffer height in pixels.
     * @returns {number}
     */
    height() {
        const ret = wasm.wasmengine_height(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Replace a placeholder with a sprite from its PNG bytes.
     * @param {string} name
     * @param {Uint8Array} bytes
     */
    load_sprite(name, bytes) {
        const ptr0 = passStringToWasm0(name, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ptr1 = passArray8ToWasm0(bytes, wasm.__wbindgen_malloc);
        const len1 = WASM_VECTOR_LEN;
        const ret = wasm.wasmengine_load_sprite(this.__wbg_ptr, ptr0, len0, ptr1, len1);
        if (ret[1]) {
            throw takeFromExternrefTable0(ret[0]);
        }
    }
    /**
     * Construct a new simulation engine instance.
     * @param {number} width
     * @param {number} height
     * @param {bigint} seed
     */
    constructor(width, height, seed) {
        const ret = wasm.wasmengine_new(width, height, seed);
        this.__wbg_ptr = ret;
        WasmEngineFinalization.register(this, this.__wbg_ptr, this);
        return this;
    }
    /**
     * Pan camera by pixel delta.
     * @param {number} dx
     * @param {number} dy
     */
    pan(dx, dy) {
        wasm.wasmengine_pan(this.__wbg_ptr, dx, dy);
    }
    /**
     * Total byte length of RGBA buffer (width * height * 4).
     * @returns {number}
     */
    pixel_buffer_len() {
        const ret = wasm.wasmengine_pixel_buffer_len(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Pointer to zero-copy linear memory RGBA byte buffer.
     * @returns {number}
     */
    pixel_buffer_ptr() {
        const ret = wasm.wasmengine_pixel_buffer_ptr(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Purchase an aircraft for an airport (aircraft_type: 0=SmallPropeller, 1=PassengerJetliner, 2=Helicopter).
     * Returns the vehicle ID (0 is a valid one), or None on failure.
     * @param {number} airport_id
     * @param {number} aircraft_type_val
     * @returns {number | undefined}
     */
    purchase_aircraft(airport_id, aircraft_type_val) {
        const ret = wasm.wasmengine_purchase_aircraft(this.__wbg_ptr, airport_id, aircraft_type_val);
        return ret === Number.MAX_SAFE_INTEGER ? undefined : ret;
    }
    /**
     * Purchase an aircraft for an airport at the given tile coordinates.
     * @param {number} x
     * @param {number} y
     * @param {number} aircraft_type_val
     * @returns {number | undefined}
     */
    purchase_aircraft_at(x, y, aircraft_type_val) {
        const ret = wasm.wasmengine_purchase_aircraft_at(this.__wbg_ptr, x, y, aircraft_type_val);
        return ret === Number.MAX_SAFE_INTEGER ? undefined : ret;
    }
    /**
     * Render frame with sub-tick interpolation alpha and return pointer to RGBA byte array.
     * @param {number} alpha
     * @returns {number}
     */
    render(alpha) {
        const ret = wasm.wasmengine_render(this.__wbg_ptr, alpha);
        return ret >>> 0;
    }
    /**
     * Resize canvas viewport and underlying software framebuffer.
     * @param {number} width
     * @param {number} height
     */
    resize(width, height) {
        wasm.wasmengine_resize(this.__wbg_ptr, width, height);
    }
    /**
     * Unproject screen coordinate to encoded packed tile `(y << 16) | x`.
     * @param {number} sx
     * @param {number} sy
     * @returns {number | undefined}
     */
    screen_to_tile(sx, sy) {
        const ret = wasm.wasmengine_screen_to_tile(this.__wbg_ptr, sx, sy);
        return ret === Number.MAX_SAFE_INTEGER ? undefined : ret;
    }
    /**
     * Spawn a passenger bus at tile coordinates.
     * @param {number} x
     * @param {number} y
     * @returns {boolean}
     */
    spawn_bus(x, y) {
        const ret = wasm.wasmengine_spawn_bus(this.__wbg_ptr, x, y);
        return ret !== 0;
    }
    /**
     * Spawn a train consist at the given tile coordinates.
     * @param {number} x
     * @param {number} y
     * @returns {boolean}
     */
    spawn_train(x, y) {
        const ret = wasm.wasmengine_spawn_train(this.__wbg_ptr, x, y);
        return ret !== 0;
    }
    /**
     * Spawn a freight cargo truck at tile coordinates.
     * @param {number} x
     * @param {number} y
     * @returns {boolean}
     */
    spawn_truck(x, y) {
        const ret = wasm.wasmengine_spawn_truck(this.__wbg_ptr, x, y);
        return ret !== 0;
    }
    /**
     * Paths of the sprites to pass to `load_sprite`.
     * @returns {string[]}
     */
    static sprite_names() {
        const ret = wasm.wasmengine_sprite_names();
        var v1 = getArrayJsValueFromWasm0(ret[0], ret[1]).slice();
        wasm.__wbindgen_free(ret[0], ret[1] * 4, 4);
        return v1;
    }
    /**
     * Submit a command JSON payload for authoritative simulation execution.
     * @param {string} cmd_json
     * @returns {boolean}
     */
    submit_command_json(cmd_json) {
        const ptr0 = passStringToWasm0(cmd_json, wasm.__wbindgen_malloc, wasm.__wbindgen_realloc);
        const len0 = WASM_VECTOR_LEN;
        const ret = wasm.wasmengine_submit_command_json(this.__wbg_ptr, ptr0, len0);
        return ret !== 0;
    }
    /**
     * Export telemetry and ledger metrics as JSON string.
     * @returns {string}
     */
    telemetry_json() {
        let deferred1_0;
        let deferred1_1;
        try {
            const ret = wasm.wasmengine_telemetry_json(this.__wbg_ptr);
            deferred1_0 = ret[0];
            deferred1_1 = ret[1];
            return getStringFromWasm0(ret[0], ret[1]);
        } finally {
            wasm.__wbindgen_free(deferred1_0, deferred1_1, 1);
        }
    }
    /**
     * Step simulation tick.
     */
    tick() {
        wasm.wasmengine_tick(this.__wbg_ptr);
    }
    /**
     * Framebuffer width in pixels.
     * @returns {number}
     */
    width() {
        const ret = wasm.wasmengine_width(this.__wbg_ptr);
        return ret >>> 0;
    }
    /**
     * Zoom camera with relative factor.
     * @param {number} factor
     */
    zoom(factor) {
        wasm.wasmengine_zoom(this.__wbg_ptr, factor);
    }
    /**
     * Zoom camera, keeping the point at screen position (x, y) in place.
     * @param {number} factor
     * @param {number} x
     * @param {number} y
     */
    zoom_at(factor, x, y) {
        wasm.wasmengine_zoom_at(this.__wbg_ptr, factor, x, y);
    }
}
if (Symbol.dispose) WasmEngine.prototype[Symbol.dispose] = WasmEngine.prototype.free;
function __wbg_get_imports() {
    const import0 = {
        __proto__: null,
        __wbg___wbindgen_throw_bbadd78c1bac3a77: function(arg0, arg1) {
            throw new Error(getStringFromWasm0(arg0, arg1));
        },
        __wbindgen_cast_0000000000000001: function(arg0, arg1) {
            // Cast intrinsic for `Ref(String) -> Externref`.
            const ret = getStringFromWasm0(arg0, arg1);
            return ret;
        },
        __wbindgen_init_externref_table: function() {
            const table = wasm.__wbindgen_externrefs;
            const offset = table.grow(4);
            table.set(0, undefined);
            table.set(offset + 0, undefined);
            table.set(offset + 1, null);
            table.set(offset + 2, true);
            table.set(offset + 3, false);
        },
    };
    return {
        __proto__: null,
        "./transport_wasm_bg.js": import0,
    };
}

const WasmEngineFinalization = (typeof FinalizationRegistry === 'undefined')
    ? { register: () => {}, unregister: () => {} }
    : new FinalizationRegistry(ptr => wasm.__wbg_wasmengine_free(ptr, 1));

function getArrayJsValueFromWasm0(ptr, len) {
    ptr = ptr >>> 0;
    const mem = getDataViewMemory0();
    const result = [];
    for (let i = ptr; i < ptr + 4 * len; i += 4) {
        result.push(wasm.__wbindgen_externrefs.get(mem.getUint32(i, true)));
    }
    wasm.__externref_drop_slice(ptr, len);
    return result;
}

let cachedDataViewMemory0 = null;
function getDataViewMemory0() {
    if (cachedDataViewMemory0 === null || cachedDataViewMemory0.buffer.detached === true || (cachedDataViewMemory0.buffer.detached === undefined && cachedDataViewMemory0.buffer !== wasm.memory.buffer)) {
        cachedDataViewMemory0 = new DataView(wasm.memory.buffer);
    }
    return cachedDataViewMemory0;
}

function getStringFromWasm0(ptr, len) {
    return decodeText(ptr >>> 0, len);
}

let cachedUint8ArrayMemory0 = null;
function getUint8ArrayMemory0() {
    if (cachedUint8ArrayMemory0 === null || cachedUint8ArrayMemory0.byteLength === 0) {
        cachedUint8ArrayMemory0 = new Uint8Array(wasm.memory.buffer);
    }
    return cachedUint8ArrayMemory0;
}

function passArray8ToWasm0(arg, malloc) {
    const ptr = malloc(arg.length * 1, 1) >>> 0;
    getUint8ArrayMemory0().set(arg, ptr / 1);
    WASM_VECTOR_LEN = arg.length;
    return ptr;
}

function passStringToWasm0(arg, malloc, realloc) {
    if (realloc === undefined) {
        const buf = cachedTextEncoder.encode(arg);
        const ptr = malloc(buf.length, 1) >>> 0;
        getUint8ArrayMemory0().subarray(ptr, ptr + buf.length).set(buf);
        WASM_VECTOR_LEN = buf.length;
        return ptr;
    }

    let len = arg.length;
    let ptr = malloc(len, 1) >>> 0;

    const mem = getUint8ArrayMemory0();

    let offset = 0;

    for (; offset < len; offset++) {
        const code = arg.charCodeAt(offset);
        if (code > 0x7F) break;
        mem[ptr + offset] = code;
    }
    if (offset !== len) {
        if (offset !== 0) {
            arg = arg.slice(offset);
        }
        ptr = realloc(ptr, len, len = offset + arg.length * 3, 1) >>> 0;
        const view = getUint8ArrayMemory0().subarray(ptr + offset, ptr + len);
        const ret = cachedTextEncoder.encodeInto(arg, view);

        offset += ret.written;
        ptr = realloc(ptr, len, offset, 1) >>> 0;
    }

    WASM_VECTOR_LEN = offset;
    return ptr;
}

function takeFromExternrefTable0(idx) {
    const value = wasm.__wbindgen_externrefs.get(idx);
    wasm.__externref_table_dealloc(idx);
    return value;
}

let cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true, fatal: true });
cachedTextDecoder.decode();
const MAX_SAFARI_DECODE_BYTES = 2146435072;
let numBytesDecoded = 0;
function decodeText(ptr, len) {
    numBytesDecoded += len;
    if (numBytesDecoded >= MAX_SAFARI_DECODE_BYTES) {
        cachedTextDecoder = new TextDecoder('utf-8', { ignoreBOM: true, fatal: true });
        cachedTextDecoder.decode();
        numBytesDecoded = len;
    }
    return cachedTextDecoder.decode(getUint8ArrayMemory0().subarray(ptr, ptr + len));
}

const cachedTextEncoder = new TextEncoder();

if (!('encodeInto' in cachedTextEncoder)) {
    cachedTextEncoder.encodeInto = function (arg, view) {
        const buf = cachedTextEncoder.encode(arg);
        view.set(buf);
        return {
            read: arg.length,
            written: buf.length
        };
    };
}

let WASM_VECTOR_LEN = 0;

let wasmModule, wasmInstance, wasm;
function __wbg_finalize_init(instance, module) {
    wasmInstance = instance;
    wasm = instance.exports;
    wasmModule = module;
    cachedDataViewMemory0 = null;
    cachedUint8ArrayMemory0 = null;
    wasm.__wbindgen_start();
    return wasm;
}

async function __wbg_load(module, imports) {
    if (typeof Response === 'function' && module instanceof Response) {
        if (typeof WebAssembly.instantiateStreaming === 'function') {
            try {
                return await WebAssembly.instantiateStreaming(module, imports);
            } catch (e) {
                const validResponse = module.ok && expectedResponseType(module.type);

                if (validResponse && module.headers.get('Content-Type') !== 'application/wasm') {
                    console.warn("`WebAssembly.instantiateStreaming` failed because your server does not serve Wasm with `application/wasm` MIME type. Falling back to `WebAssembly.instantiate` which is slower. Original error:\n", e);

                } else { throw e; }
            }
        }

        const bytes = await module.arrayBuffer();
        return await WebAssembly.instantiate(bytes, imports);
    } else {
        const instance = await WebAssembly.instantiate(module, imports);

        if (instance instanceof WebAssembly.Instance) {
            return { instance, module };
        } else {
            return instance;
        }
    }

    function expectedResponseType(type) {
        switch (type) {
            case 'basic': case 'cors': case 'default': return true;
        }
        return false;
    }
}

function initSync(module) {
    if (wasm !== undefined) return wasm;


    if (module !== undefined) {
        if (Object.getPrototypeOf(module) === Object.prototype) {
            ({module} = module)
        } else {
            console.warn('using deprecated parameters for `initSync()`; pass a single object instead')
        }
    }

    const imports = __wbg_get_imports();
    if (!(module instanceof WebAssembly.Module)) {
        module = new WebAssembly.Module(module);
    }
    const instance = new WebAssembly.Instance(module, imports);
    return __wbg_finalize_init(instance, module);
}

async function __wbg_init(module_or_path) {
    if (wasm !== undefined) return wasm;


    if (module_or_path !== undefined) {
        if (Object.getPrototypeOf(module_or_path) === Object.prototype) {
            ({module_or_path} = module_or_path)
        } else {
            console.warn('using deprecated parameters for the initialization function; pass a single object instead')
        }
    }

    if (module_or_path === undefined) {
        module_or_path = new URL('transport_wasm_bg.wasm', import.meta.url);
    }
    const imports = __wbg_get_imports();

    if (typeof module_or_path === 'string' || (typeof Request === 'function' && module_or_path instanceof Request) || (typeof URL === 'function' && module_or_path instanceof URL)) {
        module_or_path = fetch(module_or_path);
    }

    const { instance, module } = await __wbg_load(await module_or_path, imports);

    return __wbg_finalize_init(instance, module);
}

export { initSync, __wbg_init as default };

//! RW engine life cycle (STD-3): device system requests, `RwEngineInit`/`Open`/`Start`/`Stop`/
//! `Close`/`Term`, the subsystem and video-mode queries, the error module, the string and file
//! function tables, and the small engine-module callbacks `RwEngineInit` registers (colour, pipe,
//! chunk group). Ported from the 1.0 US bytes; `docs/re/specs/RW/RwEngine.md` is the reading aid.
//! Every port here is written, not yet verified (phase A verification queue).
//!
//! `G` = `[0xC97B24]`. The static `RwGlobals` image at 0xC979C8 (0x158 bytes = 0x56 dwords) is the
//! engine instance until `RwEngineOpen` allocates the real one (copied from the image, plugin space
//! beyond 0x158 left uninitialised) and is copied back by `RwEngineClose`. `G + 0x10` is the
//! engine's copy of the `RwDevice` (fpSystem at +4), `G + 0x48` the standard functions (29),
//! `G + 0xC4..` the file functions, `G + 0xF0..` the string functions, `G + 0x134` the memory
//! functions, `G + 0x150` the engine status (0 none, 1 initialised, 2 opened, 3 started).

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::view::{Field, View};
use sa_core::{hook, native, orig};

use crate::common::{RW_ENGINE_INSTANCE, RwError, element, module, p8, plugin_data, rw_free, rw_globals};
use crate::views::{RwDevice, RwErrorModule, RwFreeList, RwGlobals, RwPipeGlobals, RwPluginRegistry};

/// The static `RwGlobals` image's size in dwords.
const GLOBALS_DWORDS: usize = 0x56;

sa_core::globals! {
    list ENGINE_GLOBALS;
    /// PIPEMODULE's offset in `RwGlobals` (`_rxPipelineGlobalsOffset`)
    pub static PIPE_GLOBALS_OFFSET @ 0xC9BC60: i32 = 0;
    /// The static `RwGlobals` image
    static STATIC_GLOBALS @ 0xC979C8: [u32; GLOBALS_DWORDS] = [0; GLOBALS_DWORDS];
    /// The engine's `RwPluginRegistry`
    static ENGINE_REGISTRY @ 0x8E2298: [u32; 6] = [0x158, 0x158, 0, 0, 0, 0];
    /// Number of open engine instances
    static NUM_INSTANCES @ 0xC97B20: i32 = 0;
    /// The device's only subsystem
    static SUBSYSTEM_NAME @ 0x8E23B0: [u8; 26] = *b"Only rendering sub system\0";
    /// ERRORMODULE offset in `RwGlobals`
    static ERROR_MODULE_OFFSET @ 0xC9A6F0: i32 = 0;
    /// ERRORMODULE open-instance counter
    static ERROR_OPEN_COUNT @ 0xC9A6F4: i32 = 0;
    /// CHUNKGROUPMODULE offset in `RwGlobals`
    static CHUNK_MODULE_OFFSET @ 0xC9A6F8: i32 = 0;
    /// CHUNKGROUPMODULE open-instance counter
    static CHUNK_OPEN_COUNT @ 0xC9A6FC: i32 = 0;
    /// The chunk-group freelist's in-place `RwFreeList`
    static CHUNK_FREELIST_SPACE @ 0xC9A700: [u32; 9] = [0; 9];
    /// COLORMODULE open-instance counter
    static COLOR_OPEN_COUNT @ 0xC9A728: i32 = 0;
    /// Chunk-group freelist entries per block, blocks preallocated
    static CHUNK_FREELIST_PARAMS @ 0x8E26D8: [u32; 2] = [0x10, 1];
}

fn static_globals() -> RwGlobals {
    RwGlobals::from(STATIC_GLOBALS.ptr().cast::<u8>())
}

fn engine_registry() -> RwPluginRegistry {
    RwPluginRegistry::from(ENGINE_REGISTRY.ptr().cast::<u8>())
}

/// PIPEMODULE's data (`RXPIPELINEGLOBAL`), `G` and the offset read again on every call.
pub fn pipe_globals() -> RwPipeGlobals {
    RwPipeGlobals::from(module(&PIPE_GLOBALS_OFFSET))
}


/// Device system requests.
mod req {
    pub const OPEN: i32 = 0;
    pub const CLOSE: i32 = 1;
    pub const START: i32 = 2;
    pub const STOP: i32 = 3;
    pub const REGISTER: i32 = 4;
    pub const GET_NUM_MODES: i32 = 5;
    pub const USE_MODE: i32 = 7;
    pub const STANDARDS: i32 = 0xB;
    pub const GET_NUM_SUBSYSTEMS: i32 = 0xD;
    pub const GET_SUBSYSTEM_INFO: i32 = 0xE;
    pub const GET_CURRENT_SUBSYSTEM: i32 = 0xF;
    pub const SET_SUBSYSTEM: i32 = 0x10;
    pub const FINALIZE_START: i32 = 0x11;
    pub const INITIATE_STOP: i32 = 0x12;
}

use crate::bindings::free_list_create_prealloc as freelist_create_prealloc;
use crate::bindings::plugin_add as registry_add_plugin;
use crate::bindings::plugin_deinit_object as registry_deinit_object;
use crate::bindings::plugin_init_object as registry_init_object;
use crate::bindings::device_system_request as system_request;
use crate::bindings::free_list_destroy as freelist_destroy;
use crate::bindings::image_set_gamma;
use sa_core::bindings::rw_error_set as error_set;
orig! {
    /// `RwDevice::fpSystem(request, pOut, pInOut, nIn)` (stored pointer)
    fn device_system(f: u32, request: i32, out: GPtr<u8>, inout: GPtr<u8>, n: i32) -> i32 = cdecl dyn => unported;
    /// `G->stringFuncs.rwstrcpy` (+0xF8)
    fn rw_strcpy(dst: GPtr<u8>, src: GPtr<u8>) -> GPtr<u8> = cdecl table 0xC97B24 0xF8 => unported;
    /// `G->memoryFuncs.rwmalloc` (+0x134)
    fn rw_malloc(size: u32, hint: u32) -> GPtr<u8> = cdecl table 0xC97B24 0x134 => unported;
    /// the static image's `rwfree` (`call [0xC97B00]`)
    fn static_rwfree(p: GPtr<u8>) = cdecl cell 0xC97B00 => unported;
    /// `_rwerror(code, a)` (0x8088D0)
    fn rw_error2(code: u32, a: u32) -> u32 = cdecl 0x8088D0 => unported;
    /// `_rwerror(code)` (0x8088D0)
    fn rw_error1(code: u32) -> u32 = cdecl 0x8088D0 => rw_error;
    /// `_rwDeviceGetHandle()` (0x7F9C20, D3D9 driver)
    fn device_get_handle() -> GPtr<u8> = cdecl 0x7F9C20 => unported;
    /// `_rwFreeListSetFlags(flag)` (0x801970)
    fn freelist_set_flags(flag: u32) = cdecl 0x801970 => crate::memory::rw_freelist_set_flags;
    /// `_rwStringOpen()` (0x80A240)
    fn string_open() -> i32 = cdecl 0x80A240 => rw_string_open;
    /// `_rwStringClose()` (0x80A440)
    fn string_close() = cdecl 0x80A440 => rw_string_close;
    /// `_rwMemoryOpen(const RwMemoryFunctions*)` (0x801FD0)
    fn memory_open(funcs: GPtr<u8>) -> u32 = cdecl 0x801FD0 => crate::memory::rw_memory_open;
    /// `_rwMemoryClose()` (0x8020F0)
    fn memory_close() = cdecl 0x8020F0 => crate::memory::rw_memory_close;
    /// `_rwFileSystemOpen()` (0x804140)
    fn file_system_open() -> i32 = cdecl 0x804140 => rw_file_system_open;
    /// `_rwFileSystemClose()` (0x804240)
    fn file_system_close() = cdecl 0x804240 => rw_file_system_close;
    /// `_rwResourcesOpen()` (0x8082E0)
    fn resources_open() -> u32 = cdecl 0x8082E0 => crate::memory::rw_resources_open;
    /// `_rwResourcesClose()` (0x808320)
    fn resources_close() = cdecl 0x808320 => unported;
    /// `_rwPipeAttachDummy()` (0x807C70)
    fn pipe_attach_dummy() -> i32 = cdecl 0x807C70 => rw_pipe_attach_dummy;
    /// `_rwDeviceRegisterPlugin()` (0x7F5F60, `jmp _rwD3D9RasterPluginAttach`)
    fn device_register_plugin() -> i32 = cdecl 0x7F5F60 => rw_device_register_plugin;
    /// `_rwD3D9RasterPluginAttach()` (0x4C9AB0)
    fn d3d9_raster_plugin_attach() -> i32 = cdecl 0x4C9AB0 => unported;
    /// `_rxPipelineOpen()` (0x804FE0)
    fn rx_pipeline_open() -> i32 = cdecl 0x804FE0 => unported;
    /// `_rxPipelineClose()` (0x804F60)
    fn rx_pipeline_close() -> i32 = cdecl 0x804F60 => unported;
}

fn status() -> i32 {
    rw_globals().engine_status().read()
}
fn set_status(s: i32) {
    rw_globals().engine_status().write(s)
}
fn open_device() -> GPtr<u8> {
    rw_globals().open_device().ptr()
}
fn set_globals(p: u32) {
    RW_ENGINE_INSTANCE.set(p)
}
/// `rep movsd` of the 0x56-dword `RwGlobals` image.
fn copy_globals(dst: GPtr<u8>, src: GPtr<u8>) {
    for i in 0..GLOBALS_DWORDS {
        let v = src.cast::<u32>().wrapping_index(i as i32).read();
        dst.cast::<u32>().wrapping_index(i as i32).write(v);
    }
}
/// `RwErrorSet({1, code})` with `code` already returned by `_rwerror`.
fn set_error(code: u32) {
    let mut e = RwError {
        plugin_id: 1,
        error_code: code as i32,
    };
    error_set(GPtr::from_raw(&mut e).cast());
}

// ------------------------------------------------------------------ device requests ----------

/// `_rwDeviceSystemRequest(RwDevice* dev, RwInt32 request, void* pOut, void* pInOut, RwInt32 nIn)`
/// (0x7F2AB0): the device's `fpSystem` first; when it declines (0), the defaults for the subsystem
/// requests (one subsystem "Only rendering sub system", current 0, only index 0 settable,
/// FINALIZESTART/INITIATESTOP succeed); any other declined request sets
/// `{1, _rwerror(E_RW_SYSTEMREQUEST 0x18, request)}` and returns 0.
#[hook(addr = 0x7F2AB0, conv = cdecl, name = "_rwDeviceSystemRequest", expect = "83 EC 08 8B 44 24 18")]
pub fn device_system_request(dev: GPtr<u8>, request: i32, out: GPtr<u8>, inout: GPtr<u8>, n: i32) -> i32 {
    let r = device_system(RwDevice::from(dev).system().read(), request, out, inout, n);
    if r != 0 {
        return r;
    }
    let ok = match request {
        req::GET_NUM_SUBSYSTEMS => {
            out.cast::<i32>().write(1);
            return 1;
        }
        req::GET_SUBSYSTEM_INFO => {
            let ok = (n == 0) as i32;
            if ok != 0 {
                rw_strcpy(out, SUBSYSTEM_NAME.ptr().cast());
            }
            ok
        }
        req::GET_CURRENT_SUBSYSTEM => {
            out.cast::<i32>().write(0);
            return 1;
        }
        req::SET_SUBSYSTEM => (n == 0) as i32,
        req::FINALIZE_START | req::INITIATE_STOP => return 1,
        _ => 0,
    };
    if ok == 0 {
        set_error(rw_error2(0x18, request as u32));
    }
    ok
}

/// `_rwGetNumEngineInstances()` (0x7F2B90): `[0xC97B20]`.
#[hook(addr = 0x7F2B90, conv = cdecl, name = "FUN_007f2b90", expect = "A1 20 7B C9 00")]
pub fn get_num_engine_instances() -> i32 {
    NUM_INSTANCES.get()
}

/// `RwEngineGetNumSubSystems()` (0x7F2C00): request GETNUMSUBSYSTEMS into a local preset to 1
/// (the request's result is ignored).
#[hook(addr = 0x7F2C00, conv = cdecl, name = "RwEngineGetNumSubSystems", expect = "51 8B 0D 24 7B C9 00")]
pub fn engine_get_num_sub_systems() -> i32 {
    let mut n: i32 = 1;
    system_request(open_device(), req::GET_NUM_SUBSYSTEMS, GPtr::from_raw(&mut n).cast(), GPtr::NULL, 0);
    n
}

/// `RwEngineGetSubSystemInfo(RwSubSystemInfo* info, RwInt32 index)` (0x7F2C30): `info`, or NULL
/// when the request fails.
#[hook(addr = 0x7F2C30, conv = cdecl, name = "RwEngineGetSubSystemInfo", expect = "8B 44 24 08 8B 0D 24 7B C9 00")]
pub fn engine_get_sub_system_info(info: GPtr<u8>, index: i32) -> GPtr<u8> {
    if system_request(open_device(), req::GET_SUBSYSTEM_INFO, info, GPtr::NULL, index) != 0 {
        info
    } else {
        GPtr::NULL
    }
}

/// The getters that request into an uninitialised local and return it, or -1 on failure
/// (`RwEngineGetCurrentSubSystem`, `RwEngineGetNumVideoModes`, `RwEngineGetCurrentVideoMode`).
/// The port's local starts at 0 (the original's is stack garbage, only read when a device leaves
/// it unwritten).
fn query_local(request: i32) -> i32 {
    let mut v: i32 = 0;
    if system_request(open_device(), request, GPtr::from_raw(&mut v).cast(), GPtr::NULL, 0) != 0 {
        v
    } else {
        -1
    }
}

/// `RwEngineGetCurrentSubSystem()` (0x7F2C60).
#[hook(addr = 0x7F2C60, conv = cdecl, name = "RwEngineGetCurrentSubSystem", expect = "51 8B 0D 24 7B C9 00")]
pub fn engine_get_current_sub_system() -> i32 {
    query_local(req::GET_CURRENT_SUBSYSTEM)
}

/// `RwEngineSetSubSystem(RwInt32 index)` (0x7F2C90): 1 if the request succeeds, else 0.
#[hook(addr = 0x7F2C90, conv = cdecl, name = "RwEngineSetSubSystem", expect = "8B 44 24 04 8B 0D 24 7B C9 00")]
pub fn engine_set_sub_system(index: i32) -> i32 {
    (system_request(open_device(), req::SET_SUBSYSTEM, GPtr::NULL, GPtr::NULL, index) != 0) as i32
}

/// `RwEngineGetNumVideoModes()` (0x7F2CC0).
#[hook(addr = 0x7F2CC0, conv = cdecl, name = "RwEngineGetNumVideoModes", expect = "51 8B 0D 24 7B C9 00")]
pub fn engine_get_num_video_modes() -> i32 {
    query_local(req::GET_NUM_MODES)
}

/// `RwEngineSetVideoMode(RwInt32 index)` (0x7F2D50): 1 if the request succeeds, else 0.
#[hook(addr = 0x7F2D50, conv = cdecl, name = "RwEngineSetVideoMode", expect = "8B 44 24 04 8B 0D 24 7B C9 00")]
pub fn engine_set_video_mode(index: i32) -> i32 {
    (system_request(open_device(), req::USE_MODE, GPtr::NULL, GPtr::NULL, index) != 0) as i32
}

// ------------------------------------------------------------------ life cycle ---------------

/// `RwEngineStop()` (0x7F2E20): INITIATESTOP, de-initialise the engine plugins, STOP; when STOP
/// succeeds the status goes back to 2 (opened). Returns STOP's result.
#[hook(addr = 0x7F2E20, conv = cdecl, name = "RwEngineStop", expect = "A1 24 7B C9 00 56")]
pub fn engine_stop() -> i32 {
    let dev = open_device();
    system_request(dev, req::INITIATE_STOP, GPtr::NULL, GPtr::NULL, 0);
    registry_deinit_object(engine_registry().ptr(), rw_globals().ptr());
    let r = system_request(dev, req::STOP, GPtr::NULL, GPtr::NULL, 0);
    if r != 0 {
        set_status(2);
    }
    r
}

/// `RwEngineStart()` (0x7F2E70): START, initialise every engine plugin (the module Open
/// callbacks, in registration order; on failure STOP and return 0), `RwImageSetGamma(device
/// gamma)`, FINALIZESTART (result ignored), status 3. No status check on entry. The device pointer
/// is `G + 0x10` read once at entry (ESI), as the original.
#[hook(addr = 0x7F2E70, conv = cdecl, name = "RwEngineStart", expect = "A1 24 7B C9 00 56")]
pub fn engine_start() -> i32 {
    let dev = open_device();
    if system_request(dev, req::START, GPtr::NULL, GPtr::NULL, 0) == 0 {
        return 0;
    }
    if registry_init_object(engine_registry().ptr(), rw_globals().ptr()).is_null() {
        system_request(dev, req::STOP, GPtr::NULL, GPtr::NULL, 0);
        return 0;
    }
    image_set_gamma(rw_globals().open_device().gamma_correction().read());
    system_request(dev, req::FINALIZE_START, GPtr::NULL, GPtr::NULL, 0);
    set_status(3);
    1
}

/// `RwEngineClose()` (0x7F2F00): CLOSE; on success copy the instance back into the static image,
/// make the image the instance again, free the instance through the image's `rwfree`, one engine
/// instance fewer, status 1. Returns CLOSE's result.
#[hook(addr = 0x7F2F00, conv = cdecl, name = "RwEngineClose", expect = "A1 24 7B C9 00 53")]
pub fn engine_close() -> i32 {
    let r = system_request(open_device(), req::CLOSE, GPtr::NULL, GPtr::NULL, 0);
    if r == 0 {
        return 0;
    }
    let inst = rw_globals().ptr();
    set_globals(STATIC_GLOBALS.addr());
    copy_globals(static_globals().ptr(), inst);
    static_rwfree(inst);
    NUM_INSTANCES.set(NUM_INSTANCES.get().wrapping_sub(1));
    set_status(1);
    r
}

/// `RwEngineOpen(RwEngineOpenParams* params)` (0x7F2F70); see the module docs. The instance is
/// allocated with the engine registry's `sizeOfStruct` (hint 0x40000), the static image copied
/// in (plugin space left as allocated), then the device gets REGISTER (result ignored), OPEN with
/// `params` (failure: copy back, free, return 0) and STANDARDS into `G->stdFunc` (29 entries).
#[hook(addr = 0x7F2F70, conv = cdecl, name = "RwEngineOpen", expect = "A1 24 7B C9 00 83 EC 08")]
pub fn engine_open(params: GPtr<u8>) -> i32 {
    if RW_ENGINE_INSTANCE.get() == 0 {
        set_globals(STATIC_GLOBALS.addr());
    }
    if status() != 1 {
        set_error(rw_error1(0x8000_0001));
        return 0;
    }
    if params.is_null() {
        set_error(rw_error1(0x8000_0016));
        return 0;
    }
    let dev = device_get_handle();
    if dev.is_null() {
        return 0;
    }
    let size = engine_registry().size_of_struct().read() as u32;
    let inst = rw_malloc(size, 0x40000);
    set_globals(inst.addr() as u32);
    if inst.is_null() {
        set_globals(STATIC_GLOBALS.addr());
        set_error(rw_error2(0x8000_0013, engine_registry().size_of_struct().read() as u32));
        return 0;
    }
    copy_globals(inst, static_globals().ptr());
    let gl = rw_globals();
    system_request(dev, req::REGISTER, gl.open_device().ptr(), gl.memory_funcs().ptr(), 0);
    if system_request(dev, req::OPEN, GPtr::NULL, params, 0) == 0 {
        set_globals(STATIC_GLOBALS.addr());
        copy_globals(static_globals().ptr(), inst);
        static_rwfree(inst);
        return 0;
    }
    system_request(dev, req::STANDARDS, rw_globals().std_func().ptr(), GPtr::NULL, 0x1D);
    NUM_INSTANCES.set(NUM_INSTANCES.get().wrapping_add(1));
    set_status(2);
    1
}

/// `RwEngineTerm()` (0x7F3130): only with no open engine instance: close resources, the file
/// system and memory, status 0; returns whether it did.
#[hook(addr = 0x7F3130, conv = cdecl, name = "RwEngineTerm", expect = "8B 0D 20 7B C9 00")]
pub fn engine_term() -> i32 {
    let ok = (NUM_INSTANCES.get() == 0) as i32;
    if ok != 0 {
        resources_close();
        file_system_close();
        memory_close();
        set_status(0);
    }
    ok
}

/// The core engine modules `RwEngineInit` registers: (size, id, open, close).
const CORE_MODULES_1: [(i32, u32, u32, u32); 12] = [
    (8, 0x40F, 0x8087D0, 0x808810),      // ERROR
    (0x18, 0x401, 0x7EDE90, 0x7EDE20),   // VECTOR
    (0, 0x40D, 0x80AA40, 0x80AA50),      // COLOR
    (0x18, 0x402, 0x7F16C0, 0x7F1660),   // MATRIX
    (4, 0x403, 0x7EFEF0, 0x7EFF70),      // FRAME
    (4, 0x404, 0x7EC780, 0x7EC7E0),      // STREAM
    (4, 0x405, 0x7EE110, 0x7EE0B0),      // CAMERA
    (0x220, 0x406, 0x802280, 0x8024E0),  // IMAGE
    (0x64, 0x407, 0x7FB370, 0x7FB310),   // RASTER
    (0x34, 0x408, 0x7F3EA0, 0x7F3D00),   // TEXTURE
    (0x60, 0x409, 0x807C40, 0x807C60),   // PIPE
    (4, 0x412, 0x80A780, 0x80A7E0),      // CHUNKGROUP
];
const CORE_MODULES_2: [(i32, u32, u32, u32); 2] = [
    (0x74, 0x40A, 0x7EFE20, 0x7EFDE0),   // IMMEDIATE
    (0x28, 0x40B, 0x807C90, 0x807D80),   // RESOURCES
];

/// `RwEngineInit(const RwMemoryFunctions* memFuncs, RwUInt32 initFlags, RwUInt32 resArenaSize)`
/// (0x7F3170): the static image becomes the instance; `initFlags & 1` (low byte) selects the
/// freelist bypass (`memoryAlloc`/`memoryFree` = 0x7F3490/0x7F34B0, freelist flags 0) or the real
/// freelists (0x801C30/0x801D50, flags 1); the arena size is stored before the status check (a
/// non-zero status returns 0). Then string, memory, file system and resources open (each failure
/// closes the earlier ones in reverse and returns 0), the core modules are registered (every
/// registration runs; their results and `_rwPipeAttachDummy`'s are OR'ed and a negative OR fails
/// with the full cleanup), `_rwDeviceRegisterPlugin`; status 1 and its result.
#[hook(addr = 0x7F3170, conv = cdecl, name = "RwEngineInit", expect = "8A 44 24 08 83 EC 18")]
pub fn engine_init(mem_funcs: GPtr<u8>, init_flags: u32, res_arena_size: u32) -> i32 {
    set_globals(STATIC_GLOBALS.addr());
    if init_flags as u8 & 1 != 0 {
        static_globals().memory_alloc().write(0x7F3490);
        static_globals().memory_free().write(0x7F34B0);
        freelist_set_flags(0);
    } else {
        static_globals().memory_alloc().write(0x801C30);
        static_globals().memory_free().write(0x801D50);
        freelist_set_flags(1);
    }
    rw_globals().res_arena_init_size().write(res_arena_size);
    if status() != 0 {
        return 0;
    }
    if string_open() == 0 {
        return 0;
    }
    if memory_open(mem_funcs) == 0 {
        string_close();
        return 0;
    }
    if file_system_open() == 0 {
        memory_close();
        string_close();
        return 0;
    }
    if resources_open() == 0 {
        file_system_close();
        memory_close();
        string_close();
        return 0;
    }
    let reg = engine_registry().ptr();
    let mut acc: i32 = 0;
    for (size, id, open, close) in CORE_MODULES_1 {
        acc |= registry_add_plugin(reg, size, id, open, close, 0);
    }
    acc |= pipe_attach_dummy();
    for (size, id, open, close) in CORE_MODULES_2 {
        acc |= registry_add_plugin(reg, size, id, open, close, 0);
    }
    let r = if acc >= 0 { device_register_plugin() } else { 0 };
    if r == 0 {
        resources_close();
        file_system_close();
        memory_close();
        string_close();
        return 0;
    }
    set_status(1);
    r
}

/// `_rwDeviceRegisterPlugin()` (0x7F5F60): a `jmp _rwD3D9RasterPluginAttach` (the D3D9 build's
/// device plugin registration). Written by STD-3, unverified.
// Not hooked: a 5-byte `jmp` into .text (sa-hook only takes jmp stubs into .HOODLUM).
#[native(addr = 0x7F5F60, conv = cdecl, name = "_rwDeviceRegisterPlugin")]
pub fn rw_device_register_plugin() -> i32 {
    d3d9_raster_plugin_attach()
}

// ------------------------------------------------------------------ errors -------------------

/// `cb_ERRORMODULE_RwEngine_Open(instance, offset, size)` (0x8087D0): store the module offset,
/// count the instance, no pending error (`{0, E_RW_NOERROR 0x80000000}`); returns `instance`.
#[hook(addr = 0x8087D0, conv = cdecl, name = "cb_ERRORMODULE_RwEngine_Open", expect = "8B 0D F4 A6 C9 00")]
pub fn error_module_open(instance: GPtr<u8>, offset: i32, _size: i32) -> GPtr<u8> {
    let n = ERROR_OPEN_COUNT.get().wrapping_add(1);
    ERROR_MODULE_OFFSET.set(offset);
    ERROR_OPEN_COUNT.set(n);
    RwErrorModule::from(rw_globals().ptr().byte_add(offset as isize)).plugin_id().write(0);
    error_module().error_code().write(0x8000_0000);
    instance
}

/// `cb_ERRORMODULE_RwEngine_Close(instance, offset, size)` (0x808810).
#[hook(addr = 0x808810, conv = cdecl, name = "cb_ERRORMODULE_RwEngine_Close", expect = "A1 F4 A6 C9 00")]
pub fn error_module_close(instance: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    ERROR_OPEN_COUNT.set(ERROR_OPEN_COUNT.get().wrapping_sub(1));
    instance
}

fn error_module() -> RwErrorModule {
    RwErrorModule::from(plugin_data(rw_globals().ptr(), &ERROR_MODULE_OFFSET))
}

/// `RwErrorSet(RwError* err)` (0x808820): only when no error is pending (`{0, 0x80000000}`) the
/// error is stored, its plugin id cleared when the code has bit 31 set (a core error); otherwise the
/// new error is dropped. Returns `err`.
#[hook(addr = 0x808820, conv = cdecl, name = "RwErrorSet", expect = "8B 0D F0 A6 C9 00")]
pub fn rw_error_set(err: GPtr<RwError>) -> GPtr<RwError> {
    let m = error_module();
    if m.plugin_id().read() != 0 || m.error_code().read() != 0x8000_0000 {
        return err;
    }
    let e = err.read();
    let plugin = if e.error_code as u32 & 0x8000_0000 != 0 { 0 } else { e.plugin_id };
    m.plugin_id().write(plugin);
    error_module().error_code().write(err.read().error_code as u32);
    err
}

/// `RwErrorGet(RwError* out)` (0x808880): the pending error into `out`, then none pending.
#[hook(addr = 0x808880, conv = cdecl, name = "RwErrorGet", expect = "8B 0D F0 A6 C9 00")]
pub fn rw_error_get(out: GPtr<RwError>) -> GPtr<RwError> {
    let m = error_module();
    out.cast::<u32>().write(m.plugin_id().read() as u32);
    out.cast::<u32>().wrapping_index(1).write(error_module().error_code().read());
    error_module().plugin_id().write(0);
    error_module().error_code().write(0x8000_0000);
    out
}

/// `_rwerror(RwInt32 code, ...)` (0x8088D0): returns `code` (the release build ignores the
/// format arguments; cdecl, so callers passing more arguments are served by this signature).
#[hook(addr = 0x8088D0, conv = cdecl, name = "_rwerror", expect = "8B 44 24 04 C3")]
pub fn rw_error(code: u32) -> u32 {
    code
}

// ------------------------------------------------------------------ string / file tables -----

/// `_rwStringOpen()` (0x80A240): fills `G->stringFuncs` (+0xF0..+0x130) with the CRT functions:
/// sprintf, vsprintf, strcpy, strncpy, strcat, strncat, strrchr, strchr, strstr, strcmp, strncmp,
/// stricmp, strlen, strupr, strlwr, strtok, sscanf. Returns 1.
#[hook(addr = 0x80A240, conv = cdecl, name = "_rwStringOpen", expect = "A1 24 7B C9 00")]
pub fn rw_string_open() -> i32 {
    const FUNCS: [u32; 17] = [
        0x821BB5, 0x8230B8, 0x826590, 0x821F40, 0x8265A0, 0x826450, 0x80A420, 0x80A400, 0x822650,
        0x8263C0, 0x8214D0, 0x80A350, 0x826330, 0x80A3A0, 0x80A3D0, 0x82244B, 0x8220AD,
    ];
    for (i, f) in FUNCS.iter().enumerate() {
        rw_globals().string_funcs().at(i).write(*f);
    }
    1
}

/// `_rwStringClose()` (0x80A440): empty (a lone `ret`, not hookable).
#[native(addr = 0x80A440, conv = cdecl, name = "_rwStringClose")]
pub fn rw_string_close() {}

/// `_rwFileSystemOpen()` (0x804140): fills `G->fileFuncs` (+0xC4..+0xEC): rwfexist 0x804200 and
/// the CRT fopen, fclose, fread, fwrite, fgets, fputs, feof, fseek, fflush, ftell. Returns 1.
#[hook(addr = 0x804140, conv = cdecl, name = "_rwFileSystemOpen", expect = "A1 24 7B C9 00")]
pub fn rw_file_system_open() -> i32 {
    const FUNCS: [u32; 11] = [
        0x804200, 0x8232D8, 0x82318B, 0x823521, 0x823674, 0x823798, 0x8262B8, 0x8262A2, 0x82374F,
        0x823E86, 0x826261,
    ];
    for (i, f) in FUNCS.iter().enumerate() {
        rw_globals().file_funcs().at(i).write(*f);
    }
    1
}

/// `_rwFileSystemClose()` (0x804240): empty (a lone `ret`, not hookable).
#[native(addr = 0x804240, conv = cdecl, name = "_rwFileSystemClose")]
pub fn rw_file_system_close() {}

// ------------------------------------------------------------------ small core modules -------

/// `_rwPipeAttachDummy()` (0x807C70): returns 1.
#[hook(addr = 0x807C70, conv = cdecl, name = "FUN_00807c70", expect = "B8 01 00 00 00")]
pub fn rw_pipe_attach_dummy() -> i32 {
    1
}

/// `cb_COLORMODULE_RwEngine_Open(instance, offset, size)` (0x80AA40): counts the instance (a
/// size-0 module).
#[hook(addr = 0x80AA40, conv = cdecl, name = "cb_COLORMODULE_RwEngine_Open", expect = "A1 28 A7 C9 00")]
pub fn color_module_open(instance: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    COLOR_OPEN_COUNT.set(COLOR_OPEN_COUNT.get().wrapping_add(1));
    instance
}

/// `cb_COLORMODULE_RwEngine_Close(instance, offset, size)` (0x80AA50).
#[hook(addr = 0x80AA50, conv = cdecl, name = "cb_COLORMODULE_RwEngine_Close", expect = "A1 28 A7 C9 00")]
pub fn color_module_close(instance: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    COLOR_OPEN_COUNT.set(COLOR_OPEN_COUNT.get().wrapping_sub(1));
    instance
}

/// `cb_PIPEMODULE_RwEngine_Open(instance, offset, size)` (0x807C40): stores the module offset;
/// `instance` if `_rxPipelineOpen()` succeeds, else NULL (`neg; sbb; and`).
#[hook(addr = 0x807C40, conv = cdecl, name = "cb_PIPEMODULE_RwEngine_Open", expect = "8B 44 24 08 A3 60 BC C9 00")]
pub fn pipe_module_open(instance: GPtr<u8>, offset: i32, _size: i32) -> GPtr<u8> {
    PIPE_GLOBALS_OFFSET.set(offset);
    if rx_pipeline_open() != 0 { instance } else { GPtr::NULL }
}

/// `cb_PIPEMODULE_RwEngine_Close(instance, offset, size)` (0x807C60): `_rxPipelineClose()`.
#[hook(addr = 0x807C60, conv = cdecl, name = "cb_PIPEMODULE_RwEngine_Close", expect = "E8 FB D2 FF FF")]
pub fn pipe_module_close(instance: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    rx_pipeline_close();
    instance
}

/// The chunk-group module's freelist: `G + [0xC9A6F8]`.
fn chunk_group_freelist() -> Field<u32> {
    Field::at(module(&CHUNK_MODULE_OFFSET))
}

/// `cb_CHUNKGROUPMODULE_RwEngine_Open(instance, offset, size)` (0x80A780): the module holds a
/// freelist of 0x21-byte chunk groups (`[0x8E26D8]` per block, alignment 4, `[0x8E26DC]` blocks,
/// in-place space 0xC9A700, hint 0x40412); NULL if it cannot be created, else the instance is
/// counted and returned.
#[hook(addr = 0x80A780, conv = cdecl, name = "cb_CHUNKGROUPMODULE_RwEngine_Open", expect = "8B 0D DC 26 8E 00")]
pub fn chunk_group_module_open(instance: GPtr<u8>, offset: i32, _size: i32) -> GPtr<u8> {
    let param = |i| element::<Field<u32>>(CHUNK_FREELIST_PARAMS.ptr().cast(), i).read();
    let blocks = param(1);
    let per_block = param(0);
    CHUNK_MODULE_OFFSET.set(offset);
    let fl = freelist_create_prealloc(0x21, per_block, 4, blocks, CHUNK_FREELIST_SPACE.ptr().cast(), 0x40412);
    chunk_group_freelist().write(fl.addr() as u32);
    if chunk_group_freelist().read() == 0 {
        return GPtr::NULL;
    }
    CHUNK_OPEN_COUNT.set(CHUNK_OPEN_COUNT.get().wrapping_add(1));
    instance
}

/// `cb_CHUNKGROUPMODULE_RwEngine_Close(instance, offset, size)` (0x80A7E0): destroys the freelist
/// when there is one, one instance fewer.
#[hook(addr = 0x80A7E0, conv = cdecl, name = "cb_CHUNKGROUPMODULE_RwEngine_Close", expect = "A1 24 7B C9 00 8B 0D F8 A6 C9 00")]
pub fn chunk_group_module_close(instance: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let fl = chunk_group_freelist().read();
    if fl != 0 {
        freelist_destroy(p8(fl));
    }
    CHUNK_OPEN_COUNT.set(CHUNK_OPEN_COUNT.get().wrapping_sub(1));
    instance
}

// ------------------------------------------------------------------ Im2D entry points --------

orig! {
    /// `G->dOpenDevice.fpIm2DRenderPrimitive(type, verts, n)` (+0x30)
    fn im2d_render_primitive_fn(ty: u32, verts: GPtr<u8>, n: i32) -> i32 = cdecl table 0xC97B24 0x30 => unported;
    /// `G->dOpenDevice.fpIm2DRenderIndexedPrimitive(type, verts, nv, indices, ni)` (+0x34)
    fn im2d_render_indexed_primitive_fn(ty: u32, verts: GPtr<u8>, nv: i32, idx: GPtr<u16>, ni: i32) -> i32 = cdecl table 0xC97B24 0x34 => unported;
}

/// `RwIm2DRenderPrimitive(type, verts, numVerts)` (0x734E90, catalogue `FUN_00734e90`): a tail jump
/// through the device's Im2D primitive function (`G + 0x30`). Written by STD-3, unverified.
#[hook(addr = 0x734E90, conv = cdecl, name = "FUN_00734e90", expect = "A1 24 7B C9 00")]
pub fn rw_im2d_render_primitive(ty: u32, verts: GPtr<u8>, n: i32) -> i32 {
    im2d_render_primitive_fn(ty, verts, n)
}

/// `RwIm2DRenderIndexedPrimitive(type, verts, numVerts, indices, numIndices)` (0x734EA0, catalogue
/// `thunk_FUN_00403927`): `nop; jmp` into the protection chunk 0x403927 that loads `G` (`[ror(
/// [0x1560778], [0x698EFA]) ]` = `[0xC97B24]`) and returns to a tail jump through `G + 0x34`. Not
/// hookable (the entry is a `nop` plus a relative `jmp`). Written by STD-3, unverified.
#[native(addr = 0x734EA0, conv = cdecl, name = "thunk_FUN_00403927")]
pub fn rw_im2d_render_indexed_primitive(ty: u32, verts: GPtr<u8>, nv: i32, idx: GPtr<u16>, ni: i32) -> i32 {
    im2d_render_indexed_primitive_fn(ty, verts, nv, idx, ni)
}

/// Every `#[hook]` of this module.
/// `RwOsGetFileInterface()` (0x804130): `&RwEngineInstance->fileFuncs` (`G + 0xC4`).
#[hook(addr = 0x804130, conv = cdecl, name = "RwOsGetFileInterface", expect = "A1 24 7B C9 00 05 C4 00 00 00",
       route = "L2", hazards = "none")]
pub fn rw_os_get_file_interface() -> GPtr<u8> {
    rw_globals().file_funcs().ptr()
}

/// The free-list allocator `RwEngineInit` installs when free lists are off (0x7F3490, cdecl `(RwFreeList*, hint)`):
/// a plain `RwMalloc` of the list's entry size.
#[hook(addr = 0x7F3490, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "8B 4C 24 04 A1 24 7B C9 00",
       unverified = "frontier2-data-1", route = "L2", hazards = "heap-writes")]
pub fn no_free_list_alloc(list: GPtr<u8>, hint: u32) -> GPtr<u8> {
    rw_malloc(RwFreeList::from(list).entry_size().read(), hint)
}

/// Its free (0x7F34B0, cdecl `(RwFreeList*, void*)`): `RwFree`, returning the list.
#[hook(addr = 0x7F34B0, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "8B 44 24 08 8B 0D 24 7B C9 00",
       unverified = "frontier2-data-1", route = "L2", hazards = "heap-writes")]
pub fn no_free_list_free(list: GPtr<u8>, entry: GPtr<u8>) -> GPtr<u8> {
    rw_free(entry);
    list
}

pub const HOOKS: &[HookReg] = &[
    HOOK_NO_FREE_LIST_ALLOC,
    HOOK_NO_FREE_LIST_FREE,
    HOOK_RW_OS_GET_FILE_INTERFACE,
    HOOK_RW_IM2D_RENDER_PRIMITIVE,
    HOOK_DEVICE_SYSTEM_REQUEST,
    HOOK_GET_NUM_ENGINE_INSTANCES,
    HOOK_ENGINE_GET_NUM_SUB_SYSTEMS,
    HOOK_ENGINE_GET_SUB_SYSTEM_INFO,
    HOOK_ENGINE_GET_CURRENT_SUB_SYSTEM,
    HOOK_ENGINE_SET_SUB_SYSTEM,
    HOOK_ENGINE_GET_NUM_VIDEO_MODES,
    HOOK_ENGINE_SET_VIDEO_MODE,
    HOOK_ENGINE_STOP,
    HOOK_ENGINE_START,
    HOOK_ENGINE_CLOSE,
    HOOK_ENGINE_OPEN,
    HOOK_ENGINE_TERM,
    HOOK_ENGINE_INIT,
    HOOK_ERROR_MODULE_OPEN,
    HOOK_ERROR_MODULE_CLOSE,
    HOOK_RW_ERROR_SET,
    HOOK_RW_ERROR_GET,
    HOOK_RW_ERROR,
    HOOK_RW_STRING_OPEN,
    HOOK_RW_FILE_SYSTEM_OPEN,
    HOOK_RW_PIPE_ATTACH_DUMMY,
    HOOK_COLOR_MODULE_OPEN,
    HOOK_COLOR_MODULE_CLOSE,
    HOOK_PIPE_MODULE_OPEN,
    HOOK_PIPE_MODULE_CLOSE,
    HOOK_CHUNK_GROUP_MODULE_OPEN,
    HOOK_CHUNK_GROUP_MODULE_CLOSE,
];

/// Every `#[native]` of this module.
pub const NATIVES: &[sa_core::abi::NativeReg] =
    &[NATIVE_RW_STRING_CLOSE, NATIVE_RW_FILE_SYSTEM_CLOSE, NATIVE_RW_IM2D_RENDER_INDEXED_PRIMITIVE, NATIVE_RW_DEVICE_REGISTER_PLUGIN];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = ENGINE_GLOBALS;

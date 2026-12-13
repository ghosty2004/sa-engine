//! Render callbacks the game reaches only through function pointers: the memory destination of
//! `JPegCompressScreenToBuffer`, the custom pipelines' reinstance / instance and material stream-write
//! callbacks, `CVisibilityPlugins::VehicleVisibilityCB` and the `RwHelper` geometry conversion callbacks.
//! Ported from the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::fpu::x;

use crate::common::{g, rd, wr};
use sa_core::bindings::crt_strncpy;
use sa_rwcore::bindings::{frame_get_ltm, rp_geometry_lock, rp_geometry_unlock, rw_stream_write};
use sa_core::views::RpClump;

orig! {
    /// A pipeline's instance callback `(object, instance data, reinstance)`
    fn call_instance_cb(f: u32, obj: GPtr<u8>, data: GPtr<u8>, reinstance: u32) -> u32 = cdecl dyn => unported;
}

/// The memory destination of `JPegCompressScreenToBuffer`: the caller's buffer pointer, its size and the bytes
/// copied so far.
const MEM_BUFFER: usize = 0xC0_2B78;
const MEM_BUFFER_SIZE: usize = 0xC0_2B7C;
const MEM_PROCESSED: usize = 0xC0_2B80;
/// The libjpeg work buffer shared with the file destination (0xBD0B78) and its size.
const WORK_BUFFER: usize = 0xBD_0B78;
const WORK_SIZE: u32 = 0x3_2000;

/// The caller's buffer at the bytes copied so far.
fn mem_cursor() -> GPtr<u8> {
    GPtr::from_addr(g::<u32>(g::<u32>(MEM_BUFFER).read() as usize).read().wrapping_add(g::<u32>(MEM_PROCESSED).read()) as usize)
}

fn copy_from_work(dst: GPtr<u8>, n: u32) {
    let src = GPtr::<u8>::from_addr(WORK_BUFFER);
    for k in 0..n as isize {
        dst.byte_add(k).write(src.byte_add(k).read());
    }
}

/// The memory destination's `empty_output_buffer(cinfo)` (0x5D0280): the full work buffer is appended to the
/// caller's buffer when it still fits (else dropped), the destination manager (`cinfo` +0x18) reset to the work
/// buffer; TRUE.
#[hook(addr = 0x5D0280, conv = cdecl, name = "FUN_005d0280", expect = "A1 80 2B C0 00 56 8B 35 7C 2B C0 00",
       unverified = "frontier2-game1", route = "L2", hazards = "heap-writes")]
pub fn jpeg_mem_empty_output_buffer(cinfo: GPtr<u8>) -> u8 {
    let done = g::<u32>(MEM_PROCESSED);
    if done.read().wrapping_add(WORK_SIZE) < g::<u32>(MEM_BUFFER_SIZE).read() {
        copy_from_work(mem_cursor(), WORK_SIZE);
        done.write(done.read().wrapping_add(WORK_SIZE));
    }
    let dst = GPtr::<u8>::from_addr(rd::<u32>(cinfo, 0x18) as usize);
    wr::<u32>(dst, 0, WORK_BUFFER as u32);
    wr::<u32>(dst, 4, WORK_SIZE);
    1
}

/// The memory destination's `term_destination(cinfo)` (0x5D02D0): the work buffer's used bytes are appended
/// when they fit, the count then advanced by the whole work-buffer size (as the original does).
#[hook(addr = 0x5D02D0, conv = cdecl, name = "FUN_005d02d0", expect = "8B 44 24 04 8B 48 18 8B 09",
       unverified = "frontier2-game1", route = "L2", hazards = "heap-writes")]
pub fn jpeg_mem_term_destination(cinfo: GPtr<u8>) {
    let n = rd::<u32>(GPtr::from_addr(rd::<u32>(cinfo, 0x18) as usize), 0).wrapping_sub(WORK_BUFFER as u32);
    let done = g::<u32>(MEM_PROCESSED);
    if done.read().wrapping_add(n) < g::<u32>(MEM_BUFFER_SIZE).read() {
        copy_from_work(mem_cursor(), n);
        done.write(done.read().wrapping_add(WORK_SIZE));
    }
}

/// The custom pipelines' instance callback: 1 without the original instance callback `cb`, else `cb(object,
/// instance data (+0x18 of the resource entry), TRUE)` reduced to 1 / 0.
fn custom_pipe_instance(obj: GPtr<u8>, res: GPtr<u8>, cb: u32) -> u32 {
    if cb == 0 {
        return 1;
    }
    u32::from(call_instance_cb(cb, obj, res.byte_add(0x18), 1) != 0)
}

/// `CCustomBuildingDNPipeline::CustomPipeReinstanceCB(object, resEntry, instanceCB)` (0x5D63E0).
#[hook(addr = 0x5D63E0, conv = cdecl, name = "CCustomBuildingDNPipeline::CustomPipeReinstanceCB", expect = "8B 44 24 0C 85 C0 74 19",
       unverified = "frontier2-game1", route = "L2", hazards = "heap-writes")]
pub fn building_dn_reinstance_cb(obj: GPtr<u8>, res: GPtr<u8>, cb: u32) -> u32 {
    custom_pipe_instance(obj, res, cb)
}

/// `CCustomBuildingPipeline::CustomPipeReinstanceCB(object, resEntry, instanceCB)` (0x5D77A0).
#[hook(addr = 0x5D77A0, conv = cdecl, name = "CCustomBuildingPipeline::CustomPipeReinstanceCB", expect = "8B 44 24 0C 85 C0 74 19",
       unverified = "frontier2-game1", route = "L2", hazards = "heap-writes")]
pub fn building_reinstance_cb(obj: GPtr<u8>, res: GPtr<u8>, cb: u32) -> u32 {
    custom_pipe_instance(obj, res, cb)
}

/// `CCustomCarEnvMapPipeline::CustomPipeInstanceCB(object, resEntry, instanceCB)` (0x5D8490).
#[hook(addr = 0x5D8490, conv = cdecl, name = "CCustomCarEnvMapPipeline::CustomPipeInstanceCB", expect = "8B 44 24 0C 85 C0 74 19",
       unverified = "frontier2-game1", route = "L2", hazards = "heap-writes")]
pub fn car_env_map_instance_cb(obj: GPtr<u8>, res: GPtr<u8>, cb: u32) -> u32 {
    custom_pipe_instance(obj, res, cb)
}

/// `CCustomCarEnvMapPipeline::pluginEnvMatStreamWriteCB(stream, len, material, offset, size)` (0x5D8CD0): the
/// material's packed environment data (`material + offset`, null passed on when unset) unpacked into a 0x18-byte
/// record (`CustomEnvMapPipeMaterialData`'s buffer form, 0x5D8C50) and written with `len` bytes. Returns the stream.
#[hook(addr = 0x5D8CD0, conv = cdecl, name = "CCustomCarEnvMapPipeline::pluginEnvMatStreamWriteCB", expect = "8B 44 24 10 8B 4C 24 0C 8B 04 01",
       unverified = "frontier2-game1", route = "L2", hazards = "none", note = "writes a stream")]
pub fn env_mat_stream_write(s: GPtr<u8>, len: u32, material: GPtr<u8>, offset: i32, _size: i32) -> GPtr<u8> {
    let data = rd::<u32>(material, offset as isize);
    let mut rec = [0u32; 6];
    let rp: GPtr<u8> = GPtr::from_raw(rec.as_mut_ptr()).cast();
    sa_rwcore::generated::generated_setters::g_fun_005d8c50_5d8c50(data, rp.addr() as u32);
    rw_stream_write(s, rp, len);
    s
}

/// `CCustomCarEnvMapPipeline::pluginSpecMatStreamWriteCB(stream, len, material, offset, size)` (0x5D8D60): a
/// zeroed 0x1C-byte record {specularity, texture name (0x18)} filled from the material's specular data (plugin
/// offset 0x8D12CC) and written with `len` bytes. Returns the stream.
#[hook(addr = 0x5D8D60, conv = cdecl, name = "CCustomCarEnvMapPipeline::pluginSpecMatStreamWriteCB", expect = "83 EC 1C 8B 44 24 28",
       unverified = "frontier2-game1", route = "L2", hazards = "none", note = "writes a stream")]
pub fn spec_mat_stream_write(s: GPtr<u8>, len: u32, material: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let mut rec = [0u32; 7];
    let rp: GPtr<u8> = GPtr::from_raw(rec.as_mut_ptr()).cast();
    let spec = rd::<u32>(material, crate::rwplugins::SPEC_MAP_OFFSET.get() as isize);
    if spec != 0 {
        let d = GPtr::<u8>::from_addr(spec as usize);
        wr::<u32>(rp, 0, rd::<u32>(d, 0));
        let tex = rd::<u32>(d, 4);
        if tex != 0 {
            crt_strncpy(rp.byte_add(4), GPtr::from_addr(tex as usize + 0x10), 0x18);
        }
    }
    rw_stream_write(s, rp, len);
    s
}

/// `CVisibilityPlugins::VehicleVisibilityCB(clump)` (0x7336F0): 0 when the clump's frame is farther from the
/// camera than the vehicle draw distance (squared, 0xC8803C), else `FrustumSphereCB(clump)`.
#[hook(addr = 0x7336F0, conv = cdecl, name = "CVisibilityPlugins::VehicleVisibilityCB", expect = "56 8B 74 24 08 8B 46 04 50",
       unverified = "frontier2-game1", route = "L2", hazards = "none")]
pub fn vehicle_visibility_cb(clump: GPtr<u8>) -> u32 {
    let rp_clump = RpClump::from(clump);
    let ltm = frame_get_ltm(GPtr::from_addr(rp_clump.object().parent().bits().read() as usize));
    let cam = GPtr::<u8>::from_addr(g::<u32>(CAMERA_POSN).read() as usize);
    let dx = x(rd::<f32>(ltm, 0x30)).fsub_m(rd::<f32>(cam, 0));
    let dy = x(rd::<f32>(ltm, 0x34)).fsub_m(rd::<f32>(cam, 4));
    let dz = x(rd::<f32>(ltm, 0x38)).fsub_m(rd::<f32>(cam, 8));
    let d2 = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
    if !d2.fcom(x(g::<f32>(VEHICLE_DRAW_DIST_SQ).read())).test_any(0x41) {
        return 0;
    }
    crate::visibility_access::frustum_sphere_cb(clump)
}

const CAMERA_POSN: usize = 0xC8_8050;
const VEHICLE_DRAW_DIST_SQ: usize = 0xC8_803C;

/// The geometry flag that marks a tristrip geometry, and the flag of native geometries.
const GEOMETRY_TRISTRIP: u32 = 1;
const GEOMETRY_NATIVE: u32 = 0x100_0000;

/// Sets or clears the tristrip flag of the atomic's geometry (+0x18) under a full lock, unless it is native or
/// already in that form; then clears `*changed` (a byte). Returns the atomic.
fn convert_geometry(atomic: GPtr<u8>, changed: GPtr<u8>, tristrip: bool) -> GPtr<u8> {
    let geom = GPtr::<u8>::from_addr(rd::<u32>(atomic, 0x18) as usize);
    let flags = rd::<u32>(geom, 8);
    if flags & GEOMETRY_NATIVE == 0 && (flags & GEOMETRY_TRISTRIP != 0) != tristrip {
        let locked = rp_geometry_lock(geom, 0xFFF);
        let flags = if tristrip { flags | GEOMETRY_TRISTRIP } else { flags & !GEOMETRY_TRISTRIP };
        wr::<u32>(locked, 8, flags);
        rp_geometry_unlock(locked);
        return atomic;
    }
    changed.write(0);
    atomic
}

/// `RwHelper::atomicConvertGeometryToTL(atomic, changed)` (0x734C60): to triangle lists.
#[hook(addr = 0x734C60, conv = cdecl, name = "RwHelper::atomicConvertGeometryToTL", expect = "53 56 8B 74 24 0C 8B 46 18 8B 58 08 F7 C3",
       unverified = "frontier2-game1", route = "L2", hazards = "heap-writes")]
pub fn atomic_convert_geometry_to_tl(atomic: GPtr<u8>, changed: GPtr<u8>) -> GPtr<u8> {
    convert_geometry(atomic, changed, false)
}

/// `RwHelper::atomicConvertGeometryToTS(atomic, changed)` (0x734CE0): to triangle strips.
#[hook(addr = 0x734CE0, conv = cdecl, name = "RwHelper::atomicConvertGeometryToTS", expect = "53 56 8B 74 24 0C 8B 46 18 8B 58 08 F7 C3",
       unverified = "frontier2-game1", route = "L2", hazards = "heap-writes")]
pub fn atomic_convert_geometry_to_ts(atomic: GPtr<u8>, changed: GPtr<u8>) -> GPtr<u8> {
    convert_geometry(atomic, changed, true)
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_JPEG_MEM_EMPTY_OUTPUT_BUFFER,
    HOOK_JPEG_MEM_TERM_DESTINATION,
    HOOK_BUILDING_DN_REINSTANCE_CB,
    HOOK_BUILDING_REINSTANCE_CB,
    HOOK_CAR_ENV_MAP_INSTANCE_CB,
    HOOK_ENV_MAT_STREAM_WRITE,
    HOOK_SPEC_MAT_STREAM_WRITE,
    HOOK_VEHICLE_VISIBILITY_CB,
    HOOK_ATOMIC_CONVERT_GEOMETRY_TO_TL,
    HOOK_ATOMIC_CONVERT_GEOMETRY_TO_TS,
];

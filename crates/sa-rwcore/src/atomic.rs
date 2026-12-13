//! PORT-RW-1 module `atomic`: `RpAtomic` (see docs/arch/rw-port.md). Ported from the 1.0 US bytes;
//! `docs/re/specs/RW/RpAtomic.md` as a reading aid.

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::view::{Field, View};
use sa_core::views::{RpAtomic, RpGeometry, RpInterpolator, RpMorphTarget, RwMatrix, RwSphere, RwV3d};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{f32_of, plugin_data, rw_memory_alloc, rw_memory_free, sync_callback, x};
use crate::engine::pipe_globals;
use crate::views::RpWorldObjExt;
use crate::worldplugin::ATOMIC_WORLD_OFFSET;
/// `RpAtomic` private flags: the world bounding sphere needs a recompute (rpATOMICPRIVATEWORLDBOUNDDIRTY).
pub(crate) const WORLD_BOUND_DIRTY: u8 = 0x01;
/// `RpInterpolator` flags: the instance / the interpolated bounding sphere need a resync
/// (rpINTERPOLATORDIRTYINSTANCE, rpINTERPOLATORDIRTYSPHERE).
const INTERPOLATOR_DIRTY_INSTANCE: i32 = 0x01;
const INTERPOLATOR_DIRTY_SPHERE: i32 = 0x02;
/// `RwObject` type of an atomic (rpATOMIC).
const RP_ATOMIC: u8 = 1;
/// `RpAtomic` flags (rpATOMICCOLLISIONTEST, rpATOMICRENDER).
const ATOMIC_COLLISION_TEST: u8 = 0x01;
pub(crate) const ATOMIC_RENDER: u8 = 0x04;
/// `RpAtomicSetGeometry` flags: keep the bounding sphere (rpATOMICSAMEBOUNDINGSPHERE).
const SAME_BOUNDING_SPHERE: u32 = 0x01;
/// `RwMatrix` flags: rwMATRIXTYPEORTHONORMAL.
const MATRIX_ORTHONORMAL: u32 = 0x03;

/// `_rpAtomicDefaultFrameSyncCallBack` / `AtomicDefaultRenderCallBack`.
const DEFAULT_SYNC_CB: u32 = 0x749D20;
const DEFAULT_RENDER_CB: u32 = 0x7491C0;

sa_core::globals! {
    list ATOMIC_GLOBALS;
    /// Atomic `RwPluginRegistry`
    pub static ATOMIC_REGISTRY @ 0x8D624C: [u32; 6] = [0x70, 0x70, 0, 0, 0, 0];
    /// Rights-to-render plugin id (read by `cb_RIGHTTORENDER_RpAtomic_StreamRead`)
    pub static RIGHTS_PLUGIN_ID @ 0xC924A8: u32 = 0;
    /// Rights-to-render extra data
    pub static RIGHTS_EXTRA_DATA @ 0xC92480: u32 = 0;
}

pub use crate::bindings::frame_dirty;
pub use crate::bindings::object_release_frame;
pub use crate::bindings::plugin_add as registry_add_plugin;
pub use crate::bindings::plugin_add_stream as registry_add_plugin_stream;
pub use crate::bindings::plugin_deinit_object as registry_deinit_object;
pub use crate::bindings::plugin_init_object as registry_init_object;
pub use crate::bindings::registry_add_always_cb;
pub use crate::bindings::registry_copy_object;
pub use crate::bindings::registry_get_plugin_offset;
pub use crate::bindings::resources_free_res_entry;
pub use crate::bindings::rx_pipeline_execute;
pub use sa_core::bindings::geometry_add_ref;
pub use sa_core::bindings::rw_v3d_transform_point as v3d_transform_point;
pub use crate::bindings::atomic_get_world as get_world_call;
pub use crate::bindings::read_int32 as stream_read_int32;
pub use crate::bindings::rw_sqrt;
pub use crate::bindings::frame_get_ltm;
pub use crate::bindings::object_has_frame_set_frame as object_set_frame;
pub use crate::bindings::rp_atomic_create as create_call;
pub use crate::bindings::rp_atomic_resync_interpolated_sphere as resync_interpolated_sphere_call;
pub use sa_core::bindings::rp_geometry_destroy as geometry_destroy;
pub use crate::bindings::rw_frame_update_objects as frame_update_objects;
orig! {
    /// `_rwPluginRegistryAddPlgnStrmRightsCB` (0x808950)
    pub fn registry_add_rights_cb(reg: GPtr<u8>, id: u32, cb: u32) -> i32 = cdecl 0x808950 => crate::plugin::registry_add_plugin_stream_rights_cb;
}

/// The atomic registry (`0x8D624C`).
pub fn atomic_registry() -> GPtr<u8> {
    ATOMIC_REGISTRY.ptr().cast()
}

/// The atomic freelist of CLUMPMODULE's data.
pub fn atomic_freelist() -> GPtr<u8> {
    crate::clump::module_data().atomic_free_list().read().into()
}

/// The atomic's private flags (`RwObject::privateFlags`).
fn private_flags(a: RpAtomic) -> Field<u8> {
    a.object().object().private_flags()
}

/// The atomic's frame (`RwObject::parent`).
fn frame(a: RpAtomic) -> Field<GPtr<u8>> {
    a.object().object().parent()
}

/// The low byte of the interpolator's flags, as the original tests and sets them.
fn interpolator_flags(a: RpAtomic) -> Field<u8> {
    Field::at(a.interpolator().flags().ptr())
}

/// Copies a sphere's four dwords (centre and radius) as the original moves them.
fn copy_sphere(dst: RwSphere, src: RwSphere) {
    let (d, s) = (sphere_words(dst), sphere_words(src));
    for k in 0..4 {
        d[k].write(s[k].read());
    }
}

/// A sphere's centre and radius as dwords.
fn sphere_words(s: RwSphere) -> [Field<u32>; 4] {
    let c = s.center();
    [c.x().bits(), c.y().bits(), c.z().bits(), s.radius().bits()]
}

/// The start and end morph targets as one dword, as the original copies them.
fn morph_target_pair(i: RpInterpolator) -> Field<u32> {
    Field::at(i.start_morph_target().ptr())
}

/// x, y and z of a vector.
pub(crate) fn coords(v: RwV3d) -> [Field<f32>; 3] {
    [v.x(), v.y(), v.z()]
}

/// Morph target `i` of `geom` (32-bit wrapping index, as the original's address arithmetic).
fn morph_target(geom: RpGeometry, i: i32) -> RpMorphTarget {
    geom.morph_target().get().offset(i as isize)
}

/// `cb_RIGHTTORENDER_RpAtomic_StreamRead` (0x749120): the rights plugin id, and the extra data when the
/// chunk is exactly 8 bytes. Returns stream or NULL.
#[hook(addr = 0x749120, conv = cdecl, name = "cb_RIGHTTORENDER_RpAtomic_StreamRead", expect = "56 8B 74 24 08")]
pub fn rights_stream_read(s: GPtr<u8>, len: i32, _obj: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let r = stream_read_int32(s, GPtr::<u32>::cast::<u8>(RIGHTS_PLUGIN_ID.ptr()), 4);
    if r.is_null() {
        return r;
    }
    if len == 8 {
        let r = stream_read_int32(s, GPtr::<u32>::cast::<u8>(RIGHTS_EXTRA_DATA.ptr()), 4);
        if r.is_null() {
            return r;
        }
    }
    s
}

/// `AtomicDefaultRenderCallBack` (0x7491C0): runs the atomic's pipeline (or the default one).
#[hook(addr = 0x7491C0, conv = cdecl, name = "AtomicDefaultRenderCallBack", expect = "56 8B 74 24 08")]
pub fn default_render_callback(a: GPtr<u8>) -> GPtr<u8> {
    let mut pipe = RpAtomic::from(a).pipeline().read();
    if pipe.is_null() {
        pipe = pipe_globals().current_atomic_pipeline().read();
    }
    if rx_pipeline_execute(pipe, a, 1).is_null() {
        GPtr::NULL
    } else {
        a
    }
}

/// `_rpAtomicResyncInterpolatedSphere` (0x7491F0): the bounding sphere from the interpolated morph
/// targets (x87 order of the original: the x centre adds the register value, y/z their stored f32), else
/// a copy of morph target `start` (or 0 when an index is out of range; negative indices pass the signed
/// test, as in the original). Returns EAX = atomic.
#[hook(addr = 0x7491F0, conv = cdecl, name = "_rpAtomicResyncInterpolatedSphere", expect = "51 8B 44 24 08")]
pub fn resync_interpolated_sphere(a: GPtr<u8>) -> GPtr<u8> {
    let atomic = RpAtomic::from(a);
    let Some(geom) = atomic.geometry().read() else {
        return a;
    };
    let interp = atomic.interpolator();
    let end = interp.end_morph_target().read();
    let start = interp.start_morph_target().read();
    let sphere = atomic.bounding_sphere();
    let mut done = false;
    if start != end {
        let n = geom.num_morph_targets().read();
        let (s, e) = (start as i32, end as i32);
        if s < n && e < n {
            let sp = morph_target(geom, s).bounding_sphere();
            let ep = morph_target(geom, e).bounding_sphere();
            let f = x(interp.position().read()).fmul_m(interp.recip_time().read());
            let r = x(ep.radius().read())
                .fsub_m(sp.radius().read())
                .fmul(f)
                .fadd_m(sp.radius().read());
            sphere.radius().write(f32_of(r));
            let (d, e, s) = (coords(sphere.center()), coords(ep.center()), coords(sp.center()));
            for k in 0..3 {
                d[k].write(f32_of(x(e[k].read()).fsub_m(s[k].read())));
            }
            let c = sphere.center();
            let tx = x(c.x().read()).fmul(f);
            c.x().write(f32_of(tx));
            let ty = f32_of(x(c.y().read()).fmul(f));
            c.y().write(ty);
            let tz = f32_of(x(c.z().read()).fmul(f));
            c.z().write(tz);
            c.x().write(f32_of(x(sp.center().x().read()).fadd(tx)));
            c.y().write(f32_of(x(sp.center().y().read()).fadd_m(ty)));
            c.z().write(f32_of(x(sp.center().z().read()).fadd_m(tz)));
            done = true;
        }
    }
    if !done {
        let n = geom.num_morph_targets().read();
        let (s, e) = (start as i32, end as i32);
        let src = if s < n && e < n {
            morph_target(geom, s)
        } else {
            morph_target(geom, 0)
        };
        copy_sphere(sphere, src.bounding_sphere());
    }
    interp.flags().update(|v| v & !INTERPOLATOR_DIRTY_SPHERE);
    private_flags(atomic).update(|v| v | WORLD_BOUND_DIRTY);
    a
}

/// `(x*x + y*y) + z*z` of a matrix row (loads y, x, z as the original does).
fn row_len2(v: RwV3d) -> X87 {
    let y = x(v.y().read());
    let xx = x(v.x().read());
    let z = x(v.z().read());
    xx.fmul(xx).fadd(y.fmul(y)).fadd(z.fmul(z))
}

/// `RpAtomicGetWorldBoundingSphere` (0x749330): transforms the centre by the LTM; the radius is copied for
/// an orthonormal LTM, else scaled by `_rwSqrt` of the largest squared row length (right row kept in an
/// x87 register, up/at rounded to f32). Returns `&atomic->worldBoundingSphere`.
#[hook(addr = 0x749330, conv = cdecl, name = "RpAtomicGetWorldBoundingSphere", expect = "51 56 57 8B 7C 24 10")]
pub fn get_world_bounding_sphere(a: GPtr<u8>) -> GPtr<u8> {
    let atomic = RpAtomic::from(a);
    let frame = frame(atomic).read();
    if interpolator_flags(atomic).read() & INTERPOLATOR_DIRTY_SPHERE as u8 != 0 {
        resync_interpolated_sphere_call(a);
    }
    let ws = atomic.world_bounding_sphere();
    if frame_dirty(frame) == 0 && private_flags(atomic).read() & WORLD_BOUND_DIRTY == 0 {
        return ws.ptr();
    }
    let ltm = RwMatrix::from(frame_get_ltm(frame));
    v3d_transform_point(ws.ptr(), atomic.bounding_sphere().ptr(), ltm.ptr());
    if ltm.flags().read() & MATRIX_ORTHONORMAL == MATRIX_ORTHONORMAL {
        ws.radius().bits().write(atomic.bounding_sphere().radius().bits().read());
        private_flags(atomic).update(|v| v & !WORLD_BOUND_DIRTY);
        return ws.ptr();
    }
    let r2 = row_len2(ltm.right());
    let u2 = f32_of(row_len2(ltm.up()));
    let a2 = f32_of(row_len2(ltm.forward()));
    let m = if x(u2).fcom(x(a2)).c0() { x(a2) } else { x(u2) };
    let v: u32 = if !r2.fcom(m).c0() {
        f32_of(r2).to_bits()
    } else if x(u2).fcom(x(a2)).c0() {
        a2.to_bits()
    } else {
        u2.to_bits()
    };
    let r = X87::from_f64_exact(rw_sqrt(f32::from_bits(v))).fmul_m(atomic.bounding_sphere().radius().read());
    private_flags(atomic).update(|v| v & !WORLD_BOUND_DIRTY);
    ws.radius().write(f32_of(r));
    ws.ptr()
}

/// `RpAtomicCreate` (0x749C50): no RwError on allocation failure; renderFrame (+0x60) left as is.
#[hook(addr = 0x749C50, conv = cdecl, name = "RpAtomicCreate", expect = "A1 24 7B C9 00")]
pub fn create() -> GPtr<u8> {
    let a = rw_memory_alloc(atomic_freelist(), 0x30014);
    if a.is_null() {
        return a;
    }
    let atomic = RpAtomic::from(a);
    let object = atomic.object();
    object.object().kind().write(RP_ATOMIC);
    object.object().sub_type().write(0);
    object.object().parent().clear();
    sync_callback(object).write(DEFAULT_SYNC_CB);
    atomic.rep_entry().clear();
    object.object().flags().write(ATOMIC_COLLISION_TEST | ATOMIC_RENDER);
    private_flags(atomic).write(WORLD_BOUND_DIRTY);
    object_set_frame(a, GPtr::NULL);
    let pf = private_flags(atomic).read() | WORLD_BOUND_DIRTY;
    atomic.geometry().clear();
    private_flags(atomic).write(pf);
    let (bs, ws) = (atomic.bounding_sphere(), atomic.world_bounding_sphere());
    let (bc, wc) = (bs.center(), ws.center());
    for f in [bs.radius(), bc.x(), bc.y(), bc.z(), ws.radius(), wc.x(), wc.y(), wc.z()] {
        f.write(0.0);
    }
    atomic.render_callback().write(DEFAULT_RENDER_CB);
    let interp = atomic.interpolator();
    interp.time().write(1.0);
    interp.recip_time().write(1.0);
    interp.start_morph_target().write(0);
    interp.end_morph_target().write(0);
    interp.position().write(0.0);
    interp.flags().write(INTERPOLATOR_DIRTY_INSTANCE | INTERPOLATOR_DIRTY_SPHERE);
    atomic.in_clump_link().prev().clear();
    atomic.in_clump_link().next().clear();
    atomic.clump().clear();
    atomic.pipeline().clear();
    let list = atomic.ll_world_sectors_in_atomic().link();
    list.next().set(list);
    list.prev().set(list);
    registry_init_object(atomic_registry(), a);
    a
}

/// `_rpAtomicDefaultFrameSyncCallBack` (0x749D20, uncatalogued name): resync the interpolated sphere when
/// dirty, mark the world sphere dirty; returns atomic.
#[hook(addr = 0x749D20, conv = cdecl, name = "FUN_00749d20", expect = "56 8B 74 24 08")]
pub fn default_frame_sync_callback(a: GPtr<u8>) -> GPtr<u8> {
    let atomic = RpAtomic::from(a);
    if interpolator_flags(atomic).read() & INTERPOLATOR_DIRTY_SPHERE as u8 != 0 {
        resync_interpolated_sphere_call(a);
    }
    private_flags(atomic).update(|v| v | WORLD_BOUND_DIRTY);
    a
}

/// The geometry switch shared by `RpAtomicSetGeometry` and its inlined copies (without the flags test):
/// AddRef new, destroy old, store, copy morph target 0's sphere.
fn swap_geometry(a: RpAtomic, geom: GPtr<u8>) {
    if !geom.is_null() {
        geometry_add_ref(geom);
    }
    if let Some(old) = a.geometry().read() {
        geometry_destroy(old.ptr());
    }
    a.geometry().set_raw(geom);
}

fn copy_geometry_sphere_and_update(a: RpAtomic, geom: GPtr<u8>) {
    if !geom.is_null() {
        copy_sphere(a.bounding_sphere(), RpGeometry::from(geom).morph_target().get().bounding_sphere());
    }
    let frame = frame(a).read();
    if !frame.is_null() && !get_world_call(a.ptr()).is_null() {
        frame_update_objects(frame);
    }
}

/// Inline `RpAtomicSetGeometry(a, geom, 0)` as RpAtomicClone / the clump readers expand it.
pub fn set_geometry_inline(a: GPtr<u8>, geom: GPtr<u8>) {
    let atomic = RpAtomic::from(a);
    if geom == atomic.geometry().get().ptr() {
        return;
    }
    swap_geometry(atomic, geom);
    copy_geometry_sphere_and_update(atomic, geom);
}

/// `RpAtomicSetGeometry` (0x749D40): no work for the same geometry; AddRef before the old one is
/// destroyed; the frame update only when the atomic is in a world.
#[hook(addr = 0x749D40, conv = cdecl, name = "RpAtomicSetGeometry", expect = "56 8B 74 24 08")]
pub fn set_geometry(a: GPtr<u8>, geom: GPtr<u8>, flags: u32) -> GPtr<u8> {
    let atomic = RpAtomic::from(a);
    if geom == atomic.geometry().get().ptr() {
        return a;
    }
    swap_geometry(atomic, geom);
    if flags & SAME_BOUNDING_SPHERE != 0 {
        return a;
    }
    copy_geometry_sphere_and_update(atomic, geom);
    a
}

/// The body of `RpAtomicDestroy` (also inlined by `RpClumpDestroy`); the free's result.
pub fn destroy_body(a: GPtr<u8>) -> GPtr<u8> {
    let atomic = RpAtomic::from(a);
    registry_deinit_object(atomic_registry(), a);
    let rep = atomic.rep_entry().read();
    if !rep.is_null() {
        resources_free_res_entry(rep);
    }
    if let Some(geom) = atomic.geometry().read() {
        geometry_destroy(geom.ptr());
        let frame = frame(atomic).read();
        atomic.geometry().clear();
        if !frame.is_null() && !get_world_call(a).is_null() {
            frame_update_objects(frame);
        }
    }
    object_release_frame(a);
    rw_memory_free(atomic_freelist(), a)
}

/// `RpAtomicDestroy` (0x749DC0): plugin destructors first; not removed from its clump. Returns 1.
#[hook(addr = 0x749DC0, conv = cdecl, name = "RpAtomicDestroy", expect = "56 8B 74 24 08")]
pub fn destroy(a: GPtr<u8>) -> u32 {
    destroy_body(a);
    1
}

/// `_rpAtomicDestructor(atomic, data)` (0x7496A0): the `RwFreeListForAllUsed` callback the clump module's close
/// runs over the atomics still allocated: the body of `RpAtomicDestroy`; returns the free's result.
#[hook(addr = 0x7496A0, conv = cdecl, name = "_rpAtomicDestructor", expect = "56 8B 74 24 08 57 56 68 4C 62 8D 00",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn destructor(a: GPtr<u8>, _data: u32) -> GPtr<u8> {
    destroy_body(a)
}

/// `FUN_0074bcc0(atomic)` (0x74BCC0): the body of `RpAtomicDestroy`, returning the atomic.
#[hook(addr = 0x74BCC0, conv = cdecl, name = "FUN_0074bcc0", expect = "56 8B 74 24 08 57 56 68 4C 62 8D 00",
       unverified = "frontier2-rw1", route = "L2", hazards = "heap-writes")]
pub fn destroy_returning_atomic(a: GPtr<u8>) -> GPtr<u8> {
    destroy_body(a);
    a
}

/// `RpAtomicClone` (0x749E60): header bytes, inline SetGeometry, then the source's bounding sphere,
/// render callback, pipeline and interpolator; plugin copy. Not copied: world sphere, clump, repEntry.
#[hook(addr = 0x749E60, conv = cdecl, name = "RpAtomicClone", expect = "53 E8 EA FD FF FF")]
pub fn clone(src: GPtr<u8>) -> GPtr<u8> {
    let c = create_call();
    if c.is_null() {
        return c;
    }
    let (clone, source) = (RpAtomic::from(c), RpAtomic::from(src));
    let (co, so) = (clone.object().object(), source.object().object());
    co.kind().write(so.kind().read());
    co.sub_type().write(so.sub_type().read());
    co.flags().write(so.flags().read());
    co.private_flags().write(so.private_flags().read());
    co.parent().clear();
    co.flags().write(so.flags().read());
    object_set_frame(c, GPtr::NULL);
    private_flags(clone).update(|v| v | WORLD_BOUND_DIRTY);
    set_geometry_inline(c, source.geometry().get().ptr());
    copy_sphere(clone.bounding_sphere(), source.bounding_sphere());
    clone.render_callback().write(source.render_callback().read());
    clone.pipeline().write(source.pipeline().read());
    let (ci, si) = (clone.interpolator(), source.interpolator());
    ci.flags().write(si.flags().read());
    morph_target_pair(ci).write(morph_target_pair(si).read());
    ci.time().bits().write(si.time().bits().read());
    ci.recip_time().bits().write(si.recip_time().bits().read());
    ci.position().bits().write(si.position().bits().read());
    registry_copy_object(atomic_registry(), c, src);
    c
}

/// `RpAtomicRegisterPlugin` (0x74BDA0).
#[hook(addr = 0x74BDA0, conv = cdecl, name = "RpAtomicRegisterPlugin", expect = "8B 44 24 14 8B 4C 24 10")]
pub fn register_plugin(size: i32, id: u32, ctor: u32, dtor: u32, copy: u32) -> i32 {
    registry_add_plugin(atomic_registry(), size, id, ctor, dtor, copy)
}

/// `RpAtomicRegisterPluginStream` (0x74BE00).
#[hook(addr = 0x74BE00, conv = cdecl, name = "RpAtomicRegisterPluginStream", expect = "8B 44 24 10 8B 4C 24 0C")]
pub fn register_plugin_stream(id: u32, read: u32, write: u32, get_size: u32) -> i32 {
    registry_add_plugin_stream(atomic_registry(), id, read, write, get_size)
}

/// `RpAtomicSetStreamAlwaysCallBack` (0x74BE30).
#[hook(addr = 0x74BE30, conv = cdecl, name = "RpAtomicSetStreamAlwaysCallBack", expect = "8B 44 24 08 8B 4C 24 04")]
pub fn set_stream_always_callback(id: u32, cb: u32) -> i32 {
    registry_add_always_cb(atomic_registry(), id, cb)
}

/// `RpAtomicSetStreamRightsCallBack` (0x74BE50).
#[hook(addr = 0x74BE50, conv = cdecl, name = "RpAtomicSetStreamRightsCallBack", expect = "8B 44 24 08 8B 4C 24 04")]
pub fn set_stream_rights_callback(id: u32, cb: u32) -> i32 {
    registry_add_rights_cb(atomic_registry(), id, cb)
}

/// `RpAtomicGetPluginOffset` (0x74BEC0).
#[hook(addr = 0x74BEC0, conv = cdecl, name = "RpAtomicGetPluginOffset", expect = "8B 44 24 04 50")]
pub fn get_plugin_offset(id: u32) -> i32 {
    registry_get_plugin_offset(atomic_registry(), id)
}

/// `RpAtomicSetFrame` (0x74BF20): attach, mark the world sphere dirty; returns atomic.
#[hook(addr = 0x74BF20, conv = cdecl, name = "RpAtomicSetFrame", expect = "8B 44 24 08 56")]
pub fn set_frame(a: GPtr<u8>, frame: GPtr<u8>) -> GPtr<u8> {
    object_set_frame(a, frame);
    private_flags(RpAtomic::from(a)).update(|v| v | WORLD_BOUND_DIRTY);
    a
}

/// `RpAtomicGetWorld` (0x751050): `*(atomic + [0xC925A8])`.
#[hook(addr = 0x751050, conv = cdecl, name = "RpAtomicGetWorld", expect = "8B 44 24 04 8B 0D A8 25 C9 00")]
pub fn get_world(a: GPtr<u8>) -> GPtr<u8> {
    RpWorldObjExt::from(plugin_data(a, &ATOMIC_WORLD_OFFSET)).world().read().into()
}

/// `RpAtomicSetDefaultPipeline` (0x75E2A0): NULL restores the platform (D3D9) pipeline. Returns the
/// pipeline now installed.
#[hook(addr = 0x75E2A0, conv = cdecl, name = "RpAtomicSetDefaultPipeline", expect = "8B 44 24 04 85 C0")]
pub fn set_default_pipeline(p: GPtr<u8>) -> GPtr<u8> {
    if p.is_null() {
        let m = pipe_globals();
        let platform = m.platform_atomic_pipeline().read();
        m.current_atomic_pipeline().write(platform);
        return platform;
    }
    pipe_globals().current_atomic_pipeline().write(p);
    p
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_RIGHTS_STREAM_READ,
    HOOK_DEFAULT_RENDER_CALLBACK,
    HOOK_RESYNC_INTERPOLATED_SPHERE,
    HOOK_GET_WORLD_BOUNDING_SPHERE,
    HOOK_CREATE,
    HOOK_DEFAULT_FRAME_SYNC_CALLBACK,
    HOOK_SET_GEOMETRY,
    HOOK_DESTROY,
    HOOK_DESTRUCTOR,
    HOOK_DESTROY_RETURNING_ATOMIC,
    HOOK_CLONE,
    HOOK_REGISTER_PLUGIN,
    HOOK_REGISTER_PLUGIN_STREAM,
    HOOK_SET_STREAM_ALWAYS_CALLBACK,
    HOOK_SET_STREAM_RIGHTS_CALLBACK,
    HOOK_GET_PLUGIN_OFFSET,
    HOOK_SET_FRAME,
    HOOK_GET_WORLD,
    HOOK_SET_DEFAULT_PIPELINE,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = ATOMIC_GLOBALS;

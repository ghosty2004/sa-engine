//! LIGHTMODULE (RpWorld): `RpLight` and its world links (PORT-RW-1). Ported from the 1.0 US bytes;
//! `docs/re/specs/RW/RpLight.md` is the reading aid.
//!
//! A light's sub type is its light type (local lights from 0x80); its private flags hold the grey-colour
//! flag. The light's world is in its world-object extension.
//!
//! `RpLightStreamRead` keeps the chunk length in its `stream` argument slot (not reproduced).

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::view::{Field, View};
use sa_core::hook;
use sa_math::x87::X87;

use crate::common::{
    RwError, f32_of, llink, module, plugin_data, rw_error_set, rw_error1, rw_globals, rw_memory_alloc,
    rw_memory_free, sync_callback, x,
};
use crate::stream::rw_free_list_create_and_preallocate;
use crate::views::{
    RpLight, RpLightChunkInfo, RpLightTie, RpWorld, RpWorldObjExt, RwPluginRegistry, RwRgbaReal,
};
use crate::worldplugin::{LIGHT_WORLD_OFFSET, world_obj_globals};

sa_core::globals! {
    list LIGHT_GLOBALS;
    /// The light freelist's in-place `RwFreeList`
    pub static LIGHT_FREELIST_SPACE @ 0xC925B4: [u32; 9] = [0; 9];
    /// LIGHTMODULE's offset in `RwGlobals`
    pub static LIGHT_MODULE_OFFSET @ 0xC925D8: u32 = 0;
    /// LIGHTMODULE open-instance counter
    pub static LIGHT_OPEN_COUNT @ 0xC925DC: u32 = 0;
    /// Light `RwPluginRegistry`
    pub static LIGHT_REGISTRY @ 0x8D62F8: [u32; 6] = [0x40, 0x40, 0, 0, 0, 0];
    /// Light freelist entries per block, blocks preallocated
    pub static LIGHT_FREELIST_PARAMS @ 0x8D6310: [u32; 2] = [0x20, 1];
}

/// `RwObject` type of a light (rpLIGHT).
const RP_LIGHT: u8 = 3;
/// Light sub types from here on are local lights (rpLIGHTPOINT and up).
const FIRST_LOCAL_LIGHT: u8 = 0x80;
/// `RpLight` flags (rpLIGHTLIGHTATOMICS | rpLIGHTLIGHTWORLD).
const LIGHT_ATOMICS_AND_WORLD: u8 = 3;
/// `RpLight` private flags: the colour is grey (rpLIGHTPRIVATENOCHROMA).
const LIGHT_GREY: u8 = 1;
/// Where a light tie's `WorldSectorInLight` link sits in it.
const TIE_LIGHT_LINK: isize = 0xC;
/// `_rpLightDefaultSyncCallBack`.
const DEFAULT_SYNC: u32 = 0x7521A0;
/// `_rpLightDestructor` (freelist walk callback of the module close).
const LIGHT_DESTRUCTOR: u32 = 0x752210;
/// 1.0f (0x858624).
const ONE: f32 = 1.0;

const E_RW_BADVERSION: u32 = 0x8000_0004;

use crate::bindings::free_list_for_all_used as rw_free_list_for_all_used;
use crate::bindings::object_release_frame;
use crate::bindings::plugin_add;
use crate::bindings::plugin_deinit_object;
use crate::bindings::plugin_init_object;
use crate::bindings::plugin_read_data_chunks;
use crate::bindings::rw_sqrt;
use sa_core::bindings::rw_stream_find_chunk_call;
use crate::bindings::free_list_destroy as rw_free_list_destroy;
use crate::bindings::rp_light_create as rp_light_create_call;
use crate::bindings::rw_frame_update_objects;
use crate::bindings::stream_read as rw_stream_read_call;

/// The light registry (`0x8D62F8`).
fn light_registry() -> GPtr<u8> {
    LIGHT_REGISTRY.ptr().cast()
}

/// LIGHTMODULE's data (its freelist), `G` and the offset read again on every call.
fn light_free_list_word() -> Field<GPtr<u8>> {
    Field::at(module(&LIGHT_MODULE_OFFSET))
}

fn light_free_list() -> GPtr<u8> {
    light_free_list_word().read()
}

/// The light type in a stream chunk (the third byte of `typeAndFlags`; the flags are the first).
fn chunk_type(info: RpLightChunkInfo) -> Field<u8> {
    Field::at(info.type_and_flags().ptr().byte_add(2))
}

/// The light's frame (`RwObject::parent`).
fn frame(l: RpLight) -> Field<GPtr<u8>> {
    l.object().object().parent()
}

/// The light's world (its world-object extension).
fn world_of(l: RpLight) -> Field<Option<RpWorld>> {
    RpWorldObjExt::from(plugin_data(l.ptr(), &LIGHT_WORLD_OFFSET)).world()
}

/// The colour's four dwords.
fn color_words(c: RwRgbaReal) -> [Field<u32>; 4] {
    [c.red().bits(), c.green().bits(), c.blue().bits(), c.alpha().bits()]
}

/// The grey flag test of `RpLightSetColor` / `RpLightStreamRead`: `r == g` and `r == b` (x87 compare,
/// NaN is not equal).
fn set_grey_flag(l: RpLight) {
    let c = l.color();
    let r = c.red().read();
    let grey = !x(r).fcom(x(c.green().read())).test_parity(0x44)
        && !x(r).fcom(x(c.blue().read())).test_parity(0x44);
    l.object().object().private_flags().write(grey as u8 * LIGHT_GREY);
}

/// `RpWorldAddLight(world, light)` (0x751910): sets the light's world; directional lights (subType <
/// 0x80) go to `world+0x3C`, local ones update their frame first and go to `world+0x34`, at the head.
/// Returns world.
#[hook(addr = 0x751910, conv = cdecl, name = "RpWorldAddLight", expect = "A1 B0 25 C9 00")]
pub fn rp_world_add_light(world: GPtr<u8>, l: GPtr<u8>) -> GPtr<u8> {
    let (w, light) = (RpWorld::from(world), RpLight::from(l));
    world_of(light).set_raw(world);
    let list = if light.object().object().sub_type().read() < FIRST_LOCAL_LIGHT {
        w.directional_light_list()
    } else {
        let f = frame(light).read();
        if !f.is_null() {
            rw_frame_update_objects(f);
        }
        w.light_list()
    };
    llink::add_head(list.link(), light.in_world());
    world
}

/// `RpWorldRemoveLight(world, light)` (0x751960): clears the light's world, frees every light tie
/// (both links unlinked), unlinks the light from its world list (links not cleared). Returns world.
#[hook(addr = 0x751960, conv = cdecl, name = "RpWorldRemoveLight", expect = "A1 B0 25 C9 00")]
pub fn rp_world_remove_light(world: GPtr<u8>, l: GPtr<u8>) -> GPtr<u8> {
    let light = RpLight::from(l);
    world_of(light).clear();
    let head = light.world_sectors_in_light().link().ptr();
    let mut link = llink::next(head);
    while link != head {
        let tie = RpLightTie::from(link.byte_add(-TIE_LIGHT_LINK));
        let next = llink::next(link);
        llink::remove(link);
        llink::remove(tie.light_in_world_sector());
        let fl = world_obj_globals().light_tie_free_list().read().into();
        rw_memory_free(fl, tie.ptr());
        link = next;
    }
    llink::remove(light.in_world());
    world
}

/// `RpLightSetRadius(light, radius)` (0x751A70): raw store, frame update when attached. Returns light.
#[hook(addr = 0x751A70, conv = cdecl, name = "RpLightSetRadius", expect = "8B 4C 24 08 56")]
pub fn rp_light_set_radius(l: GPtr<u8>, radius: u32) -> GPtr<u8> {
    let light = RpLight::from(l);
    let f = frame(light).read();
    light.radius().bits().write(radius);
    if !f.is_null() {
        rw_frame_update_objects(f);
    }
    l
}

/// `RpLightSetColor(light, color)` (0x751A90): copies the 4 floats, sets the grey flag. Returns light.
#[hook(addr = 0x751A90, conv = cdecl, name = "RpLightSetColor", expect = "8B 4C 24 04 8B 44 24 08")]
pub fn rp_light_set_color(l: GPtr<u8>, c: GPtr<u8>) -> GPtr<u8> {
    let light = RpLight::from(l);
    let (d, s) = (color_words(light.color()), color_words(RwRgbaReal::from(c)));
    for k in 0..4 {
        d[k].write(s[k].read());
    }
    set_grey_flag(light);
    l
}

/// `RpLightGetConeAngle(light)` (0x751AE0): the inlined `acosf` of `f32(-minusCosAngle)` (+0x28),
/// left full width in ST0 ([`crate::rt_quat::acosf_inline`]; its constants 0 / pi / pi/2 from
/// 0x858B50 / 0x858CB8 / 0x858FE4 here).
#[hook(addr = 0x751AE0, conv = cdecl, name = "RpLightGetConeAngle", expect = "51 8B 44 24 08 D9 40 28",
       route = "L2", hazards = "none")]
pub fn rp_light_get_cone_angle(l: GPtr<u8>) -> X87 {
    crate::rt_quat::acosf_inline(x(RpLight::from(l).minus_cos_angle().read()).fchs().to_f32())
}

/// `RpLightRegisterPlugin(size, id, ctor, dtor, copy)` (0x751D60).
#[hook(addr = 0x751D60, conv = cdecl, name = "RpLightRegisterPlugin", expect = "8B 44 24 14 8B 4C 24 10")]
pub fn rp_light_register_plugin(size: i32, id: u32, ctor: u32, dtor: u32, copy: u32) -> i32 {
    plugin_add(light_registry(), size, id, ctor, dtor, copy)
}

/// `RpLightStreamRead(stream)` (0x751F00): the struct chunk (version checked, error {2,
/// E_RW_BADVERSION}) read unclamped into a zeroed `{radius, r, g, b, minusCosAngle, u16 flags, u16
/// type}`; `RpLightCreate((u8)type)`, radius and colour copied (alpha stays 1), minusCosAngle raw (the
/// pre-0x30300 cone formula `-_rwSqrt(1 / (m*m + 1))` is dead after the version check but ported),
/// grey flag, object flags = (u8)flags, plugin data (failure -> NULL, light leaked).
/// Original bug kept: `len` > 0x18 overruns the struct (the original's return address; the port's own
/// stack).
#[hook(addr = 0x751F00, conv = cdecl, name = "RpLightStreamRead", expect = "83 EC 24 8D 44 24 00")]
pub fn rp_light_stream_read(s: GPtr<u8>) -> GPtr<u8> {
    let (mut ver, mut len) = (0u32, 0u32);
    let (vp, lp) = (GPtr::from_raw(&mut ver), GPtr::from_raw(&mut len));
    if rw_stream_find_chunk_call(s, 1, lp, vp) as u32 == 0 {
        return GPtr::NULL;
    }
    let v = vp.read();
    if !(0x34000..=0x36003).contains(&v) {
        let mut e = RwError { plugin_id: 2, error_code: 0 };
        e.error_code = rw_error1(E_RW_BADVERSION) as i32;
        rw_error_set(GPtr::from_raw(&mut e).cast());
        return GPtr::NULL;
    }
    let mut st = [0u32; 6];
    let info = RpLightChunkInfo::from(GPtr::from_raw(st.as_mut_ptr()));
    if rw_stream_read_call(s, info.ptr(), lp.read()) != lp.read() {
        return GPtr::NULL;
    }
    let l = rp_light_create_call(chunk_type(info).read() as u32);
    if l.is_null() {
        return GPtr::NULL;
    }
    let light = RpLight::from(l);
    let c = light.color();
    let from = [info.radius(), info.red(), info.green(), info.blue()];
    for (k, d) in [light.radius(), c.red(), c.green(), c.blue()].into_iter().enumerate() {
        d.bits().write(from[k].bits().read());
    }
    if vp.read() < 0x30300 {
        let m = info.minus_cos_angle().read();
        let t = f32_of(x(m).fmul_m(m).fadd_m(ONE).fdivr_m(ONE));
        light.minus_cos_angle().write(f32_of(X87::from_f64_exact(rw_sqrt(t)).fchs()));
    } else {
        light.minus_cos_angle().bits().write(info.minus_cos_angle().bits().read());
    }
    set_grey_flag(light);
    light.object().object().flags().write(Field::<u8>::at(info.type_and_flags().ptr()).read());
    if plugin_read_data_chunks(light_registry(), s, l).is_null() {
        GPtr::NULL
    } else {
        l
    }
}

/// `RpLightDestroy(light)` (0x7520D0): plugin deinit, frame released, freed. Returns 1.
#[hook(addr = 0x7520D0, conv = cdecl, name = "RpLightDestroy", expect = "56 8B 74 24 08")]
pub fn rp_light_destroy(l: GPtr<u8>) -> u32 {
    plugin_deinit_object(light_registry(), l);
    object_release_frame(l);
    rw_memory_free(light_free_list(), l);
    1
}

/// `RpLightCreate(type)` (0x752110): from the light freelist (hint 0x30012; NULL -> NULL); type 3,
/// subType = type, white, no frame, default sync, radius / cone 0, grey, empty sector list, inWorld
/// {0, 0}, flags 3, lightFrame = `G->lightFrame - 1`; plugin init.
#[hook(addr = 0x752110, conv = cdecl, name = "RpLightCreate", expect = "A1 24 7B C9 00")]
pub fn rp_light_create(ty: u32) -> GPtr<u8> {
    let l = rw_memory_alloc(light_free_list(), 0x30012);
    if l.is_null() {
        return GPtr::NULL;
    }
    let light = RpLight::from(l);
    let object = light.object().object();
    object.kind().write(RP_LIGHT);
    object.sub_type().write(ty as u8);
    for w in color_words(light.color()) {
        w.write(1.0f32.to_bits());
    }
    object.flags().write(0);
    object.parent().clear();
    sync_callback(light.object()).write(DEFAULT_SYNC);
    light.radius().write(0.0);
    light.minus_cos_angle().write(0.0);
    object.private_flags().write(LIGHT_GREY);
    llink::init(light.world_sectors_in_light().link());
    light.in_world().prev().clear();
    light.in_world().next().clear();
    let frame = rw_globals().light_frame().read().wrapping_sub(1);
    object.flags().write(LIGHT_ATOMICS_AND_WORLD);
    light.light_frame().write(frame);
    plugin_init_object(light_registry(), l);
    l
}

/// `_rpLightDefaultSyncCallBack(light)` (0x7521A0): returns light.
#[hook(addr = 0x7521A0, conv = cdecl, name = "(missed by ghidra: data-code-immediate)", expect = "8B 44 24 04 C3")]
pub fn rp_light_default_sync(l: GPtr<u8>) -> GPtr<u8> {
    l
}

/// `cb_LIGHTMODULE_RwEngine_Close(instance, offset, size)` (0x7521B0): `_rpLightDestructor` over every
/// used light, freelist destroyed and cleared, count decremented. Returns instance.
#[hook(addr = 0x7521B0, conv = cdecl, name = "cb_LIGHTMODULE_RwEngine_Close", expect = "A1 D8 25 C9 00")]
pub fn light_module_close(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    rw_free_list_for_all_used(light_free_list(), LIGHT_DESTRUCTOR, 0);
    rw_free_list_destroy(light_free_list());
    light_free_list_word().clear();
    LIGHT_OPEN_COUNT.set(LIGHT_OPEN_COUNT.get().wrapping_sub(1));
    instance
}

/// `_rpLightDestructor(light)` (0x752210): the body of `RpLightDestroy`; EAX is left as the freelist
/// free call returned it.
#[hook(addr = 0x752210, conv = cdecl, name = "_rpLightDestructor", expect = "56 8B 74 24 08")]
pub fn rp_light_destructor(l: GPtr<u8>) -> GPtr<u8> {
    plugin_deinit_object(light_registry(), l);
    object_release_frame(l);
    rw_memory_free(light_free_list(), l)
}

/// `cb_LIGHTMODULE_RwEngine_Open(instance, offset, size)` (0x752270): the light freelist (entry size from
/// the registry, hint 0x40012); NULL -> NULL, else counts the instance and returns it.
#[hook(addr = 0x752270, conv = cdecl, name = "cb_LIGHTMODULE_RwEngine_Open", expect = "8B 44 24 08 8B 0D 14 63 8D 00")]
pub fn light_module_open(instance: GPtr<u8>, offset: u32, _size: u32) -> GPtr<u8> {
    let [per_block, prealloc] = LIGHT_FREELIST_PARAMS.get();
    LIGHT_MODULE_OFFSET.set(offset);
    let size = RwPluginRegistry::from(light_registry()).size_of_struct().read() as u32;
    let space = LIGHT_FREELIST_SPACE.ptr().cast();
    let fl = rw_free_list_create_and_preallocate(size, per_block, 4, prealloc, space, 0x40012);
    light_free_list_word().write(fl);
    if light_free_list_word().read().is_null() {
        return GPtr::NULL;
    }
    LIGHT_OPEN_COUNT.set(LIGHT_OPEN_COUNT.get().wrapping_add(1));
    instance
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_RP_WORLD_ADD_LIGHT,
    HOOK_RP_WORLD_REMOVE_LIGHT,
    HOOK_RP_LIGHT_SET_RADIUS,
    HOOK_RP_LIGHT_SET_COLOR,
    HOOK_RP_LIGHT_GET_CONE_ANGLE,
    HOOK_RP_LIGHT_REGISTER_PLUGIN,
    HOOK_RP_LIGHT_STREAM_READ,
    HOOK_RP_LIGHT_DESTROY,
    HOOK_RP_LIGHT_CREATE,
    HOOK_RP_LIGHT_DEFAULT_SYNC,
    HOOK_LIGHT_MODULE_CLOSE,
    HOOK_RP_LIGHT_DESTRUCTOR,
    HOOK_LIGHT_MODULE_OPEN,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = LIGHT_GLOBALS;

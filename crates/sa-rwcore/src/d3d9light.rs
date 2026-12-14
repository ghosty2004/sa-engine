//! PORT-RW-4 module `d3d9light`: the D3D9 light plugin and the fixed-function light enables
//! (0x755B90..0x756700). Ported from the 1.0 US bytes; `docs/re/specs/RW/RwD3D9Lights*.md` as reading aids.
//!
//! Each light carries an `RwD3D9LightExt` (its D3D light index, -1 = none, and its attenuation). The
//! module owns the index bookkeeping (a stack of released indices, the current and previous enabled
//! lists), the two D3DLIGHT9 templates and `AmbientSaturated`, which the pipelines read.
//!
//! `_rwD3D9LightsEnable` ends with a tail jump to `RwD3D9SetRenderState` after storing its arguments over
//! its own argument slots (caller stack, not reproduced: the port calls it normally).

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::rdata;
use sa_core::view::{Field, View};
use sa_core::views::{RwLlLink, RwMatrix, RwV3d};
use sa_core::hook;

use crate::common::{element, f32_of, p8, plugin_data, rw_free, rw_globals, rw_malloc, rw_realloc, x};
use crate::views::{D3dCaps9, D3dColorValue, D3dLight9, D3dVector, RpLight, RpWorld, RwD3D9LightExt, RwRgbaReal};

sa_core::globals! {
    list LIGHT_GLOBALS;
    /// The local light template (point and spot lights)
    static LOCAL_LIGHT_TEMPLATE @ 0xC925E0: [u32; 26] = [0; 26];
    /// The directional light template
    static DIRECTIONAL_LIGHT_TEMPLATE @ 0xC92648: [u32; 26] = [0; 26];
    /// Plugin offset of the light extension
    static LIGHT_EXT_OFFSET @ 0xC926B0: i32 = 0;
    static MAX_ACTIVE_LIGHTS @ 0xC926B4: u32 = 0;
    /// The stack of released D3D light indices
    static FREE_INDEX_COUNT @ 0xC926B8: u32 = 0;
    static FREE_INDEX_CAPACITY @ 0xC926BC: u32 = 0;
    /// The next never-used D3D light index
    static NEXT_INDEX @ 0xC926C0: u32 = 0;
    static FREE_INDICES @ 0xC926C4: u32 = 0;
    /// The lights enabled since the last `_rwD3D9LightsEnable`
    static CURRENT_LIGHTS @ 0xC926C8: u32 = 0;
    static CURRENT_COUNT @ 0xC926CC: u32 = 0;
    static CURRENT_CAPACITY @ 0xC926D0: u32 = 0;
    /// The lights `_rwD3D9LightsEnable` enabled last time
    static PREVIOUS_LIGHTS @ 0xC926D4: u32 = 0;
    static PREVIOUS_COUNT @ 0xC926D8: u32 = 0;
    static PREVIOUS_CAPACITY @ 0xC926DC: u32 = 0;
    /// `AmbientSaturated`: the summed ambient colour of the world's ambient lights
    static AMBIENT_SATURATED @ 0x8E2418: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
}

/// Allocation hint of the index arrays.
const HINT: u32 = 0x0103_050D;
const ONE_BITS: u32 = 0x3F80_0000;
/// Plugin callbacks.
const CB_CTOR: u32 = 0x755BC0;
const CB_DTOR: u32 = 0x755BF0;
const CB_COPY: u32 = 0x755CE0;

use crate::bindings::light_register_plugin as rp_light_register_plugin;
use crate::bindings::frame_get_ltm as rw_frame_get_ltm;
use crate::bindings::rw_d3d9_get_caps;
use sa_core::bindings::enable_light as rw_d3d9_enable_light;
use sa_core::bindings::rw_d3d9_set_light;
use crate::bindings::set_render_state as rw_d3d9_set_render_state;
use crate::bindings::rp_light_get_cone_angle;

/// `AmbientSaturated` (r, g, b, a).
pub(crate) fn ambient_saturated() -> RwRgbaReal {
    AMBIENT_SATURATED.place()
}

fn directional_template() -> D3dLight9 {
    DIRECTIONAL_LIGHT_TEMPLATE.place()
}

fn local_template() -> D3dLight9 {
    LOCAL_LIGHT_TEMPLATE.place()
}

fn ext(l: GPtr<u8>) -> RwD3D9LightExt {
    RwD3D9LightExt::from(plugin_data(l, &LIGHT_EXT_OFFSET))
}

/// Entry `i` of a heap index array.
fn index_at(array: u32, i: u32) -> Field<u32> {
    Field::at(p8(array).byte_add(i as isize * 4))
}

fn copy_rgb(dst: D3dColorValue, src: RwRgbaReal) {
    dst.r().bits().write(src.red().bits().read());
    dst.g().bits().write(src.green().bits().read());
    dst.b().bits().write(src.blue().bits().read());
}

fn copy_xyz(dst: D3dVector, src: RwV3d) {
    dst.x().bits().write(src.x().bits().read());
    dst.y().bits().write(src.y().bits().read());
    dst.z().bits().write(src.z().bits().read());
}

fn zero_xyz(v: D3dVector) {
    v.x().bits().write(0);
    v.y().bits().write(0);
    v.z().bits().write(0);
}

/// Opaque black: (0, 0, 0, 1).
fn opaque_black(c: D3dColorValue) {
    c.r().bits().write(0);
    c.g().bits().write(0);
    c.b().bits().write(0);
    c.a().bits().write(ONE_BITS);
}

pub(crate) fn light_ltm(light: RpLight) -> RwMatrix {
    RwMatrix::from(rw_frame_get_ltm(light.object().object().parent().read()))
}

/// Gives the light's extension a D3D index if it has none (free stack first, else the next new index).
fn alloc_index(e: RwD3D9LightExt) {
    if e.index().read() >= 0 {
        return;
    }
    let n = FREE_INDEX_COUNT.get();
    if n != 0 {
        let n = n.wrapping_sub(1);
        FREE_INDEX_COUNT.set(n);
        e.index().write(index_at(FREE_INDICES.get(), n).read() as i32);
    } else {
        e.index().write(NEXT_INDEX.get() as i32);
        NEXT_INDEX.set(NEXT_INDEX.get().wrapping_add(1));
    }
}

/// Appends `index` to the current light list (capacity += 8, malloc/realloc, new slots zeroed).
fn append_current(index: u32) {
    let cap = CURRENT_CAPACITY.get();
    if CURRENT_COUNT.get() >= cap {
        let arr = CURRENT_LIGHTS.get();
        let mut i = cap;
        let ncap = cap.wrapping_add(8);
        CURRENT_CAPACITY.set(ncap);
        let p = if arr == 0 {
            rw_malloc(ncap.wrapping_mul(4), HINT)
        } else {
            rw_realloc(p8(arr), ncap.wrapping_mul(4), HINT)
        };
        CURRENT_LIGHTS.set(p.addr() as u32);
        while i < CURRENT_CAPACITY.get() {
            i += 1;
            index_at(CURRENT_LIGHTS.get(), i - 1).write(0);
        }
    }
    let n = CURRENT_COUNT.get();
    index_at(CURRENT_LIGHTS.get(), n).write(index);
    CURRENT_COUNT.set(CURRENT_COUNT.get().wrapping_add(1));
}

/// Directional light body shared by `_rwD3D9LightDirectionalEnable` and `_rwD3D9LightsGlobalEnable`:
/// index, template diffuse rgb and direction (LTM at), `RwD3D9SetLight`, append to the current list.
fn directional(l: GPtr<u8>) {
    let light = RpLight::from(l);
    let e = ext(l);
    alloc_index(e);
    let t = directional_template();
    copy_rgb(t.diffuse(), light.color());
    copy_xyz(t.direction(), light_ltm(light).forward());
    rw_d3d9_set_light(e.index().read() as u32, t.ptr());
    append_current(e.index().read() as u32);
}

/// Frees and clears the three index arrays and their counters (open/close prologue).
fn free_lists() {
    let a = FREE_INDICES.get();
    if a != 0 {
        rw_free(p8(a));
        FREE_INDICES.set(0);
    }
    FREE_INDEX_COUNT.set(0);
    FREE_INDEX_CAPACITY.set(0);
    NEXT_INDEX.set(0);
    let a = CURRENT_LIGHTS.get();
    if a != 0 {
        rw_free(p8(a));
        CURRENT_LIGHTS.set(0);
    }
    CURRENT_COUNT.set(0);
    CURRENT_CAPACITY.set(0);
    let a = PREVIOUS_LIGHTS.get();
    if a != 0 {
        rw_free(p8(a));
        PREVIOUS_LIGHTS.set(0);
    }
    PREVIOUS_COUNT.set(0);
    PREVIOUS_CAPACITY.set(0);
}

/// `_rpD3D9LightRegisterPlugin()` (0x755B90): the 0x10-byte extension (id 0x505); returns `offset >= 0`.
#[hook(addr = 0x755B90, conv = cdecl, name = "_rpD3D9LightRegisterPlugin", expect = "68 E0 5C 75 00")]
pub fn rp_d3d9_light_register_plugin() -> u32 {
    let off = rp_light_register_plugin(0x10, 0x505, CB_CTOR, CB_DTOR, CB_COPY);
    LIGHT_EXT_OFFSET.set(off);
    (off >= 0) as u32
}

/// `RpD3D9LightSetAttenuationParams(light, params)` (0x755D20): 3 dwords to ext+4. EAX = params[2].
#[hook(addr = 0x755D20, conv = cdecl, name = "RpD3D9LightSetAttenuationParams", expect = "8B 44 24 04 8B 0D B0 26 C9 00")]
pub fn rp_d3d9_light_set_attenuation_params(l: GPtr<u8>, params: GPtr<u8>) -> u32 {
    let e = ext(l);
    let param = |i| element::<Field<u32>>(params, i);
    e.constant().bits().write(param(0).read());
    e.linear().bits().write(param(1).read());
    let v = param(2).read();
    e.quadratic().bits().write(v);
    v
}

/// `RpD3D9LightGetAttenuationParams(light, params)` (0x755D50): 3 dwords from ext+4. EAX = params.
#[hook(addr = 0x755D50, conv = cdecl, name = "RpD3D9LightGetAttenuationParams", expect = "8B 44 24 04 8B 0D B0 26 C9 00")]
pub fn rp_d3d9_light_get_attenuation_params(l: GPtr<u8>, params: GPtr<u8>) -> GPtr<u8> {
    let e = ext(l);
    let param = |i| element::<Field<u32>>(params, i);
    param(0).write(e.constant().bits().read());
    param(1).write(e.linear().bits().read());
    param(2).write(e.quadratic().bits().read());
    params
}

/// `_rwD3D9LightsOpen()` (0x755D80): lists freed and cleared; max active lights from the caps (0 ->
/// 0xFFFFFFFF); AmbientSaturated (0, 0, 0, 1); the directional template fully initialised (type 3) and the
/// local template's colours and falloff. Returns 1.
#[hook(addr = 0x755D80, conv = cdecl, name = "_rwD3D9LightsOpen", expect = "A1 C4 26 C9 00")]
pub fn rw_d3d9_lights_open() -> u32 {
    free_lists();
    let caps = D3dCaps9::from(GPtr::<u8>::from_addr(rw_d3d9_get_caps() as usize));
    let m = caps.max_active_lights().read();
    MAX_ACTIVE_LIGHTS.set(m);
    if m == 0 {
        MAX_ACTIVE_LIGHTS.set(0xFFFF_FFFF);
    }
    let a = ambient_saturated();
    a.red().bits().write(0);
    a.green().bits().write(0);
    a.blue().bits().write(0);
    a.alpha().bits().write(ONE_BITS);
    // Store order of 0x755E50..0x755F4A.
    let d = directional_template();
    d.kind().write(3);
    opaque_black(d.diffuse());
    zero_xyz(d.direction());
    opaque_black(d.specular());
    opaque_black(d.ambient());
    zero_xyz(d.position());
    for f in [d.range(), d.falloff(), d.attenuation0(), d.attenuation1(), d.attenuation2(), d.theta(), d.phi()] {
        f.bits().write(0);
    }
    let l = local_template();
    opaque_black(l.diffuse());
    opaque_black(l.specular());
    opaque_black(l.ambient());
    l.falloff().bits().write(ONE_BITS);
    1
}

/// `_rwD3D9LightsClose()` (0x755FE0): the three index arrays freed and every counter cleared. EAX is the
/// last array pointer read (void here: the free path leaves it undefined).
#[hook(addr = 0x755FE0, conv = cdecl, name = "_rwD3D9LightsClose", expect = "A1 C4 26 C9 00")]
pub fn rw_d3d9_lights_close() {
    free_lists();
}

/// `_rwD3D9LightsGlobalEnable(flags)` (0x756070): AmbientSaturated = (0, 0, 0, 1); for each directional-list
/// light of the current world (`world+0x3C`) with `flags & light.flags`: DIRECTIONAL -> the directional
/// enable body; any other subType -> its rgb added to AmbientSaturated (x87). Then `RwD3D9SetRenderState(
/// D3DRS_AMBIENT, lit ? 0xFFFFFFFF : 0)`. Returns lit (0/1).
#[hook(addr = 0x756070, conv = cdecl, name = "_rwD3D9LightsGlobalEnable", expect = "A1 24 7B C9 00")]
pub fn rw_d3d9_lights_global_enable(flags: u32) -> u32 {
    let a = ambient_saturated();
    a.alpha().bits().write(ONE_BITS);
    a.red().bits().write(0);
    a.green().bits().write(0);
    a.blue().bits().write(0);
    let world = RpWorld::from(p8(rw_globals().cur_world().bits().read()));
    let head = world.directional_light_list().link().ptr();
    let mut link = p8(world.directional_light_list().link().next().bits().read());
    let mut lit = 0u32;
    if link == head {
        rw_d3d9_set_render_state(0x8B, 0);
        return lit;
    }
    while link != head {
        let l = link.byte_add(-0x34);
        let light = RpLight::from(l);
        if !l.is_null() && (flags as u8) & light.object().object().flags().read() != 0 {
            if light.object().object().sub_type().read() == 1 {
                directional(l);
            } else {
                for (sum, c) in [(a.red(), light.color().red()), (a.green(), light.color().green()), (a.blue(), light.color().blue())] {
                    sum.write(f32_of(x(sum.read()).fadd_m(c.read())));
                }
            }
            lit = 1;
        }
        link = p8(RwLlLink::from(link).next().bits().read());
    }
    rw_d3d9_set_render_state(0x8B, if lit != 0 { 0xFFFF_FFFF } else { 0 });
    lit
}

/// `_rwD3D9LightDirectionalEnable(light)` (0x756260): index, template, `RwD3D9SetLight`, current list.
/// Returns 1.
#[hook(addr = 0x756260, conv = cdecl, name = "_rwD3D9LightDirectionalEnable", expect = "8B 44 24 04 8B 0D B0 26 C9 00")]
pub fn rw_d3d9_light_directional_enable(l: GPtr<u8>) -> u32 {
    directional(l);
    1
}

/// `_rwD3D9LightLocalEnable(light)` (0x756390): index; local template diffuse rgb, position (LTM pos),
/// range = radius; radius == 0 (x87 compare, NaN continues) returns 0 with the index kept. Attenuation
/// (att0, att1 / r, att2 / (r * r)); POINT: type 1, direction / theta / phi 0; SPOT: type 2, direction =
/// LTM at, phi = 2 * cone, theta = phi if phi < pi else phi - 0.001; SPOTSOFT: type 2, theta 0, phi = 2 *
/// cone; other subTypes return 0. `RwD3D9SetLight`, append to the current list, 1.
#[hook(addr = 0x756390, conv = cdecl, name = "_rwD3D9LightLocalEnable", expect = "A1 B0 26 C9 00")]
pub fn rw_d3d9_light_local_enable(l: GPtr<u8>) -> u32 {
    let light = RpLight::from(l);
    let e = ext(l);
    alloc_index(e);
    let t = local_template();
    copy_rgb(t.diffuse(), light.color());
    let ltm = light_ltm(light);
    copy_xyz(t.position(), ltm.pos());
    let r = x(light.radius().read());
    let equal = !r.fcom(x(rdata::ZERO.get())).test_parity(0x44);
    t.range().write(f32_of(r));
    if equal {
        return 0;
    }
    t.attenuation0().bits().write(e.constant().bits().read());
    t.attenuation1().write(f32_of(x(e.linear().read()).fdiv(r)));
    t.attenuation2().write(f32_of(r.fmul(r).fdivr_m(e.quadratic().read())));
    match light.object().object().sub_type().read() {
        0x80 => {
            t.kind().write(1);
            zero_xyz(t.direction());
            t.theta().bits().write(0);
            t.phi().bits().write(0);
        }
        0x81 => {
            t.kind().write(2);
            copy_xyz(t.direction(), ltm.forward());
            let a = rp_light_get_cone_angle(l).fdouble();
            let below = !a.fcom(x(rdata::PI.get())).test_parity(0x05);
            if below {
                t.theta().write(f32_of(a));
            } else {
                t.theta().write(f32_of(x(rdata::ONE_THOUSANDTH.get()).fsubr(a)));
            }
            t.phi().write(f32_of(a));
        }
        0x82 => {
            t.kind().write(2);
            copy_xyz(t.direction(), ltm.forward());
            t.theta().bits().write(0);
            let a = rp_light_get_cone_angle(l).fdouble();
            t.phi().write(f32_of(a));
        }
        _ => return 0,
    }
    rw_d3d9_set_light(e.index().read() as u32, t.ptr());
    append_current(e.index().read() as u32);
    1
}

/// `_rwD3D9LightsEnable(enable, unused)` (0x756600): enable == 0 -> `RwD3D9SetRenderState(D3DRS_LIGHTING,
/// 0)` only. Else the current count is clamped to the max active lights; previous lights missing from the
/// current list are disabled; the current ones enabled (count re-read after each call); the lists are
/// swapped (prevCount = count) or prevCount = 0; count = 0; `RwD3D9SetRenderState(D3DRS_LIGHTING, 1)`.
#[hook(addr = 0x756600, conv = cdecl, name = "_rwD3D9LightsEnable", expect = "8B 44 24 04 85 C0")]
pub fn rw_d3d9_lights_enable(enable: u32, _unused: u32) -> i32 {
    if enable == 0 {
        return rw_d3d9_set_render_state(0x89, 0) as i32;
    }
    let mut count = CURRENT_COUNT.get();
    let max = MAX_ACTIVE_LIGHTS.get();
    if count > max {
        count = max;
        CURRENT_COUNT.set(count);
    }
    if PREVIOUS_COUNT.get() != 0 {
        let mut i = 0u32;
        loop {
            let idx = index_at(PREVIOUS_LIGHTS.get(), i).read();
            let mut k = 0u32;
            let cur = CURRENT_LIGHTS.get();
            while k < count && index_at(cur, k).read() != idx {
                k += 1;
            }
            if k >= count {
                rw_d3d9_enable_light((idx as i32) as u32, 0);
                count = CURRENT_COUNT.get();
            }
            i += 1;
            if i >= PREVIOUS_COUNT.get() {
                break;
            }
        }
    }
    if count != 0 {
        let mut i = 0u32;
        while i < count {
            let idx = index_at(CURRENT_LIGHTS.get(), i).read();
            rw_d3d9_enable_light((idx as i32) as u32, 1);
            count = CURRENT_COUNT.get();
            i += 1;
        }
        let prev = PREVIOUS_LIGHTS.get();
        PREVIOUS_LIGHTS.set(CURRENT_LIGHTS.get());
        let cur_cap = CURRENT_CAPACITY.get();
        CURRENT_LIGHTS.set(prev);
        let prev_cap = PREVIOUS_CAPACITY.get();
        PREVIOUS_CAPACITY.set(cur_cap);
        CURRENT_CAPACITY.set(prev_cap);
        PREVIOUS_COUNT.set(count);
    } else {
        PREVIOUS_COUNT.set(0);
    }
    CURRENT_COUNT.set(0);
    rw_d3d9_set_render_state(0x89, 1) as i32
}

/// `cb_LIGHTMODULE_RpLight_Ctor(light, offset, size)` (0x755BC0): with a light, its extension
/// gets index -1, attenuation (1.0, 0.0, 5.0); returns the light (NULL for NULL). Written by STD-3,
/// unverified.
#[hook(addr = 0x755BC0, conv = cdecl, name = "cb_LIGHTMODULE_RpLight_Ctor", expect = "8B 44 24 04 85 C0")]
pub fn light_ext_ctor(light: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    if light.is_null() {
        return GPtr::NULL;
    }
    let e = ext(light);
    e.index().write(-1);
    e.constant().bits().write(0x3F80_0000);
    e.linear().bits().write(0);
    e.quadratic().bits().write(0x40A0_0000);
    light
}

/// `cb_LIGHTMODULE_RpLight_Dtor(light, offset, size)` (0x755BF0): a light holding a D3D light
/// index (>= 0) gives it back: when the free list already holds all but one of the handed-out
/// indices the whole bookkeeping is reset (list freed); otherwise the index is appended (the list
/// grows by 0x100 entries, hint 0x103050D). Returns the light. Written by STD-3, unverified.
#[hook(addr = 0x755BF0, conv = cdecl, name = "cb_LIGHTMODULE_RpLight_Dtor", expect = "53 56 8B 74 24 0C")]
pub fn light_ext_dtor(light: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    if light.is_null() {
        return light;
    }
    let idx = ext(light).index().read();
    if idx < 0 {
        return light;
    }
    let used = NEXT_INDEX.get() as i32;
    let free = FREE_INDEX_COUNT.get() as i32;
    if free >= used.wrapping_sub(1) {
        FREE_INDEX_COUNT.set(0);
        FREE_INDEX_CAPACITY.set(0);
        NEXT_INDEX.set(0);
        let l = FREE_INDICES.get();
        if l != 0 {
            rw_free(p8(l));
            FREE_INDICES.set(0);
        }
        return light;
    }
    if free >= FREE_INDEX_CAPACITY.get() as i32 {
        let cap = (FREE_INDEX_CAPACITY.get() as i32).wrapping_add(0x100);
        FREE_INDEX_CAPACITY.set(cap as u32);
        let l = FREE_INDICES.get();
        let n = if l == 0 {
            rw_malloc((cap as u32).wrapping_mul(4), HINT)
        } else {
            rw_realloc(p8(l), (cap as u32) << 2, HINT)
        };
        FREE_INDICES.set(n.addr() as u32);
    }
    let f = FREE_INDEX_COUNT.get();
    index_at(FREE_INDICES.get(), f).write(idx as u32);
    FREE_INDEX_COUNT.set(f.wrapping_add(1));
    light
}

/// `cb_LIGHTMODULE_RpLight_Copy(dst, src, offset, size)` (0x755CE0): with both lights, the 16
/// extension bytes are copied; the result register is `dst` (EAX keeps the first argument).
/// Written by STD-3, unverified.
#[hook(addr = 0x755CE0, conv = cdecl, name = "cb_LIGHTMODULE_RpLight_Copy", expect = "8B 54 24 08 8B 44 24 04")]
pub fn light_ext_copy(dst: GPtr<u8>, src: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    if !src.is_null() && !dst.is_null() {
        let (to, from) = (ext(dst).ptr(), ext(src).ptr());
        for i in 0..4 {
            element::<Field<u32>>(to, i).write(element::<Field<u32>>(from, i).read());
        }
    }
    dst
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_LIGHT_EXT_CTOR,
    HOOK_LIGHT_EXT_DTOR,
    HOOK_LIGHT_EXT_COPY,
    HOOK_RP_D3D9_LIGHT_REGISTER_PLUGIN,
    HOOK_RP_D3D9_LIGHT_SET_ATTENUATION_PARAMS,
    HOOK_RP_D3D9_LIGHT_GET_ATTENUATION_PARAMS,
    HOOK_RW_D3D9_LIGHTS_OPEN,
    HOOK_RW_D3D9_LIGHTS_CLOSE,
    HOOK_RW_D3D9_LIGHTS_GLOBAL_ENABLE,
    HOOK_RW_D3D9_LIGHT_DIRECTIONAL_ENABLE,
    HOOK_RW_D3D9_LIGHT_LOCAL_ENABLE,
    HOOK_RW_D3D9_LIGHTS_ENABLE,
];

/// Globals owned by this module (the light tables are shared cells, accessed raw).
pub const GLOBALS: &[GlobalDesc] = LIGHT_GLOBALS;

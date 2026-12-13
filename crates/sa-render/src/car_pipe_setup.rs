//! `CCustomCarEnvMapPipeline` material / atomic setup and the `CCarFXRenderer` wrappers (STD-6, batch
//! `std6-render-1`). Ported from the 1.0 US bytes (0x5DA230, 0x5DA560, 0x5DA610, 0x5D5B20..0x5D5B60).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{g, rd, wr};

use sa_core::bindings::atomic_geometry_set_usage_flags as geometry_set_usage_flags;
use sa_rwcore::bindings::rp_clump_for_all_atomics as clump_for_all_atomics;
use sa_core::bindings::rp_geometry_for_all_materials as geometry_for_all_materials;
use crate::bindings::custom_pipe_atomic_setup as custom_pipe_atomic_setup_call;
use crate::bindings::get_extra_vert_colour_ptr;
use sa_core::bindings::env_mat_pool_new as env_pool_new;
use sa_stream::bindings::matfx_get_effects;
use sa_core::views::RpMaterial;
use sa_core::views::RpAtomic;
use sa_core::views::RpGeometry;
use crate::rwplugins::ENV_MAP_OFFSET;
use crate::rwplugins::SPEC_MAP_OFFSET;
use sa_core::shared_globals::FAKE_ENV_MAP_MAT_DATA;
orig! {
    /// The env-map material pool's `Delete(ptr)` (0x5D9180, thiscall)
    fn env_pool_delete(pool: GPtr<u8>, p: u32) -> u32 = thiscall 0x5D9180 => crate::render_lists::pool12_delete;
    /// `CCustomCarEnvMapPipeline::SetFxEnvTexture(material, tex)` (0x5DA230)
    fn set_fx_env_texture_call(m: GPtr<u8>, tex: u32) = cdecl 0x5DA230 => set_fx_env_texture;
    /// `PipelinePlugin::SetPipelineID(atomic, id)` (0x72FC50)
    fn set_pipeline_id(a: GPtr<u8>, id: u32) = cdecl 0x72FC50 => crate::pipe_ids::set_pipeline_id;
    /// The env-map record duplication `(slot)` (0x5D9570)
    fn env_record_own_call(slot: GPtr<u32>) -> u32 = cdecl 0x5D9570 => env_record_own;
    /// `CCustomBuildingDNPipeline::CustomPipeAtomicSetup` (0x5D71C0), `CCustomBuildingPipeline::CustomPipeAtomicSetup` (0x5D7E50)
    fn dn_atomic_setup_call(a: GPtr<u8>) -> GPtr<u8> = cdecl 0x5D71C0 => building_dn_atomic_setup;
    fn building_atomic_setup_call(a: GPtr<u8>) -> GPtr<u8> = cdecl 0x5D7E50 => building_atomic_setup;
}

const MATFX_OFFSET: usize = 0xC9AB74;
/// 1/255 (0x859A3C)
const INV_255: f32 = f32::from_bits(0x3B80_8081);

fn mat_slot(m: GPtr<u8>, off: usize) -> GPtr<u32> {
    m.byte_add(g::<i32>(off).read() as isize).cast()
}

/// `(float)shininess * (1/255) != 0` as the original's `fild; fmul; fcomp; test ah, 0x44` computes it.
fn shininess_nonzero(env: GPtr<u8>) -> bool {
    let v = X87::from_i32(rd::<u8>(env, 4) as i32).fmul_m(INV_255);
    v.to_f64() != 0.0
}

/// `CCustomCarEnvMapPipeline::SetFxEnvTexture(material, texture)` (0x5DA230): a material still on the
/// shared default record (0xC02D18) gets its own pool entry (a copy of the default; none when the pool
/// is full: return). The entry's texture (+8) = `texture`, or with NULL the material's MatFX slot-0
/// word +4; a NULL texture or a zero shininess (+4) returns the entry to the pool and puts the material
/// back on the default record. The resulting record's texture (when any) gets filtering 2 (+0x50) and
/// addressing 0x11 (+0x51).
#[hook(addr = 0x5DA230, conv = cdecl, name = "CCustomCarEnvMapPipeline::SetFxEnvTexture", expect = "A1 C4 12 8D 00 56 57",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn set_fx_env_texture(m: GPtr<u8>, tex: u32) {
    let slot = mat_slot(m, ENV_MAP_OFFSET.ptr().addr());
    let mut e = slot.read();
    if e == FAKE_ENV_MAP_MAT_DATA.ptr().addr() as u32 {
        let p = env_pool_new(GPtr::from_addr(ENV_MAT_POOL.ptr().cast::<u32>().read() as usize));
        slot.write(p.addr() as u32);
        if p.is_null() {
            return;
        }
        for o in [0, 4, 8] {
            wr::<u32>(p, o, g::<u32>((FAKE_ENV_MAP_MAT_DATA.ptr().addr() as u32) as usize + o as usize).read());
        }
        e = p.addr() as u32;
    }
    if e == 0 {
        return;
    }
    let env = GPtr::<u8>::from_addr(e as usize);
    let mut cur = env;
    if tex == 0 {
        let t = if m.is_null() { 0 } else { rd::<u32>(GPtr::from_addr(mat_slot(m, MATFX_OFFSET).read() as usize), 4) };
        wr::<u32>(env, 8, t);
        if t == 0 || !shininess_nonzero(env) {
            env_pool_delete(GPtr::from_addr(ENV_MAT_POOL.ptr().cast::<u32>().read() as usize), e);
            mat_slot(m, ENV_MAP_OFFSET.ptr().addr()).write(FAKE_ENV_MAP_MAT_DATA.ptr().addr() as u32);
            cur = FAKE_ENV_MAP_MAT_DATA.ptr().cast();
        }
    } else {
        wr::<u32>(env, 8, tex);
    }
    let t = rd::<u32>(cur, 8);
    if t != 0 {
        let tp = GPtr::<u8>::from_addr(t as usize);
        wr::<u8>(tp, 0x51, 0x11);
        wr::<u8>(tp, 0x50, 2);
    }
}

/// `CCustomCarEnvMapPipeline::CustomPipeMaterialSetup(material, data)` (0x5DA560): +0x10 = 0; an
/// env-map MatFX material gets its env texture (`SetFxEnvTexture(material, NULL)`); then the low 3 bits
/// of +0x10: 1 (2 for a texture whose name starts with 'x') with an env record of non-zero shininess
/// and a texture, | 4 with a specular record of non-zero specularity and a texture. Returns the
/// material.
#[hook(addr = 0x5DA560, conv = cdecl, name = "CCustomCarEnvMapPipeline::CustomPipeMaterialSetup", expect = "56 8B 74 24 08 56 C7 46 10 00 00 00 00",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn custom_pipe_material_setup(m: GPtr<u8>, _data: u32) -> GPtr<u8> {
    let rp_material = RpMaterial::from(m);
    rp_material.surface_props().specular().write(0.0);
    if matfx_get_effects(m) == 2 {
        set_fx_env_texture_call(m, 0);
    }
    let mut flags = 0u32;
    let env = mat_slot(m, ENV_MAP_OFFSET.ptr().addr()).read();
    if env != 0 {
        let ep = GPtr::<u8>::from_addr(env as usize);
        if shininess_nonzero(ep) && rd::<u32>(ep, 8) != 0 {
            let tex = GPtr::<u8>::from_addr(rd::<u32>(ep, 8) as usize);
            flags = (rd::<u8>(tex, 0x10) == b'x') as u32 + 1;
        }
    }
    let spec = mat_slot(m, SPEC_MAP_OFFSET.ptr().addr()).read();
    if spec != 0 {
        let sp = GPtr::<u8>::from_addr(spec as usize);
        if rd::<f32>(sp, 0) != 0.0 && rd::<u32>(sp, 4) != 0 {
            flags |= 4;
        }
    }
    rp_material.surface_props().specular().bits().write((rp_material.surface_props().specular().bits().read() & !7) | flags);
    m
}

/// `CCustomCarEnvMapPipeline::CustomPipeAtomicSetup(atomic)` (0x5DA610; the material callback address
/// 0x5DA560 comes from the protection chunk 0x401B0C): every material set up, the atomic's pipeline
/// (+0x6C) = the car pipeline, pipeline id 0x53F2009A. Returns the atomic.
#[hook(addr = 0x5DA610, conv = cdecl, name = "CCustomCarEnvMapPipeline::CustomPipeAtomicSetup", expect = "56 8B 74 24 08 8B 46 18",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn custom_pipe_atomic_setup(atomic: GPtr<u8>) -> GPtr<u8> {
    let rp_atomic = RpAtomic::from(atomic);
    geometry_for_all_materials(GPtr::<u8>::from(rp_atomic.geometry().read()), 0x5DA560, GPtr::NULL);
    rp_atomic.pipeline().bits().write(CAR_ENV_MAP_PIPE.get());
    set_pipeline_id(atomic, 0x53F2_009A);
    atomic
}

/// `CCarFXRenderer::CustomCarPipeAtomicSetup(atomic)` (0x5D5B20): `jmp CustomPipeAtomicSetup`.
#[sa_core::native(addr = 0x5D5B20, conv = cdecl, name = "CCarFXRenderer::CustomCarPipeAtomicSetup")]
pub fn custom_car_pipe_atomic_setup(atomic: GPtr<u8>) -> GPtr<u8> {
    custom_pipe_atomic_setup_call(atomic)
}


use sa_core::bindings::vector_normalise;
use crate::custompipes::BUILDING_DN_PIPE;
use crate::custompipes::BUILDING_PIPE;
use crate::custompipes::CAR_ENV_MAP_PIPE;
use crate::custompipes::CAR_ENV_MAP_STATE;
use crate::rwplugins::ENV_MAT_POOL;
use sa_core::light::P_DIRECT;
orig! {
    /// `CCustomCarEnvMapPipeline::PreRenderUpdate()` (0x5D8870)
    fn env_map_pre_render_update_call() = cdecl 0x5D8870 => env_map_pre_render_update;
}

/// `CCustomCarEnvMapPipeline::PreRenderUpdate()` (0x5D8870, cdecl): `g_GameLight` zeroed (26 dwords); its direction
/// (+0x40) = the normalised at vector of `pDirect`'s frame matrix (frame +0x30, copied raw then `CVector::Normalise`);
/// type 3 (directional), diffuse (0.25, 0.25, 0.25, 1), ambient (0.75, 0.75, 0.75, 1), specular (0.65, 0.65, 0.65, 1),
/// range 1000, falloff 0, attenuation (1, 0, 0).
#[hook(addr = 0x5D8870, conv = cdecl, name = "CCustomCarEnvMapPipeline::PreRenderUpdate", expect = "83 EC 0C 33 C0 57 B9 1A 00 00 00",
       route = "L2", hazards = "none", recs = "grove-walk")]
pub fn env_map_pre_render_update() {
    let l = CAR_ENV_MAP_STATE.ptr().cast::<u8>();
    for i in 0..26 {
        wr::<u32>(l, 4 * i, 0);
    }
    let frame = rd::<GPtr<u8>>(P_DIRECT.ptr().cast::<GPtr<u8>>().read(), 4);
    let mut at = [rd::<u32>(frame, 0x30), rd::<u32>(frame, 0x34), rd::<u32>(frame, 0x38)];
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(GPtr::from_raw(at.as_mut_ptr()).cast()));
    for (i, w) in at.iter().enumerate() {
        wr::<u32>(l, 0x40 + 4 * i as isize, *w);
    }
    for (o, v) in [
        (0x00, 3u32),
        (0x04, 0x3E80_0000),
        (0x08, 0x3E80_0000),
        (0x0C, 0x3E80_0000),
        (0x10, 0x3F80_0000),
        (0x24, 0x3F40_0000),
        (0x28, 0x3F40_0000),
        (0x2C, 0x3F40_0000),
        (0x30, 0x3F80_0000),
        (0x14, 0x3F26_6666),
        (0x18, 0x3F26_6666),
        (0x1C, 0x3F26_6666),
        (0x20, 0x3F80_0000),
        (0x4C, 0x447A_0000),
        (0x50, 0),
        (0x54, 0x3F80_0000),
        (0x58, 0),
        (0x5C, 0),
    ] {
        wr::<u32>(l, o, v);
    }
}

/// `CCarFXRenderer::PreRenderUpdate()` (0x5D5B10): `jmp CCustomCarEnvMapPipeline::PreRenderUpdate`.
#[sa_core::native(addr = 0x5D5B10, conv = cdecl, name = "CCarFXRenderer::PreRenderUpdate")]
pub fn car_fx_pre_render_update() {
    env_map_pre_render_update_call();
}

/// `CCarFXRenderer::CustomCarPipeClumpSetup(clump)` (0x5D5B40): every atomic set up. Returns the clump.
#[hook(addr = 0x5D5B40, conv = cdecl, name = "CCarFXRenderer::CustomCarPipeClumpSetup", expect = "56 8B 74 24 08 6A 00 68 30 5B 5D 00",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn custom_car_pipe_clump_setup(clump: GPtr<u8>) -> GPtr<u8> {
    clump_for_all_atomics(clump, 0x5D5B30, GPtr::<u8>::addr(GPtr::NULL) as u32);
    clump
}

/// `CCarFXRenderer::SetCustomFXAtomicRenderPipelinesVMICB(atomic, data)` (0x5D5B60). Returns the atomic.
#[hook(addr = 0x5D5B60, conv = cdecl, name = "CCarFXRenderer::SetCustomFXAtomicRenderPipelinesVMICB", expect = "56 8B 74 24 08 56 E8 A5 4A 00 00",
       route = "L2", hazards = "heap-writes")]
pub fn set_custom_fx_atomic_render_pipelines_vmi_cb(atomic: GPtr<u8>, _data: u32) -> GPtr<u8> {
    custom_pipe_atomic_setup_call(atomic);
    atomic
}

/// The env-map record duplication (0x5D9570, catalogued as `CCustomBuildingDNPipeline::SetFxEnvTexture`):
/// a slot still on the shared default record (0xC02D18) gets its own pool entry, a copy of the default
/// (NULL when the pool is full). Returns the slot's record.
#[hook(addr = 0x5D9570, conv = cdecl, name = "CCustomBuildingDNPipeline::SetFxEnvTexture", expect = "56 8B 74 24 08 8B 06 3D 18 2D C0 00",
       route = "L2", hazards = "heap-writes")]
pub fn env_record_own(slot: GPtr<u32>) -> u32 {
    let e = slot.read();
    if e != FAKE_ENV_MAP_MAT_DATA.ptr().addr() as u32 {
        return e;
    }
    let p = env_pool_new(GPtr::from_addr(ENV_MAT_POOL.ptr().cast::<u32>().read() as usize));
    slot.write(p.addr() as u32);
    if p.is_null() {
        return 0;
    }
    for o in [0, 4, 8] {
        wr::<u32>(p, o, g::<u32>((FAKE_ENV_MAP_MAT_DATA.ptr().addr() as u32) as usize + o as usize).read());
    }
    p.addr() as u32
}

/// The building pipelines' material setup (0x5D7120 DN, 0x5D7DB0 plain; identical bytes): +0x10 = 0; an
/// env-map MatFX material gets its own env record whose texture is the MatFX slot-0 texture (filtering
/// 2, addressing 0x11); flag 1 with an env record of non-zero shininess and a texture.
fn building_material_setup(m: GPtr<u8>) -> GPtr<u8> {
    let rp_material = RpMaterial::from(m);
    rp_material.surface_props().specular().write(0.0);
    if matfx_get_effects(m) == 2 {
        let e = env_record_own_call(mat_slot(m, ENV_MAP_OFFSET.ptr().addr()));
        if e != 0 {
            let t = rd::<u32>(GPtr::from_addr(mat_slot(m, MATFX_OFFSET).read() as usize), 4);
            wr::<u32>(GPtr::from_addr(e as usize), 8, t);
            if t != 0 {
                wr::<u8>(GPtr::from_addr(t as usize), 0x51, 0x11);
                wr::<u8>(GPtr::from_addr(t as usize), 0x50, 2);
            }
        }
    }
    let env = mat_slot(m, ENV_MAP_OFFSET.ptr().addr()).read();
    let mut flags = 0;
    if env != 0 {
        let ep = GPtr::<u8>::from_addr(env as usize);
        if shininess_nonzero(ep) && rd::<u32>(ep, 8) != 0 {
            flags = 1;
        }
    }
    rp_material.surface_props().specular().bits().write((rp_material.surface_props().specular().bits().read() & !7) | flags);
    m
}

/// `CCustomBuildingDNPipeline::CustomPipeMaterialSetup(material, data)` (0x5D7120).
#[hook(addr = 0x5D7120, conv = cdecl, name = "CCustomBuildingDNPipeline::CustomPipeMaterialSetup", expect = "56 8B 74 24 08 56 C7 46 10 00 00 00 00 E8 0E B0 23 00",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn building_dn_material_setup(m: GPtr<u8>, _data: u32) -> GPtr<u8> {
    building_material_setup(m)
}

/// `CCustomBuildingPipeline::CustomPipeMaterialSetup(material, data)` (0x5D7DB0).
#[hook(addr = 0x5D7DB0, conv = cdecl, name = "CCustomBuildingPipeline::CustomPipeMaterialSetup", expect = "56 8B 74 24 08 56 C7 46 10 00 00 00 00 E8 7E A3 23 00",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn building_plain_material_setup(m: GPtr<u8>, _data: u32) -> GPtr<u8> {
    building_material_setup(m)
}

/// `CCustomBuildingDNPipeline::CustomPipeAtomicSetup(atomic)` (0x5D71C0): materials set up, geometry
/// usage flag 8, the DN pipeline (+0x6C = `[0xC02C1C]`), pipeline id 0x53F20098. Returns the atomic.
#[hook(addr = 0x5D71C0, conv = cdecl, name = "CCustomBuildingDNPipeline::CustomPipeAtomicSetup", expect = "56 8B 74 24 08 57 8B 7E 18",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn building_dn_atomic_setup(atomic: GPtr<u8>) -> GPtr<u8> {
    let rp_atomic = RpAtomic::from(atomic);
    let geom = GPtr::<u8>::from(rp_atomic.geometry().read());
    geometry_for_all_materials(geom, 0x5D7120, GPtr::NULL);
    geometry_set_usage_flags(geom, 8);
    rp_atomic.pipeline().bits().write(BUILDING_DN_PIPE.get());
    set_pipeline_id(atomic, 0x53F2_0098);
    atomic
}

/// `CCustomBuildingPipeline::CustomPipeAtomicSetup(atomic)` (0x5D7E50): materials set up, the building
/// pipeline (`[0xC02C68]`), pipeline id 0x53F2009C. Returns the atomic.
#[hook(addr = 0x5D7E50, conv = cdecl, name = "CCustomBuildingPipeline::CustomPipeAtomicSetup", expect = "56 8B 74 24 08 8B 46 18 6A 00",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn building_atomic_setup(atomic: GPtr<u8>) -> GPtr<u8> {
    let rp_atomic = RpAtomic::from(atomic);
    geometry_for_all_materials(GPtr::<u8>::from(rp_atomic.geometry().read()), 0x5D7DB0, GPtr::NULL);
    rp_atomic.pipeline().bits().write(BUILDING_PIPE.get());
    set_pipeline_id(atomic, 0x53F2_009C);
    atomic
}

/// `CCustomBuildingRenderer::AtomicSetup(atomic)` (0x5D7F00): the DN pipeline for a geometry with night
/// colours and a non-zero +0x30 word, else the plain building pipeline.
#[hook(addr = 0x5D7F00, conv = cdecl, name = "CCustomBuildingRenderer::AtomicSetup", expect = "56 57 8B 7C 24 0C 8B 77 18",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn building_renderer_atomic_setup(atomic: GPtr<u8>) -> GPtr<u8> {
    let rp_atomic = RpAtomic::from(atomic);
    let geom = GPtr::<u8>::from(rp_atomic.geometry().read());
    if get_extra_vert_colour_ptr(geom) != 0 && RpGeometry::from(geom).pre_lit_lum().bits().read() != 0 {
        dn_atomic_setup_call(atomic)
    } else {
        building_atomic_setup_call(atomic)
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_ENV_MAP_PRE_RENDER_UPDATE,
    HOOK_ENV_RECORD_OWN,
    HOOK_BUILDING_DN_MATERIAL_SETUP,
    HOOK_BUILDING_PLAIN_MATERIAL_SETUP,
    HOOK_BUILDING_DN_ATOMIC_SETUP,
    HOOK_BUILDING_ATOMIC_SETUP,
    HOOK_BUILDING_RENDERER_ATOMIC_SETUP,
    HOOK_SET_FX_ENV_TEXTURE,
    HOOK_CUSTOM_PIPE_MATERIAL_SETUP,
    HOOK_CUSTOM_PIPE_ATOMIC_SETUP,
    HOOK_CUSTOM_CAR_PIPE_CLUMP_SETUP,
    HOOK_SET_CUSTOM_FX_ATOMIC_RENDER_PIPELINES_VMI_CB,
];

/// Phase B natives of this module.
pub const NATIVES: &[sa_core::abi::NativeReg] = &[NATIVE_CUSTOM_CAR_PIPE_ATOMIC_SETUP, NATIVE_CAR_FX_PRE_RENDER_UPDATE];

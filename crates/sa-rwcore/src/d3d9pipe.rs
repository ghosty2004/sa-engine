//! PORT-RW-4 module `d3d9pipe`: the D3D9 atomic all-in-one pipeline node and its default lighting and
//! render callbacks, the callback setters / getters and the clipping helper (see docs/arch/rw-port.md,
//! PORT-RW-4). Ported from the 1.0 US bytes (0x756D90..0x7578B7).
//!
//! Resource entry (`RwResEntry` 0x18 + RxD3D9ResEntryHeader): +0x18 serial, +0x1C numMeshes, +0x20 index
//! buffer, +0x24 primitive type, +0x28 two vertex streams (0x10 each), +0x48 useOffsets, +0x4C vertex
//! declaration, meshes (RxD3D9InstanceData, 0x24) from +0x58: +0 numIndex, +4 minVert, +8 material,
//! +0xC vertexAlpha, +0x10 vertex shader, +0x14 baseIndex, +0x18 numVertices, +0x1C startIndex,
//! +0x20 numPrimitives. Callbacks (node private data): +0 instance, +4 reinstance, +8 lighting, +0xC render.

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::view::View;
use sa_core::{hook, orig};

use crate::d3d9_skin_node::row_normalised;
use crate::memory::use_res_entry;

use sa_core::view::Field;
use sa_core::views::{RpAtomic, RpGeometry, RpMaterial, RwLlLink, RwMatrix, RwSphere, RwV3d};

use crate::common::{element, p8, rw_globals, x};
use crate::d3d9_skin_node::{header_of, instances};
use crate::d3d9light::ambient_saturated;
use crate::views::{
    RpLight, RpLightTie, RpTie, RpWorld, RpWorldSector, RwResEntry, RxD3D9InstanceData, RxD3D9InstanceNodeData,
    RxD3D9ResEntryHeader, RxPipelineNode, RxPipelineNodeParam,
};
use crate::d3d9dev::{LAST_FVF, LAST_INDEX_BUFFER, LAST_PIXEL_SHADER, LAST_VERTEX_DECLARATION, LAST_VERTEX_SHADER};
use crate::d3d9state::device;


pub use crate::bindings::d3d9_instance;
pub use crate::bindings::flush_cache;
pub use crate::bindings::light_local_enable;
pub use crate::bindings::lights_enable;
pub use crate::bindings::set_render_state;
pub use crate::bindings::set_transform_world;
pub use crate::bindings::set_tss;
pub use crate::bindings::frame_get_ltm;
pub use crate::bindings::atomic_get_world_bounding_sphere;
pub use crate::bindings::resources_free_res_entry as res_free;
pub use crate::bindings::get_render_state;
pub use crate::bindings::set_streams;
pub use crate::bindings::set_surface_properties;
pub use crate::bindings::set_texture;
pub use crate::bindings::vertex_alpha_enable;
orig! {
    /// `IDirect3DDevice9::SetPixelShader` (+0x1AC)
    pub fn dev_set_pixel_shader(dev: GPtr<u8>, ps: u32) -> i32 = stdcall vslot 0x1AC => unported;
    /// `IDirect3DDevice9::SetIndices` (+0x1A0)
    pub fn dev_set_indices(dev: GPtr<u8>, ib: u32) -> i32 = stdcall vslot 0x1A0 => unported;
    /// `IDirect3DDevice9::SetVertexDeclaration` (+0x15C)
    pub fn dev_set_vertex_declaration(dev: GPtr<u8>, decl: u32) -> i32 = stdcall vslot 0x15C => unported;
    /// `IDirect3DDevice9::SetVertexShader` (+0x170)
    pub fn dev_set_vertex_shader(dev: GPtr<u8>, vs: u32) -> i32 = stdcall vslot 0x170 => unported;
    /// `IDirect3DDevice9::DrawPrimitive` (+0x144)
    pub fn dev_draw_primitive(dev: GPtr<u8>, prim: u32, start: u32, count: u32) -> i32 = stdcall vslot 0x144 => unported;
    /// `IDirect3DDevice9::DrawIndexedPrimitive` (+0x148)
    pub fn dev_draw_indexed_primitive(dev: GPtr<u8>, prim: u32, base: u32, min: u32, num: u32, start: u32, count: u32) -> i32 = stdcall vslot 0x148 => unported;
    /// `RwD3D9CameraIsSphereFullyInsideFrustum(camera, sphere)` (0x7FAD30)
    pub fn sphere_inside(camera: GPtr<u8>, sphere: GPtr<u8>) -> u32 = cdecl 0x7FAD30 => crate::d3d9dev::camera_is_sphere_fully_inside_frustum;
    /// `RwD3D9CameraIsBBoxFullyInsideFrustum(camera, bbox)` (0x7FAD90)
    pub fn bbox_inside(camera: GPtr<u8>, bbox: GPtr<u8>) -> u32 = cdecl 0x7FAD90 => crate::d3d9dev::camera_is_bbox_fully_inside_frustum;
    /// `_rwD3D9RenderStateIsVertexAlphaEnable()` (0x7FE190)
    pub fn is_vertex_alpha_enable() -> u32 = cdecl 0x7FE190 => crate::d3d9state::rs_is_vertex_alpha_enable;
    /// `_rwD3D9RasterHasAlpha(texture)` (0x4C9EA0, called with the material's texture)
    pub fn raster_has_alpha(t: GPtr<u8>) -> u32 = cdecl 0x4C9EA0 => unported;
    /// `_rwD3D9LightDirectionalEnable(light)` (0x756260)
    pub fn light_directional_enable(l: GPtr<u8>) -> u32 = cdecl 0x756260 => unported;
    /// The reinstance callback `(object, resEntry, instanceCb)` through its stored pointer
    pub fn call_reinstance_cb(f: u32, obj: u32, e: u32, inst: u32) -> u32 = cdecl dyn => unported;
    /// The lighting callback `(object)` through its stored pointer
    pub fn call_lighting_cb(f: u32, obj: u32) = cdecl dyn => unported;
    /// The render callback `(resEntry, object, type, flags)` through its stored pointer
    pub fn call_render_cb(f: u32, e: u32, obj: u32, ty: u32, flags: u32) = cdecl dyn => unported;
}


/// The current camera (`RwGlobals` +0).
fn current_camera() -> GPtr<u8> {
    p8(rw_globals().cur_camera().bits().read())
}

/// CLIPPING = "not fully inside the frustum" (the atomic's world sphere, or the sector's bbox at +0x60).
fn clip_value(object: GPtr<u8>, ty: u32) -> u32 {
    let cam = current_camera();
    let inside = if ty == 1 {
        sphere_inside(cam, atomic_get_world_bounding_sphere(object))
    } else {
        bbox_inside(cam, RpWorldSector::from(object).tight_bounding_box().ptr())
    };
    (inside == 0) as u32
}

/// `_rwD3D9EnableClippingIfNeeded` (0x756D90): `RwD3D9SetRenderState(CLIPPING, ...)` (a tail jump that
/// reuses the argument slots in the original: not reproduced).
#[hook(addr = 0x756D90, conv = cdecl, name = "_rwD3D9EnableClippingIfNeeded", expect = "A1 24 7B C9 00 56")]
pub fn enable_clipping_if_needed(object: GPtr<u8>, ty: u32) {
    set_render_state(0x88, clip_value(object, ty));
}

/// Draws one mesh of a resource entry (flush first; indexed when the entry has an index buffer).
fn draw_mesh(h: RxD3D9ResEntryHeader, m: RxD3D9InstanceData) {
    flush_cache();
    if h.index_buffer().read() != 0 {
        dev_draw_indexed_primitive(
            device(),
            h.prim_type().read(),
            m.base_index().read(),
            0,
            m.num_vertices().read() as u32,
            m.start_index().read(),
            m.num_primitives().read(),
        );
    } else {
        dev_draw_primitive(device(), h.prim_type().read(), m.base_index().read(), m.num_primitives().read());
    }
}

/// The mesh's vertex shader through the cache (direct `SetVertexShader`, no result check).
fn mesh_vertex_shader(m: RxD3D9InstanceData) {
    let vs = m.vertex_shader().read();
    if LAST_VERTEX_SHADER.get() != vs {
        LAST_VERTEX_SHADER.set(vs);
        dev_set_vertex_shader(device(), vs);
    }
}

/// `_rxD3D9DefaultRenderCallback` (0x756DF0): pixel shader off, clipping, index buffer / streams /
/// declaration, then per mesh: unlit and not prelit, a black TFACTOR render with flat shading (texture
/// alpha kept for textured meshes); otherwise vertex alpha, surface properties or TFACTOR modulation and
/// the texture stages by state, then the draw.
#[hook(addr = 0x756DF0, conv = cdecl, name = "_rxD3D9DefaultRenderCallback", expect = "A1 4C 24 8E 00 83 EC 08")]
pub fn default_render_callback(hdr: GPtr<u8>, object: GPtr<u8>, ty: u32, flags: u32) {
    if LAST_PIXEL_SHADER.get() != 0 {
        LAST_PIXEL_SHADER.set(0);
        dev_set_pixel_shader(device(), 0);
    }
    // only the low byte of `type` is compared (`cmp al, 1`)
    set_render_state(0x88, clip_value(object, ty & 0xFF));
    let h = header_of(hdr);
    let ib = h.index_buffer().read();
    if ib != 0 && LAST_INDEX_BUFFER.get() != ib {
        LAST_INDEX_BUFFER.set(ib);
        dev_set_indices(device(), h.index_buffer().read());
    }
    set_streams(h.vertex_stream().at(0).ptr(), h.use_offsets().read());
    let decl = h.vertex_declaration().read();
    if LAST_VERTEX_DECLARATION.get() != decl {
        LAST_VERTEX_DECLARATION.set(decl);
        LAST_FVF.set(0xFFFF_FFFF);
        dev_set_vertex_declaration(device(), h.vertex_declaration().read());
    }
    let mut lighting: u32 = 0;
    get_render_state(0x89, GPtr::from_raw(&mut lighting));
    let n = h.num_meshes().read();
    let material_of = |m: RxD3D9InstanceData| RpMaterial::from(p8(m.material().read()));
    if lighting == 0 && flags & 8 == 0 {
        let (mut dither, mut shade) = (0u32, 0u32);
        get_render_state(0x1A, GPtr::from_raw(&mut dither));
        get_render_state(9, GPtr::from_raw(&mut shade));
        vertex_alpha_enable(0);
        set_render_state(0x3C, 0xFF00_0000);
        set_render_state(0x1A, 0);
        set_render_state(9, 1);
        set_tss(0, 1, 3);
        set_tss(0, 2, 2);
        set_tss(0, 3, 3);
        set_tss(0, 4, 3);
        set_tss(0, 5, 2);
        set_tss(0, 6, 3);
        set_texture(GPtr::NULL, 0);
        let textured = flags & 0x84 != 0;
        let mut alpha_tex = false;
        for i in 0..n {
            let m = instances(h).offset(i as isize);
            let tex = p8(material_of(m).texture().bits().read());
            if textured && !tex.is_null() && raster_has_alpha(tex) != 0 {
                set_texture(p8(material_of(m).texture().bits().read()), 0);
                if !alpha_tex {
                    alpha_tex = true;
                    set_tss(0, 4, 4);
                }
            } else if alpha_tex {
                alpha_tex = false;
                set_tss(0, 4, 3);
                set_texture(GPtr::NULL, 0);
            }
            mesh_vertex_shader(m);
            draw_mesh(h, m);
        }
        set_render_state(0x1A, dither);
        set_render_state(9, shade);
        return;
    }
    let mut va = is_vertex_alpha_enable();
    let mut last: u32 = 0x8000_0000;
    if n == 0 {
        return;
    }
    for i in 0..n {
        let m = instances(h).offset(i as isize);
        let mat = material_of(m);
        let mut st: u32 = 0;
        if mat.color().alpha().read() == 0xFF && m.vertex_alpha().read() == 0 {
            if va != 0 {
                va = 0;
                vertex_alpha_enable(0);
            }
        } else if va == 0 {
            va = 1;
            vertex_alpha_enable(1);
        }
        if lighting != 0 {
            set_surface_properties(mat.surface_props().ptr(), mat.color().ptr(), flags);
        } else if flags & 0x40 != 0 && Field::<u32>::at(mat.color().ptr()).read() != 0xFFFF_FFFF {
            st = 2;
            let c = mat.color();
            let (r, g, b, a) =
                (u32::from(c.red().read()), u32::from(c.green().read()), u32::from(c.blue().read()), u32::from(c.alpha().read()));
            set_render_state(0x3C, (a << 24) | (r << 16) | (g << 8) | b);
        }
        let tex = p8(mat.texture().bits().read());
        if !tex.is_null() && flags & 0x84 != 0 {
            st |= 1;
            set_texture(tex, 0);
        } else {
            set_texture(GPtr::NULL, 0);
        }
        if st != last {
            if st & 1 != 0 {
                if last & 1 == 0 {
                    set_tss(0, 1, 4);
                    set_tss(0, 2, 2);
                    set_tss(0, 3, 0);
                    set_tss(0, 4, 4);
                    set_tss(0, 5, 2);
                    set_tss(0, 6, 0);
                }
                if st & 2 != 0 {
                    set_tss(1, 1, 4);
                    set_tss(1, 2, 1);
                    set_tss(1, 3, 3);
                    set_tss(1, 4, 4);
                    set_tss(1, 5, 1);
                    set_tss(1, 6, 3);
                } else if last == 3 {
                    set_tss(1, 1, 1);
                    set_tss(1, 4, 1);
                }
            } else {
                if st & 2 != 0 {
                    set_tss(0, 1, 4);
                    set_tss(0, 2, 0);
                    set_tss(0, 3, 3);
                    set_tss(0, 4, 4);
                    set_tss(0, 5, 0);
                    set_tss(0, 6, 3);
                } else {
                    set_tss(0, 1, 3);
                    set_tss(0, 3, 0);
                    set_tss(0, 4, 3);
                    set_tss(0, 6, 0);
                }
                if last == 3 {
                    set_tss(1, 1, 1);
                    set_tss(1, 4, 1);
                }
            }
            last = st;
        }
        mesh_vertex_shader(m);
        draw_mesh(h, m);
    }
    if last == 3 {
        set_tss(1, 1, 1);
        set_tss(1, 4, 1);
    }
}

/// The callback block of an all-in-one node (`node + 0x14`).
fn callbacks(node: GPtr<u8>) -> RxD3D9InstanceNodeData {
    RxD3D9InstanceNodeData::from(RxPipelineNode::from(node).private_data().read())
}

/// `RxD3D9AllInOneSetInstanceCallBack` (0x757380).
#[hook(addr = 0x757380, conv = cdecl, name = "RxD3D9AllInOneSetInstanceCallBack", expect = "8B 44 24 04 8B 54 24 08")]
pub fn set_instance_callback(node: GPtr<u8>, cb: u32) {
    callbacks(node).instance_callback().write(cb);
}

/// `RxD3D9AllInOneGetInstanceCallBack` (0x757390).
#[hook(addr = 0x757390, conv = cdecl, name = "RxD3D9AllInOneGetInstanceCallBack", expect = "8B 44 24 04 8B 48 14")]
pub fn get_instance_callback(node: GPtr<u8>) -> u32 {
    callbacks(node).instance_callback().read()
}

/// `RxD3D9AllInOneSetReinstanceCallBack` (0x7573A0).
#[hook(addr = 0x7573A0, conv = cdecl, name = "RxD3D9AllInOneSetReinstanceCallBack", expect = "8B 44 24 04 8B 54 24 08")]
pub fn set_reinstance_callback(node: GPtr<u8>, cb: u32) {
    callbacks(node).reinstance_callback().write(cb);
}

/// `RxD3D9AllInOneGetReinstanceCallBack` (0x7573B0).
#[hook(addr = 0x7573B0, conv = cdecl, name = "RxD3D9AllInOneGetReinstanceCallBack", expect = "8B 44 24 04 8B 48 14")]
pub fn get_reinstance_callback(node: GPtr<u8>) -> u32 {
    callbacks(node).reinstance_callback().read()
}

/// `RxD3D9AllInOneSetLightingCallBack` (0x7573C0).
#[hook(addr = 0x7573C0, conv = cdecl, name = "RxD3D9AllInOneSetLightingCallBack", expect = "8B 44 24 04 8B 54 24 08")]
pub fn set_lighting_callback(node: GPtr<u8>, cb: u32) {
    callbacks(node).lighting_callback().write(cb);
}

/// `RxD3D9AllInOneGetLightingCallBack` (0x7573D0).
#[hook(addr = 0x7573D0, conv = cdecl, name = "RxD3D9AllInOneGetLightingCallBack", expect = "8B 44 24 04 8B 48 14")]
pub fn get_lighting_callback(node: GPtr<u8>) -> u32 {
    callbacks(node).lighting_callback().read()
}

/// `RxD3D9AllInOneSetRenderCallBack` (0x7573E0).
#[hook(addr = 0x7573E0, conv = cdecl, name = "RxD3D9AllInOneSetRenderCallBack", expect = "8B 44 24 04 8B 54 24 08")]
pub fn set_render_callback(node: GPtr<u8>, cb: u32) {
    callbacks(node).render_callback().write(cb);
}

/// `RxD3D9AllInOneGetRenderCallBack` (0x7573F0).
#[hook(addr = 0x7573F0, conv = cdecl, name = "RxD3D9AllInOneGetRenderCallBack", expect = "8B 44 24 04 8B 48 14")]
pub fn get_render_callback(node: GPtr<u8>) -> u32 {
    callbacks(node).render_callback().read()
}

/// `_rxD3D9AtomicDefaultLightingCallback` (0x757400): with rpGEOMETRYLIGHT and a world: ambient sum of
/// the world's atomic-lighting lights (directional ones enabled when the geometry has normals), AMBIENT
/// render state; with normals, every local light of the atomic's sectors whose sphere reaches the atomic's
/// world sphere (`(r_l + r_a)^2 > d^2`, once per light frame). `_rwD3D9LightsEnable(any, 1)`.
#[hook(addr = 0x757400, conv = cdecl, name = "_rxD3D9AtomicDefaultLightingCallback", expect = "83 EC 08 53 55")]
pub fn atomic_default_lighting_callback(atomic: GPtr<u8>) {
    let rp_atomic = RpAtomic::from(atomic);
    let flags = RpGeometry::from(p8(rp_atomic.geometry().bits().read())).flags().read();
    let world = rw_globals().cur_world().bits().read();
    if flags & 0x20 == 0 || world == 0 {
        lights_enable(0, 1);
        return;
    }
    let ambient = ambient_saturated();
    for (i, v) in [0u32, 0, 0, 0x3F80_0000].into_iter().enumerate() {
        element::<Field<u32>>(ambient.ptr(), i).write(v);
    }
    let world = RpWorld::from(p8(rw_globals().cur_world().bits().read()));
    let mut any: u32 = 0;
    let end = world.directional_light_list().link().ptr();
    let mut link = p8(world.directional_light_list().link().next().bits().read());
    while link != end {
        let light = link.byte_add(-0x34);
        let rp_light = RpLight::from(light);
        if !light.is_null() && rp_light.object().object().flags().read() & 1 != 0 {
            if rp_light.object().object().sub_type().read() == 1 {
                if flags & 0x10 != 0 {
                    light_directional_enable(light);
                    any = 1;
                }
            } else {
                for k in 0..3 {
                    let a = element::<Field<f32>>(ambient.ptr(), k);
                    let c = element::<Field<f32>>(rp_light.color().ptr(), k);
                    a.write(x(a.read()).fadd_m(c.read()).to_f32());
                }
                any = 1;
            }
        }
        link = p8(RwLlLink::from(link).next().bits().read());
    }
    set_render_state(0x8B, if any != 0 { 0xFFFF_FFFF } else { 0 });
    if flags & 0x10 != 0 {
        let globals = rw_globals();
        globals.light_frame().write(globals.light_frame().read().wrapping_add(1));
        let ties_end = rp_atomic.ll_world_sectors_in_atomic().link().ptr();
        let mut tie = p8(rp_atomic.ll_world_sectors_in_atomic().link().next().bits().read());
        while tie != ties_end {
            let sector = RpWorldSector::from(p8(RpTie::from(tie.byte_add(-0xC)).world_sector().bits().read()));
            let lend = sector.lights_in_world_sector().link().ptr();
            let mut lt = p8(sector.lights_in_world_sector().link().next().bits().read());
            while lt != lend {
                let light = p8(RpLightTie::from(lt).light().bits().read());
                let frame_no = rw_globals().light_frame().read();
                let rp_light = RpLight::from(light);
                if !light.is_null() && rp_light.light_frame().read() != frame_no && rp_light.object().object().flags().read() & 1 != 0 {
                    rp_light.light_frame().write(frame_no);
                    let tied = RpLight::from(p8(RpLightTie::from(lt).light().bits().read()));
                    let pos = RwMatrix::from(frame_get_ltm(tied.object().object().parent().read())).pos().ptr();
                    let s = atomic_get_world_bounding_sphere(atomic);
                    let d = squared_distance(s, pos);
                    let light = p8(RpLightTie::from(lt).light().bits().read());
                    let r = x(RpLight::from(light).radius().read()).fadd_m(RwSphere::from(s).radius().read());
                    if !r.fmul(r).fcom(d).test_any(0x41) {
                        any |= light_local_enable(light);
                    }
                }
                lt = p8(RwLlLink::from(lt).next().bits().read());
            }
            tie = p8(RwLlLink::from(tie).next().bits().read());
        }
    }
    lights_enable(any, 1);
}

/// The squared distance between the centre of `sphere` and the point `pos` as the lighting callbacks compute
/// it on the x87 stack: `(dy*dy + dx*dx) + dz*dz`, unrounded.
pub(crate) fn squared_distance(sphere: GPtr<u8>, pos: GPtr<u8>) -> sa_math::x87::X87 {
    let (s, p) = (RwV3d::from(sphere), RwV3d::from(pos));
    let dx = x(s.x().read()).fsub_m(p.x().read());
    let dy = x(s.y().read()).fsub_m(p.y().read());
    let dz = x(s.z().read()).fsub_m(p.z().read());
    dy.fmul(dy).fadd(dx.fmul(dx)).fadd(dz.fmul(dz))
}

/// `_rwD3D9AtomicAllInOneNode` (0x7575F0): instances (or reuses, re-instancing a locked geometry) the
/// atomic's resource entry, then unless rpGEOMETRYNATIVEINSTANCE: lighting callback, world transform,
/// NORMALIZENORMALS when lit and a row of the non-orthonormal LTM is not unit length, render callback.
/// Returns 1, or 0 when instancing / reinstancing fails.
#[hook(addr = 0x7575F0, conv = cdecl, name = "_rwD3D9AtomicAllInOneNode", expect = "8B 44 24 08 83 EC 0C")]
#[allow(clippy::needless_late_init)]
pub fn atomic_all_in_one_node(node: GPtr<u8>, params: GPtr<u8>) -> u32 {
    let cbs = callbacks(node);
    let atomic = RxPipelineNodeParam::from(params).data_param().read();
    let a = RpAtomic::from(atomic);
    let g = a.geometry().get();
    let geo = g.ptr();
    if g.num_vertices().read() <= 0 || g.mesh().get().num_meshes().read() == 0 {
        return 1;
    }
    let flags = g.flags().read();
    let res: GPtr<u8>;
    if flags & 0x100_0000 != 0 {
        res = g.rep_entry().read();
    } else {
        let single = g.num_morph_targets().read() == 1;
        let mut e = if single { g.rep_entry().read() } else { a.rep_entry().read() };
        let mut reuse = false;
        if !e.is_null() {
            let mesh = g.mesh().get();
            if header_of(e).serial_number().read() != mesh.serial_num().read() as u32 {
                res_free(e);
            } else {
                if g.locked_since_last_inst().read() != 0 || !single {
                    let re = cbs.reinstance_callback().read();
                    if re != 0 {
                        let ok = call_reinstance_cb(re, atomic.addr() as u32, e.addr() as u32, cbs.instance_callback().read());
                        if ok == 0 {
                            res_free(e);
                            return 0;
                        }
                    }
                    let interp = a.interpolator().flags();
                    interp.write(interp.read() & !1);
                    g.locked_since_last_inst().write(0);
                }
                reuse = true;
            }
        }
        if reuse {
            use_res_entry(RwResEntry::from(e));
        } else {
            let mesh = g.mesh().bits().read();
            let (owner, slot) = if g.num_morph_targets().read() == 1 {
                (geo, g.rep_entry().ptr())
            } else {
                (atomic, a.rep_entry().ptr())
            };
            e = d3d9_instance(atomic, owner, 1, slot, p8(mesh), cbs.instance_callback().read(), (flags >> 25) & 1);
            if e.is_null() {
                return 0;
            }
            g.locked_since_last_inst().write(0);
        }
        res = e;
    }
    if flags & 0x200_0000 != 0 {
        return 1;
    }
    let light_cb = cbs.lighting_callback().read();
    if light_cb != 0 {
        call_lighting_cb(light_cb, atomic.addr() as u32);
    }
    let ltm = RwMatrix::from(frame_get_ltm(a.object().object().parent().read()));
    set_transform_world(ltm.ptr());
    let mut lighting: u32 = 0;
    get_render_state(0x89, GPtr::from_raw(&mut lighting));
    let normalize = lighting != 0
        && ltm.flags().read() & 0x2_0001 == 0
        && !(row_normalised(ltm.right()) && row_normalised(ltm.up()) && row_normalised(ltm.forward()));
    set_render_state(0x8F, normalize as u32);
    let render_cb = cbs.render_callback().read();
    if render_cb != 0 {
        call_render_cb(render_cb, res.addr() as u32, atomic.addr() as u32, 1, flags);
    }
    1
}

/// `_rwD3D9AtomicAllInOnePipelineInit` (0x757890): the default callbacks (instance 0x7578C0, reinstance
/// 0x758270, lighting 0x757400, render 0x756DF0); returns 1.
#[hook(addr = 0x757890, conv = cdecl, name = "_rwD3D9AtomicAllInOnePipelineInit", expect = "8B 44 24 04 8B 40 14")]
pub fn atomic_all_in_one_pipeline_init(node: GPtr<u8>) -> u32 {
    let c = callbacks(node);
    c.instance_callback().write(0x7578C0);
    c.reinstance_callback().write(0x758270);
    c.lighting_callback().write(0x757400);
    c.render_callback().write(0x756DF0);
    1
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_ENABLE_CLIPPING_IF_NEEDED,
    HOOK_DEFAULT_RENDER_CALLBACK,
    HOOK_SET_INSTANCE_CALLBACK,
    HOOK_GET_INSTANCE_CALLBACK,
    HOOK_SET_REINSTANCE_CALLBACK,
    HOOK_GET_REINSTANCE_CALLBACK,
    HOOK_SET_LIGHTING_CALLBACK,
    HOOK_GET_LIGHTING_CALLBACK,
    HOOK_SET_RENDER_CALLBACK,
    HOOK_GET_RENDER_CALLBACK,
    HOOK_ATOMIC_DEFAULT_LIGHTING_CALLBACK,
    HOOK_ATOMIC_ALL_IN_ONE_NODE,
    HOOK_ATOMIC_ALL_IN_ONE_PIPELINE_INIT,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = &[];

//! The mods' mirror surfaces ([`sa_mod_host::data::Mirror`], `[data] mirrors`): each becomes a mirror zone of the
//! game's cull zones (`CCullZones::aMirrorAttributeZones`, after the game's own), so the game's own mirror code
//! (`CMirrors`) renders the reflection while the camera is in front of it. Unlike the game's mirrors, whose
//! reflection is the background of the whole frame (their rooms have nothing behind the mirror), a mod's surface
//! shows the reflection only on its rectangle, and the reflection leaves out what lies behind its plane:
//!
//! - while `CMirrors::BeforeMainRender` renders the reflection, the device clips to the mirror's plane;
//! - `CMirrors::RenderMirrorBuffer` before the scene is skipped;
//! - after the frame's `RenderScene` the surface is marked in the stencil buffer (depth tested, no colour), the
//!   game's `RenderMirrorBuffer` draws the reflection where the mark is, and the mark is cleared.

use std::cell::RefCell;

use sa_core::mem::GPtr;
use sa_core::orig::observe::{Observed, Phase, Raw};
use sa_mod_host::data::{dot, Mirror};
use sa_render::cullzones::{MIRROR_STRIDE, MIRROR_ZONES, MIRROR_ZONES_MAX, NUM_MIRROR_ZONES};

/// `CMirrors::BeforeMainRender()`: the reflection's pass.
pub const BEFORE_MAIN_RENDER: u32 = 0x727140;
/// `CMirrors::RenderMirrorBuffer()`: the reflection as the frame's background.
pub const RENDER_MIRROR_BUFFER: u32 = 0x726090;
/// `Game::RenderScene()`: the scene, in the reflection's pass and the frame's.
pub const RENDER_SCENE: u32 = 0x53DF40;
/// The functions watched while a mod has mirrors.
pub const WATCHED: [u32; 3] = [BEFORE_MAIN_RENDER, RENDER_MIRROR_BUFFER, RENDER_SCENE];

/// `CMirrors::TypeOfMirror` (0 none) and `CMirrors::bRenderingReflection`.
const TYPE_OF_MIRROR: usize = 0xC7C724;
const RENDERING_REFLECTION: usize = 0xC7C728;
/// `TheCamera.m_pMat` (its position at +0x30, or `TheCamera`'s placeable position when null).
const CAMERA_MATRIX: usize = 0xB6F03C;
const CAMERA_POSITION: usize = 0xB6F02C;

/// D3D9 render states (`D3DRS_*`) and values.
mod d3d {
    pub const STENCILENABLE: u32 = 52;
    pub const STENCILFAIL: u32 = 53;
    pub const STENCILZFAIL: u32 = 54;
    pub const STENCILPASS: u32 = 55;
    pub const STENCILFUNC: u32 = 56;
    pub const STENCILREF: u32 = 57;
    pub const STENCILMASK: u32 = 58;
    pub const STENCILWRITEMASK: u32 = 59;
    pub const COLORWRITEENABLE: u32 = 168;
    pub const KEEP: u32 = 1;
    pub const REPLACE: u32 = 3;
    pub const EQUAL: u32 = 3;
    pub const ALWAYS: u32 = 8;
}

/// RenderWare render states (`rwRENDERSTATE*`).
mod rw {
    pub const TEXTURERASTER: u32 = 1;
    pub const ZTESTENABLE: u32 = 6;
    pub const ZWRITEENABLE: u32 = 8;
    pub const VERTEXALPHAENABLE: u32 = 12;
    pub const FOGENABLE: u32 = 14;
    pub const CULLMODE: u32 = 20;
    /// `rwCULLMODECULLNONE`.
    pub const CULLNONE: u32 = 1;
}

/// How far behind its plane a mirror's reflection starts (metres): the wall it hangs on stays out.
const PLANE_OFFSET: f32 = 0.005;
/// How far in front of the surface its stencil mark is drawn (metres), above the wall behind it.
const SURFACE_OFFSET: f32 = 0.002;

/// An installed mirror.
#[derive(Clone, Copy)]
struct Installed {
    mirror: Mirror,
    /// Its plane: the game's quantised normal (`int8 / 100`) and `normal . x = v`.
    normal: [f32; 3],
    v: f32,
}

#[derive(Default)]
struct State {
    /// The first of the game's mirror zones that is a mod's.
    first: i32,
    mirrors: Vec<Installed>,
    /// The mirror of this frame (an index of `mirrors`), set while the game's mirror is one of them.
    active: Option<usize>,
    /// Inside the surface's own drawing of the reflection (not skipped).
    drawing: bool,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn camera_position() -> [f32; 3] {
    let m = GPtr::<GPtr<u8>>::from_addr(CAMERA_MATRIX).read();
    let p = if m.is_null() {
        GPtr::<u8>::from_addr(CAMERA_POSITION)
    } else {
        m.byte_add(0x30)
    };
    let f = |o: isize| p.byte_add(o).cast::<f32>().read();
    [f(0), f(4), f(8)]
}

/// Appends a mirror zone per surface after the game's own (call once the level's cull zones are loaded) and logs
/// what does not fit. The zone is the box (whole metres, the game's `CZoneDef`) around the surface and the space up
/// to its reach in front of it.
pub fn install(mirrors: Vec<(String, Mirror)>, log: &mut dyn FnMut(String)) {
    let first = NUM_MIRROR_ZONES.get();
    let mut installed = Vec::new();
    for (id, m) in mirrors {
        let count = NUM_MIRROR_ZONES.get();
        if count >= MIRROR_ZONES_MAX {
            log(format!(
                "mod {id}: mirror at {:?} left out: the game's {MIRROR_ZONES_MAX} mirror zones are in use",
                m.corner
            ));
            continue;
        }
        let n = m.normal();
        let q = n.map(|c| (c * 100.0).round() as i8);
        let normal = q.map(|c| f32::from(c) / 100.0);
        let v = dot(normal, m.corner);
        let corners = [m.corner, m.right, m.top, m.far_corner()];
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        for c in corners {
            for p in [
                c,
                [
                    c[0] + n[0] * m.reach,
                    c[1] + n[1] * m.reach,
                    c[2] + n[2] * m.reach,
                ],
            ] {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        // the camera's height above and below the surface
        lo[2] -= 1.5;
        hi[2] += 1.5;
        let (x0, y0, z0) = (lo[0].floor() as i16, lo[1].floor() as i16, lo[2].floor() as i16);
        let (x1, y1, z1) = (hi[0].ceil() as i16, hi[1].ceil() as i16, hi[2].ceil() as i16);
        let z = MIRROR_ZONES.ptr().cast::<u8>().byte_add(count as isize * MIRROR_STRIDE);
        let w16 = |o: isize, v: i16| z.byte_add(o).cast::<i16>().write(v);
        // CZoneDef: corner, vec1 (along x), vec2 (along y), min / max z
        w16(0, x0);
        w16(2, y0);
        w16(4, x1 - x0);
        w16(6, 0);
        w16(8, 0);
        w16(10, y1 - y0);
        w16(12, z0);
        w16(14, z1);
        z.byte_add(0x10).cast::<f32>().write(v);
        for (k, c) in q.iter().enumerate() {
            z.byte_add(0x14 + k as isize).cast::<i8>().write(*c);
        }
        z.byte_add(0x17).write(0);
        NUM_MIRROR_ZONES.set(count + 1);
        log(format!(
            "mod {id}: mirror zone {count}: surface at {:?} facing {normal:?}, camera area x {x0}..{x1} y {y0}..{y1} z {z0}..{z1}",
            m.corner
        ));
        installed.push(Installed { mirror: m, normal, v });
    }
    STATE.with_borrow_mut(|s| {
        s.first = first;
        s.mirrors = installed;
    });
}

/// The mod mirror the game's mirror of this frame is (the first zone that holds the camera), if any.
fn find_active(s: &State) -> Option<usize> {
    if s.mirrors.is_empty() || GPtr::<u32>::from_addr(TYPE_OF_MIRROR).read() == 0 {
        return None;
    }
    let c = camera_position();
    let z = sa_render::cullzones::find_mirror_attributes_for_coors(c[0], c[1], c[2]);
    if z.is_null() {
        return None;
    }
    let i = (z.addr() - MIRROR_ZONES.ptr().addr()) as isize / MIRROR_STRIDE - s.first as isize;
    usize::try_from(i).ok().filter(|&i| i < s.mirrors.len())
}

/// Clips what is drawn to the camera's side of mirror `m` (in world space, shaders too), or ends it.
fn clip_to(m: Option<&Installed>) {
    use sa_platform::gpu::D3d9Device;
    let plane = m.map(|m| {
        let side = if dot(m.normal, camera_position()) >= m.v {
            1.0
        } else {
            -1.0
        };
        [
            side * m.normal[0],
            side * m.normal[1],
            side * m.normal[2],
            -side * m.v - PLANE_OFFSET,
        ]
    });
    crate::d3d9::with_device(|d| d.set_world_clip_plane(plane));
}

/// Draws the surface of `m` (no texture, no colour) with the current stencil states.
fn draw_surface(m: &Installed) {
    let side = if dot(m.normal, camera_position()) >= m.v {
        1.0
    } else {
        -1.0
    };
    let off = m.normal.map(|c| c * side * SURFACE_OFFSET);
    let mm = &m.mirror;
    let corners = [mm.corner, mm.right, mm.far_corner(), mm.top];
    // RxObjSpace3DVertex: position, normal, colour, u, v (0x24 bytes)
    let mut verts = [0u32; 9 * 4];
    for (i, c) in corners.iter().enumerate() {
        for k in 0..3 {
            verts[9 * i + k] = (c[k] + off[k]).to_bits();
        }
        verts[9 * i + 6] = 0xFFFF_FFFF;
    }
    let mut indices: [u16; 6] = [0, 1, 2, 0, 2, 3];
    let vp: GPtr<u8> = GPtr::from_raw(verts.as_mut_ptr()).cast();
    if !sa_world::bindings::rw_im3d_transform(vp, 4, GPtr::NULL, 0).is_null() {
        sa_world::bindings::rw_im3d_render_indexed_primitive(
            3,
            GPtr::from_raw(indices.as_mut_ptr()).cast(),
            6,
        );
        sa_world::bindings::rw_im3d_end();
    }
}

/// Marks the surface of `m` in the stencil buffer (value 1 where it is visible), draws the reflection where the
/// mark is, and clears the mark.
fn draw_reflection(m: &Installed) {
    use sa_render::mvpa_render1::rw_render_state_set as rw_set;
    use sa_rwcore::d3d9state::set_render_state as d3d_set;
    rw_set(rw::TEXTURERASTER, 0);
    rw_set(rw::ZTESTENABLE, 1);
    rw_set(rw::ZWRITEENABLE, 0);
    rw_set(rw::VERTEXALPHAENABLE, 0);
    rw_set(rw::FOGENABLE, 0);
    rw_set(rw::CULLMODE, rw::CULLNONE);
    d3d_set(d3d::COLORWRITEENABLE, 0);
    d3d_set(d3d::STENCILENABLE, 1);
    d3d_set(d3d::STENCILFAIL, d3d::KEEP);
    d3d_set(d3d::STENCILZFAIL, d3d::KEEP);
    d3d_set(d3d::STENCILPASS, d3d::REPLACE);
    d3d_set(d3d::STENCILFUNC, d3d::ALWAYS);
    d3d_set(d3d::STENCILREF, 1);
    d3d_set(d3d::STENCILMASK, 0xFF);
    d3d_set(d3d::STENCILWRITEMASK, 0xFF);
    draw_surface(m);
    d3d_set(d3d::COLORWRITEENABLE, 0xF);
    d3d_set(d3d::STENCILPASS, d3d::KEEP);
    d3d_set(d3d::STENCILFUNC, d3d::EQUAL);
    STATE.with_borrow_mut(|s| s.drawing = true);
    sa_render::mirrors_render::render_mirror_buffer();
    STATE.with_borrow_mut(|s| s.drawing = false);
    // the same pixels pass the same depth test again: the mark goes back to 0
    rw_set(rw::TEXTURERASTER, 0);
    rw_set(rw::ZTESTENABLE, 1);
    rw_set(rw::ZWRITEENABLE, 0);
    d3d_set(d3d::COLORWRITEENABLE, 0);
    d3d_set(d3d::STENCILPASS, d3d::REPLACE);
    d3d_set(d3d::STENCILFUNC, d3d::ALWAYS);
    d3d_set(d3d::STENCILREF, 0);
    draw_surface(m);
    d3d_set(d3d::COLORWRITEENABLE, 0xF);
    d3d_set(d3d::STENCILENABLE, 0);
    rw_set(rw::ZWRITEENABLE, 1);
}

/// The mirrors' part of the observer of the watched functions ([`WATCHED`]).
pub fn observed(o: &mut Observed<'_>) {
    match (o.entry.addr, &o.phase) {
        (BEFORE_MAIN_RENDER, Phase::Before) => {
            let active = STATE.with_borrow_mut(|s| {
                let a = find_active(s);
                if a != s.active {
                    match a {
                        Some(i) => println!("sa-game: mods: mirror {i} reflects"),
                        None => println!("sa-game: mods: no mod mirror reflects"),
                    }
                }
                s.active = a;
                s.active
            });
            if let Some(m) = active.and_then(|i| STATE.with_borrow(|s| s.mirrors.get(i).copied())) {
                clip_to(Some(&m));
            }
        }
        (BEFORE_MAIN_RENDER, Phase::After) => {
            if STATE.with_borrow(|s| s.active.is_some()) {
                clip_to(None);
            }
        }
        (RENDER_MIRROR_BUFFER, Phase::Before) => {
            if STATE.with_borrow(|s| s.active.is_some() && !s.drawing) {
                o.skip(None::<Raw>);
            }
        }
        (RENDER_SCENE, Phase::After) => {
            if GPtr::<u8>::from_addr(RENDERING_REFLECTION).read() != 0 {
                return;
            }
            let active = STATE.with_borrow(|s| s.active.and_then(|i| s.mirrors.get(i).copied()));
            if let Some(m) = active {
                draw_reflection(&m);
            }
        }
        _ => {}
    }
}

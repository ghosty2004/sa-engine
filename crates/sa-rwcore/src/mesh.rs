//! MESHMODULE, build meshes and the bin-mesh stream reader (RpWorld, PORT-RW-1). Ported from the
//! 1.0 US bytes; `docs/re/specs/RW/RpMesh.md` is the reading aid.
//!
//! A mesh header is one malloc (hint 0x30502): `RpMeshHeader`, its `RpMesh`es, then the u16 indices.
//! Build meshes come from the freelist `[0xC926F0]`. RpWorld errors are `RwErrorSet({2, _rwerror(..)})`.
//!
//! `_rpMeshRead` keeps its loop counter in the `flags` slot of its stack header (not reproduced:
//! the header is a Rust local).

use sa_core::abi::HookReg;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};

use sa_core::view::View;
use sa_core::views::{RpGeometry, RpMesh, RpMeshHeader};

use crate::views::{RpBuildMesh, RpBuildMeshTriangle, RpMeshGlobals};

use crate::common::{module, p8, rw_error2, rw_error_set, rw_free, rw_malloc, rw_memory_alloc, rw_memory_free, rw_realloc, RwError};

sa_core::globals! {
    list MESH_GLOBALS;
    /// MESHMODULE's offset in `RwGlobals` and its open count
    static MESH_MODULE_OFFSET @ 0xC9B8C0: u32 = 0;
    static MESH_INSTANCES @ 0xC9B8C4: u32 = 0;
    /// The build-mesh freelist, shared by every engine instance
    static BUILD_MESH_FREE_LIST @ 0xC926F0: u32 = 0;
}

/// MESHMODULE.
#[inline(always)]
pub(crate) fn mesh_module() -> RpMeshGlobals {
    RpMeshGlobals::from(module(&MESH_MODULE_OFFSET))
}

const E_RW_NOMEM: u32 = 0x8000_0013;
const FLAG_NATIVE: u32 = 0x0100_0000;
/// The size of one build-mesh triangle.
pub(crate) const TRIANGLE_SIZE: u32 = RpBuildMeshTriangle::SIZE as u32;

use crate::bindings::material_list_get_material_call;
use crate::bindings::material_list_find_call;
use crate::bindings::rw_stream_write_int32;
use crate::bindings::read_int32 as rw_stream_read_int32_call;
use crate::bindings::free_list_create as rw_free_list_create;
use crate::bindings::free_list_destroy as rw_free_list_destroy;
orig! {
    /// `_rpMeshRead(stream, object, matList)` (0x758EC0)
    pub(crate) fn rp_mesh_read_call(s: GPtr<u8>, obj: GPtr<u8>, ml: GPtr<u8>) -> GPtr<u8> = cdecl 0x758EC0 => rp_mesh_read;
    /// A mesh callback `cb(mesh, header, data)` (`_rpMeshHeaderForAllMeshes`)
    fn call_mesh_cb(f: u32, m: GPtr<u8>, h: GPtr<u8>, data: u32) -> GPtr<u8> = cdecl dyn => unported;
}

/// `RwErrorSet({2, _rwerror(code, a)})`.
fn error2_p2(code: u32, a: u32) {
    let mut e = RwError { plugin_id: 2, error_code: 0 };
    e.error_code = rw_error2(code, a) as i32;
    rw_error_set(GPtr::from_raw(&mut e).cast());
}

fn build_mesh_free_list() -> GPtr<u8> {
    p8(BUILD_MESH_FREE_LIST.get())
}

/// `cb_BINMESHPLUGIN_RpGeometry_StreamRead(stream, len, geometry, offset, size)` (0x750DB0):
/// `geometry->mesh = _rpMeshRead(stream, geometry, &geometry->matList)` (an old mesh is overwritten,
/// not freed); stream when a mesh was read, else NULL.
#[hook(addr = 0x750DB0, conv = cdecl, name = "cb_BINMESHPLUGIN_RpGeometry_StreamRead", expect = "56 8B 74 24 10")]
pub fn bin_mesh_stream_read(s: GPtr<u8>, _len: i32, gm: GPtr<u8>, _offset: i32, _size: i32) -> GPtr<u8> {
    let geometry = RpGeometry::from(gm);
    let mesh = rp_mesh_read_call(s, gm, geometry.material_list().ptr());
    geometry.mesh().bits().write(mesh.addr() as u32);
    if mesh.is_null() {
        GPtr::NULL
    } else {
        s
    }
}

/// `_rpMeshHeaderCreate(size)` (0x758920): `malloc(size, 0x30502)`, uninitialised.
#[hook(addr = 0x758920, conv = cdecl, name = "_rpMeshHeaderCreate", expect = "8B 44 24 04 8B 0D 24 7B C9 00")]
pub fn rp_mesh_header_create(size: u32) -> GPtr<u8> {
    rw_malloc(size, 0x30502)
}

/// `_rpMeshClose(instance, offset, size)` (0x758940): the last close destroys and clears the build-mesh
/// freelist. Returns instance.
#[hook(addr = 0x758940, conv = cdecl, name = "_rpMeshClose", expect = "A1 C4 B8 C9 00")]
pub fn rp_mesh_close(instance: GPtr<u8>, _offset: u32, _size: u32) -> GPtr<u8> {
    let n = MESH_INSTANCES.get().wrapping_sub(1);
    MESH_INSTANCES.set(n);
    if n == 0 {
        let fl = build_mesh_free_list();
        if !fl.is_null() {
            rw_free_list_destroy(fl);
            BUILD_MESH_FREE_LIST.set(0);
        }
    }
    instance
}

/// `_rpMeshOpen(instance, offset, size)` (0x758970): the first open creates the build-mesh freelist
/// (0xC bytes, 0x32 per block, alignment 4, hint 0x40502; NULL -> NULL). Then serial number 1, the
/// count, and the flag/primitive tables (only the listed bytes are written).
#[hook(addr = 0x758970, conv = cdecl, name = "_rpMeshOpen", expect = "8B 44 24 08 A3 C0 B8 C9 00")]
pub fn rp_mesh_open(instance: GPtr<u8>, offset: u32, _size: u32) -> GPtr<u8> {
    MESH_MODULE_OFFSET.set(offset);
    if MESH_INSTANCES.get() == 0 {
        let fl = rw_free_list_create(RpBuildMesh::SIZE as u32, 0x32, 4, 0x40502);
        BUILD_MESH_FREE_LIST.set(fl.addr() as u32);
        if fl.is_null() {
            return GPtr::NULL;
        }
    }
    mesh_module().next_serial_num().write(1);
    MESH_INSTANCES.set(MESH_INSTANCES.get().wrapping_add(1));
    for (flags, prim) in [(0, 3u8), (1, 4), (2, 5), (4, 1), (8, 2), (0x10, 6)] {
        mesh_module().mesh_flag_to_prim_type().at(flags).write(prim);
    }
    for (prim, flags) in [(0, 4u8), (1, 8), (2, 0), (3, 1), (4, 2), (5, 0x10)] {
        mesh_module().prim_type_to_mesh_flag().at(prim).write(flags);
    }
    instance
}

/// `_rpBuildMeshCreate(bufferSize)` (0x758A90): from the build-mesh freelist (hint 0x30502; failure ->
/// error {2, E_RW_NOMEM(0xC)}, NULL); a triangle buffer of `bufferSize * 20` bytes (hint 0x1030502;
/// failure -> build mesh freed, error {2, E_RW_NOMEM(size)}, NULL) or none for 0.
#[hook(addr = 0x758A90, conv = cdecl, name = "_rpBuildMeshCreate", expect = "A1 F0 26 C9 00")]
pub fn rp_build_mesh_create(n: u32) -> GPtr<u8> {
    let bm = rw_memory_alloc(build_mesh_free_list(), 0x30502);
    if bm.is_null() {
        error2_p2(E_RW_NOMEM, RpBuildMesh::SIZE as u32);
        return GPtr::NULL;
    }
    let build = RpBuildMesh::from(bm);
    build.num_triangles().write(0);
    if n == 0 {
        build.mesh_triangles().clear();
        build.triangle_buffer_size().write(0);
        return bm;
    }
    let size = n.wrapping_mul(TRIANGLE_SIZE);
    let p = rw_malloc(size, 0x0103_0502);
    build.mesh_triangles().bits().write(p.addr() as u32);
    if p.is_null() {
        rw_memory_free(build_mesh_free_list(), bm);
        error2_p2(E_RW_NOMEM, size);
        return GPtr::NULL;
    }
    build.triangle_buffer_size().write(n);
    bm
}

/// `_rpBuildMeshDestroy(bm)` (0x758B80): frees the triangle buffer (cleared) and the build mesh.
/// Returns 1.
#[hook(addr = 0x758B80, conv = cdecl, name = "_rpBuildMeshDestroy", expect = "56 8B 74 24 08")]
pub fn rp_build_mesh_destroy(bm: GPtr<u8>) -> u32 {
    let build = RpBuildMesh::from(bm);
    let t = build.mesh_triangles().bits().read();
    if t != 0 {
        rw_free(p8(t));
        build.mesh_triangles().clear();
    }
    rw_memory_free(build_mesh_free_list(), bm);
    1
}

/// `_rpMeshDestroy(header)` (0x758BC0): frees the header unless its 16 bytes are all zero. Returns 1.
#[hook(addr = 0x758BC0, conv = cdecl, name = "_rpMeshDestroy", expect = "8B 44 24 04 83 38 00")]
pub fn rp_mesh_destroy(h: GPtr<u8>) -> u32 {
    let header = RpMeshHeader::from(h);
    let empty = header.flags().read() == 0
        && header.num_meshes().read() == 0
        && header.serial_num().read() == 0
        && header.total_indices_in_mesh().read() == 0
        && header.first_mesh_offset().read() == 0;
    if !empty {
        rw_free(h);
    }
    1
}

/// `_rpBuildMeshAddTriangle(bm, mat, v0, v1, v2, matIndex, texIndex, rasIndex, pipeIndex)` (0x758C00):
/// grows the buffer one entry at a time when full (realloc when the count is non-zero, else malloc;
/// hint 0x1030502; failure -> error {2, E_RW_NOMEM(size)}, NULL), stores the low 16 bits of the
/// indices. Returns bm.
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x758C00, conv = cdecl, name = "_rpBuildMeshAddTriangle", expect = "83 EC 08 56 8B 74 24 10")]
pub fn rp_build_mesh_add_triangle(bm: GPtr<u8>, mat: GPtr<u8>, v0: u32, v1: u32, v2: u32, mi: u32, ti: u32, ri: u32, pi: u32) -> GPtr<u8> {
    let build = RpBuildMesh::from(bm);
    let n = build.num_triangles().read();
    if n >= build.triangle_buffer_size().read() {
        let size = n.wrapping_add(1).wrapping_mul(TRIANGLE_SIZE);
        let p = if n != 0 {
            rw_realloc(p8(build.mesh_triangles().bits().read()), size, 0x0103_0502)
        } else {
            rw_malloc(size, 0x0103_0502)
        };
        if p.is_null() {
            error2_p2(E_RW_NOMEM, size);
            return GPtr::NULL;
        }
        build.mesh_triangles().bits().write(p.addr() as u32);
        build.triangle_buffer_size().write(build.num_triangles().read().wrapping_add(1));
    }
    let t = || {
        let base = build.mesh_triangles().bits().read();
        RpBuildMeshTriangle::from(p8(base.wrapping_add(build.num_triangles().read().wrapping_mul(TRIANGLE_SIZE))))
    };
    t().material().bits().write(mat.addr() as u32);
    t().vert_index().at(0).write(v0 as u16);
    t().vert_index().at(1).write(v1 as u16);
    t().vert_index().at(2).write(v2 as u16);
    t().mat_index().write(mi as u16);
    t().texture_index().write(ti as u16);
    t().raster_index().write(ri as u16);
    t().pipeline_index().write(pi as u16);
    build.num_triangles().write(build.num_triangles().read().wrapping_add(1));
    bm
}

/// `_rpMeshHeaderForAllMeshes(header, cb, data)` (0x758D30): `cb(mesh, header, data)` over the
/// `numMeshes` meshes from `header + 0x10 + firstMeshOffset` until it returns NULL. Returns header.
#[hook(addr = 0x758D30, conv = cdecl, name = "_rpMeshHeaderForAllMeshes", expect = "53 8B 5C 24 08")]
pub fn rp_mesh_header_for_all_meshes(h: GPtr<u8>, cb: u32, data: u32) -> GPtr<u8> {
    let header = RpMeshHeader::from(h);
    let mut n = header.num_meshes().read() as u32;
    let mut m = h.byte_add(header.first_mesh_offset().read() as i32 as isize + RpMeshHeader::SIZE as isize);
    while n != 0 {
        n -= 1;
        if call_mesh_cb(cb, m, h, data).is_null() {
            break;
        }
        m = m.byte_add(RpMesh::SIZE as isize);
    }
    h
}

/// `_rpMeshGetNextSerialNumber()` (0x7590E0): returns the MESHMODULE's u16 serial counter (`G +
/// [0xC9B8C0]` +0) and stores it + 1. The result is `mov ax, [..]`: EAX's upper half stays the
/// caller's (`ret = ax:entry`); ECX/EDX hold the module offset / global base, ESI is saved.
#[hook(addr = 0x7590E0, conv = reg("ret = ax:entry"), name = "_rpMeshGetNextSerialNumber",
       expect = "8B 0D C0 B8 C9 00",
       route = "L2", hazards = "ax-al-return", recs = "boot",
       note = "16-bit result with the caller's upper EAX (HARNESS-5 ax:entry)")]
pub fn rp_mesh_get_next_serial_number() -> u16 {
    let serial = mesh_module().next_serial_num();
    let n = serial.read();
    serial.write(n.wrapping_add(1));
    n
}

/// A geometry (type byte 8) or world sector (type 7) whose flags (+8) lack rpGEOMETRYNATIVE: its
/// mesh indices are streamed (the test of `_rpMeshRead`, `_rpMeshWrite` and `_rpMeshSize`).
pub fn non_native(o: GPtr<u8>) -> bool {
    let o = RpGeometry::from(o);
    let t = o.object().kind().read();
    (t == 8 || t == 7) && o.flags().read() & FLAG_NATIVE == 0
}

/// `_rpMeshWrite(header, object, stream, matList)` (0x758D70): the 12-byte header `{flags, numMeshes,
/// totalIndices}`, then per mesh `{numIndices, matIndex}` (`_rpMaterialListFindMaterialIndex`, a
/// negative index written as 0) and, for non-native objects, the u16 indices widened to dwords in
/// chunks of up to 0x100 (`RwStreamWriteInt32` each). A failed write returns NULL, else the stream.
#[hook(addr = 0x758D70, conv = cdecl, name = "_rpMeshWrite", expect = "81 EC 18 04 00 00 53",
       route = "L2", hazards = "none")]
pub fn rp_mesh_write(h: GPtr<u8>, obj: GPtr<u8>, s: GPtr<u8>, ml: GPtr<u8>) -> GPtr<u8> {
    let header = RpMeshHeader::from(h);
    let mut hdr = [header.flags().read(), header.num_meshes().read() as u32, header.total_indices_in_mesh().read()];
    if rw_stream_write_int32(s, GPtr::from_raw(hdr.as_mut_ptr()).cast(), 0xC).is_null() {
        return GPtr::NULL;
    }
    let mut mesh: RpMesh = header.offset(1).downcast();
    let mut count = header.num_meshes().read() as u32;
    let mut buf = [0u32; 0x100];
    while count != 0 {
        count -= 1;
        let mut mh = [mesh.num_indices().read(), 0];
        mh[1] = material_list_find_call(ml, p8(mesh.material().bits().read())).max(0) as u32;
        if rw_stream_write_int32(s, GPtr::from_raw(mh.as_mut_ptr()).cast(), 8).is_null() {
            return GPtr::NULL;
        }
        if non_native(obj) {
            let mut remaining = mesh.num_indices().read();
            let mut idx = mesh.indices().read();
            while remaining > 0 {
                let chunk = remaining.min(0x100);
                for v in buf.iter_mut().take(chunk as usize) {
                    *v = idx.cast::<u16>().read() as u32;
                    idx = idx.byte_add(2);
                }
                if rw_stream_write_int32(s, GPtr::from_raw(buf.as_mut_ptr()).cast(), chunk * 4).is_null() {
                    return GPtr::NULL;
                }
                remaining -= chunk;
            }
        }
        mesh = mesh.offset(1);
    }
    s
}

/// `_rpMeshRead(stream, object, matList)` (0x758EC0): the 12-byte header (`flags, numMeshes,
/// totalIndices`), one block of `(numMeshes + 1) * 16` bytes plus `totalIndices * 2` for a non-native
/// geometry (type 8) or world (type 7) (hint 0x30502; NULL -> NULL), the module's next serial number,
/// then per mesh `{numIndices, matIndex}` (material without a new reference) and, for non-native
/// objects, the indices in chunks of up to 0x100 dwords stored as u16. Any short read returns NULL
/// (the header leaks, the serial number stays consumed).
#[hook(addr = 0x758EC0, conv = cdecl, name = "_rpMeshRead", expect = "8B 4C 24 04 81 EC 20 04 00 00")]
pub fn rp_mesh_read(s: GPtr<u8>, obj: GPtr<u8>, ml: GPtr<u8>) -> GPtr<u8> {
    let mut hdr = [0u32; 3];
    if rw_stream_read_int32_call(s, GPtr::from_raw(hdr.as_mut_ptr()).cast(), 0xC).is_null() {
        return GPtr::NULL;
    }
    let mut size = hdr[1].wrapping_add(1).wrapping_mul(16);
    if non_native(obj) {
        size = size.wrapping_add(hdr[2].wrapping_mul(2));
    }
    let h = rw_malloc(size, 0x30502);
    if h.is_null() {
        return GPtr::NULL;
    }
    let header = RpMeshHeader::from(h);
    header.flags().write(hdr[0]);
    header.num_meshes().write(hdr[1] as u16);
    let mut mesh: RpMesh = header.offset(1).downcast();
    let mut idx = mesh.ptr().byte_add(hdr[1].wrapping_mul(RpMesh::SIZE as u32) as i32 as isize);
    header.serial_num().write(mesh_module().next_serial_num().read());
    header.total_indices_in_mesh().write(hdr[2]);
    header.first_mesh_offset().write(0);
    mesh_module().next_serial_num().update(|n| n.wrapping_add(1));
    let mut count = header.num_meshes().read() as u32;
    let mut mh = [0u32; 2];
    let mut buf = [0u32; 0x100];
    let bp: GPtr<u8> = GPtr::from_raw(buf.as_mut_ptr()).cast();
    while count != 0 {
        count -= 1;
        if rw_stream_read_int32_call(s, GPtr::from_raw(mh.as_mut_ptr()).cast(), 8).is_null() {
            return GPtr::NULL;
        }
        mesh.num_indices().write(mh[0]);
        let mat = material_list_get_material_call(ml, mh[1] as i32);
        mesh.material().bits().write(mat.addr() as u32);
        mesh.indices().write(idx);
        if non_native(obj) {
            let mut remaining = mesh.num_indices().read();
            while remaining > 0 {
                let chunk = remaining.min(0x100);
                if rw_stream_read_int32_call(s, bp, chunk * 4).is_null() {
                    return GPtr::NULL;
                }
                remaining -= chunk;
                for k in 0..chunk as isize {
                    idx.cast::<u16>().write(bp.byte_add(k * 4).cast::<u16>().read());
                    idx = idx.byte_add(2);
                }
            }
        }
        mesh = mesh.offset(1);
    }
    h
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_BIN_MESH_STREAM_READ,
    HOOK_RP_MESH_HEADER_CREATE,
    HOOK_RP_MESH_CLOSE,
    HOOK_RP_MESH_OPEN,
    HOOK_RP_BUILD_MESH_CREATE,
    HOOK_RP_BUILD_MESH_DESTROY,
    HOOK_RP_MESH_DESTROY,
    HOOK_RP_BUILD_MESH_ADD_TRIANGLE,
    HOOK_RP_MESH_HEADER_FOR_ALL_MESHES,
    HOOK_RP_MESH_READ,
    HOOK_RP_MESH_WRITE,
    HOOK_RP_MESH_GET_NEXT_SERIAL_NUMBER,
];

/// Globals owned by this module.
pub const GLOBALS: &[GlobalDesc] = MESH_GLOBALS;

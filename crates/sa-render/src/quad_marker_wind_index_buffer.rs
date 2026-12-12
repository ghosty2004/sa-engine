//! Small render helpers SA:MP executes (batch `samp-render-2`; its `CPostEffects::DrawQuad` gave way to STD-15's `postfx_speed_fx`): `CCheckpoints::DeleteCP`,
//! `CWindModifiers::RegisterOne`, `D3DIndexDataBuffer::Resize` and `RwTexDictionaryFindHashNamedTexture`. Ported
//! from the 1.0 US bytes. Unverified (docs/verify/HOWTO.md).
#![allow(clippy::too_many_arguments)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{k, rd, wr};

use sa_core::bindings::crt_free_8214bd as operator_delete;
use sa_core::bindings::crt_new as operator_new;
orig! {
    /// `IUnknown::Release` (COM vtable slot 2, stdcall)
    fn com_release(obj: GPtr<u8>) -> u32 = stdcall vslot 0x8 => unported;
}

use sa_core::field::g as gp;
use sa_world::world::common::CAM_VECTOR;
use crate::views::D3dIndexDataBuffer;
use sa_core::views::Entity;

sa_core::globals! {
    list GLOBALS;
    /// `CWindModifiers::Number` (0xC81450) and `Array[16]` (0x14 each: position, +0xC and +0x10 the two other
    /// arguments) at 0xC81458; `TheCamera`'s matrix pointer 0xB6F03C and placement position 0xB6F02C.
    pub static WIND_NUMBER @ 0xC81450: i32 = 0;
}


/// `CCheckpoints::m_aCheckPtArray[32]` (0x38 each) at 0xC7F158: +0 type (word), +2 active flag, +4 id.
const CHECKPOINTS: usize = 0xC7_F158;

/// `CCheckpoints::DeleteCP(uint32 id, uint16 type)` (0x722FC0, cdecl): every active checkpoint with this id and
/// type (16-bit compare) is cleared: active := 0, the type word := 0x101, id := 0.
#[hook(addr = 0x722FC0, conv = cdecl, name = "CCheckpoints::DeleteCP", expect = "66 8B 54 24 08",
       route = "L2", hazards = "none", recs = "world-cheats")]
pub fn checkpoints_delete_cp(id: u32, ty: u32) {
    for i in 0..32 {
        let c = gp::<u8>(CHECKPOINTS + 0x38 * i);
        if rd::<u8>(c, 2) != 0 && rd::<u32>(c, 4) == id && rd::<u16>(c, 0) == ty as u16 {
            wr::<u8>(c, 2, 0);
            wr::<u16>(c, 0, 0x101);
            wr::<u32>(c, 4, 0);
        }
    }
}

const WIND_ARRAY: usize = 0xC8_1458;

/// `CWindModifiers::RegisterOne(CVector pos, int32 type, float power)` (0x72C8B0, cdecl): with fewer than 16
/// registered, the distance from the camera (`sqrt(dz*dz + dy*dy + dx*dx)` on the x87 stack, `fsqrt`) is compared with
/// 200.0f (0x858A48); only when it is below (ordered) the entry is appended.
#[hook(addr = 0x72C8B0, conv = cdecl, name = "CWindModifiers::RegisterOne", expect = "8B 0D 50 14 C8 00",
       route = "L2", hazards = "x87-transcendental", recs = "air-water",
       note = "FSQRT")]
pub fn wind_modifiers_register_one(px: f32, py: f32, pz: f32, ty: u32, power: u32) {
    let n = WIND_NUMBER.get();
    if n >= 0x10 {
        return;
    }
    let m = gp::<u32>(0xB6_F03C).read();
    let cam = if m != 0 { GPtr::<u8>::from_addr(m as usize + 0x30) } else { CAM_VECTOR.ptr().cast::<u8>() };
    let dx = X87::from_f32(px).fsub_m(rd::<f32>(cam, 0));
    let dy = X87::from_f32(py).fsub_m(rd::<f32>(cam, 4));
    let dz = X87::from_f32(pz).fsub_m(rd::<f32>(cam, 8));
    let d = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)).fsqrt();
    if d.fcom(X87::from_f32(k(0x4348_0000))).test_parity(5) {
        return;
    }
    let e = Entity::from(gp::<u8>(WIND_ARRAY + 0x14 * n as usize));
    wr::<f32>(e.into(), 0, px);
    e.placement().posn().x().write(py);
    e.placement().posn().y().write(pz);
    wr::<u32>(e.into(), 0xC, ty);
    wr::<u32>(e.into(), 0x10, power);
    WIND_NUMBER.set(n + 1);
}

#[hook]
impl D3dIndexDataBuffer {
    /// `D3DIndexDataBuffer::Resize(int32 size)` (0x730330, thiscall, `ret 4`): unless `size` is the capacity (+8): a
    /// new array of `size` pointers (`operator new`); the first `min(count, size)` stored buffers (+0x14 array, +0x10
    /// count, re-read per step) are copied; the ones from `size` to `count` are `Release`d; the old array is freed and
    /// replaced; capacity := `size` (the count is left as it was).
    #[hook(addr = 0x730330, conv = thiscall, name = "D3DIndexDataBuffer::Resize", expect = "53 8B 5C 24 08",
           route = "L2", hazards = "heap-writes", recs = "driving",
           note = "allocates and frees the CRT heap; releases COM index buffers")]
    pub fn resize(self, size: i32) {
        if size == (self.capcacity().read() as i32) {
            return;
        }
        let arr = GPtr::<u8>::cast::<u32>(operator_new((size as u32).wrapping_mul(4)));
        let mut i = 0i32;
        while i < (self.size().read() as i32) && i < size {
            arr.wrapping_index(i).write(rd::<GPtr<u32>>(self.into(), 0x14).wrapping_index(i).read());
            i += 1;
        }
        let mut j = size;
        while j < (self.size().read() as i32) {
            let ib = GPtr::<u8>::from_addr(rd::<GPtr<u32>>(self.into(), 0x14).wrapping_index(j).read() as usize);
            com_release(ib);
            j += 1;
        }
        operator_delete(GPtr::<u32>::cast::<u8>(rd::<GPtr<u32>>(self.into(), 0x14)));
        wr(self.into(), 0x14, arr);
        self.capcacity().write(size as u32);
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_CHECKPOINTS_DELETE_CP,
    HOOK_WIND_MODIFIERS_REGISTER_ONE,
    HOOK_D3D_INDEX_DATA_BUFFER_RESIZE,
];

//! Three `CPool<T>::New()` instances whose entries are 5-byte stubs into `.HOODLUM` (batch `mvpl-stream-1`):
//! `CPool<IplDef>` (0x34-byte slots), `CPool<ColDef>` (0x2C) and the stunt jump pool (0x44). Ported from the 1.0 US
//! bytes. Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;

use sa_core::pool::Pool;
use sa_core::view::View;

use crate::views::{ColDef, IplDef, StuntJump};

/// The shared body (thiscall). `firstFree` advances, stored at each step, to the next slot whose flag has bit 7
/// (free) set; reaching `size` (read once at entry) the first time stores 0 and goes on from slot 0, the second time
/// stores 0 and returns NULL. The found flag loses bit 7, then its low 7 bits (the id) are incremented
/// (`b ^ (((b + 1) ^ b) & 0x7F)`, two read-modify-writes as in the original); returns `objects + firstFree * SLOT`.
fn pool_new_bytes<V: View, const SLOT: usize>(this: GPtr<u8>) -> GPtr<u8> {
    let pool = Pool::<V, SLOT>::at(this);
    let size = pool.size().read();
    let mut wrapped = false;
    loop {
        let i = pool.first_free().read().wrapping_add(1);
        pool.first_free().write(i);
        if i == size {
            pool.first_free().write(0);
            if wrapped {
                return GPtr::NULL;
            }
            wrapped = true;
        }
        let i = pool.first_free().read();
        if pool.byte_map().read().byte_add(i as isize).read() & 0x80 != 0 {
            break;
        }
    }
    let f = pool.byte_map().read().byte_add(pool.first_free().read() as isize);
    f.write(f.read() & 0x7F);
    let f = pool.byte_map().read().byte_add(pool.first_free().read() as isize);
    let b = f.read();
    f.write(b ^ ((b.wrapping_add(1) ^ b) & 0x7F));
    let i = pool.first_free().read();
    pool.objects().read().byte_add(i.wrapping_mul(SLOT as i32) as isize)
}

/// `CPool<IplDef>::New()` (stub 0x4059B0 → 0x15654E0, thiscall): 0x34-byte slots; see [`pool_new_bytes`].
#[hook(addr = 0x4059b0, conv = thiscall, name = "thunk_FUN_015654e0", expect = "E9 2B FB 15 01",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "writes the pool's flag array (heap)")]
pub fn ipl_pool_new(this: GPtr<u8>) -> GPtr<u8> {
    pool_new_bytes::<IplDef, { IplDef::SIZE }>(this)
}

/// `CPool<ColDef>::New()` (stub 0x411030 → 0x156FBB0, thiscall): 0x2C-byte slots; see [`pool_new_bytes`].
#[hook(addr = 0x411030, conv = thiscall, name = "thunk_FUN_0156fbb0", expect = "E9 7B EB 15 01",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "writes the pool's flag array (heap)")]
pub fn col_pool_new(this: GPtr<u8>) -> GPtr<u8> {
    pool_new_bytes::<ColDef, { ColDef::SIZE }>(this)
}

/// The stunt jump pool's `New()` (stub 0x49C9E0 → 0x1566280, thiscall; `CStuntJumpManager::AddOne` / `Load`): 0x44-byte
/// slots; see [`pool_new_bytes`].
#[hook(addr = 0x49c9e0, conv = thiscall, name = "thunk_FUN_01566280", expect = "E9 9B 98 0C 01",
       route = "L2", hazards = "heap-writes", recs = "grove-walk",
       note = "writes the pool's flag array (heap)")]
pub fn stunt_jump_pool_new(this: GPtr<u8>) -> GPtr<u8> {
    pool_new_bytes::<StuntJump, { StuntJump::SIZE }>(this)
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_IPL_POOL_NEW, HOOK_COL_POOL_NEW, HOOK_STUNT_JUMP_POOL_NEW];

//! STD-7: `GetEventGlobalGroup` (batch `std7-ai-1`), ported from the 1.0 US bytes; unverified.
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

sa_core::globals! {
    list GLOBALS;
    /// `globalEvents`
    pub(crate) static EVENT_GLOBAL_GROUP @ 0xA9AF6C: GPtr<u8> = GPtr::NULL;
}

/// `CEventGlobalGroup` vtable
const VTABLE: u32 = 0x85AAB4;

use sa_core::bindings::crt_new as operator_new;

/// `GetEventGlobalGroup()` (0x4ABA50, cdecl): the singleton (0xA9AF6C); when null, a new 0x4C-byte object
/// (`operator new`; null stays null) with vtable 0x85AAB4, +4 = +8 = 0 and +0xC..+0x4C zeroed, stored and
/// returned.
#[hook(addr = 0x4ABA50, conv = cdecl, name = "RwHelper::GetEventGlobalGroup", expect = "A1 6C AF A9 00 85 C0",
       route = "L2", hazards = "heap-writes", recs = "grove-walk")]
pub fn get_event_global_group() -> GPtr<u8> {
    let cell = EVENT_GLOBAL_GROUP.ptr();
    let cur = cell.read();
    if !cur.is_null() {
        return cur;
    }
    let p = operator_new(0x4C);
    if !p.is_null() {
        wr::<u32>(p, 4, 0);
        wr::<u32>(p, 8, 0);
        for i in 0..16 {
            wr::<u32>(p, 0xC + i * 4, 0);
        }
        wr::<u32>(p, 0, VTABLE);
    }
    cell.write(p);
    p
}

pub const HOOKS: &[HookReg] = &[HOOK_GET_EVENT_GLOBAL_GROUP];

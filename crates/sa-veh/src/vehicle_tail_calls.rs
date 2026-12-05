//! The vehicle functions whose 1.0 US body only tail-jumps into the
//! automobile's: the monster truck and trailer destructors (vtable reset, then `~CAutomobile`) and the
//! quad bike's suspension virtuals. Ported from the bytes.

use crate::views::{MonsterTruck, Trailer};
use sa_core::abi::{HookReg, NativeReg};
use sa_core::mem::GPtr;
use sa_core::{hook, native, orig};


use crate::bindings::automobile_destructor as automobile_dtor;
use crate::bindings::automobile_reset_suspension;
use crate::bindings::automobile_process_suspension;
orig! {
}

#[hook]
impl MonsterTruck {
    #[hook(addr = 0x6C7D10, conv = thiscall, name = "CMonsterTruck::~CMonsterTruck", this = "CMonsterTruck",
           expect = "C7 01 D8 17 87 00",
           route = "L2", hazards = "heap-writes",
           note = "the original tail-jumps (jmp 0x6A61E0); destroys the vehicle's members")]
    pub fn dtor(self) {
        self.vtable().write(0x0087_17D8);
        automobile_dtor(self.into());
    }
}

#[hook]
impl Trailer {
    #[hook(addr = 0x6CED10, conv = thiscall, name = "CTrailer::~CTrailer", this = "CTrailer",
           expect = "C7 01 28 1C 87 00",
           route = "L2", hazards = "heap-writes",
           note = "the original tail-jumps (jmp 0x6A61E0); destroys the vehicle's members")]
    pub fn dtor(self) {
        self.vtable().write(0x0087_1C28);
        automobile_dtor(self.into());
    }
}

#[native(addr = 0x6CDCB0, conv = thiscall, name = "CQuadBike::ResetSuspension")]
pub fn quad_bike_reset_suspension(this: MonsterTruck) {
    automobile_reset_suspension(this.into());
}

#[native(addr = 0x6CE270, conv = thiscall, name = "CQuadBike::ProcessSuspension")]
pub fn quad_bike_process_suspension(this: GPtr<u8>) {
    automobile_process_suspension(this);
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_MONSTER_TRUCK_DTOR, HOOK_TRAILER_DTOR];

/// This module's natives.
pub const NATIVES: &[NativeReg] = &[NATIVE_QUAD_BIKE_RESET_SUSPENSION, NATIVE_QUAD_BIKE_PROCESS_SUSPENSION];

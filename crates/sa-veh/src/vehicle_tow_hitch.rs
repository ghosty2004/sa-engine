//! Tow hitch / tow bar positions, the trailer's tow link break and
//! the trailer / monster truck constructors. Ported from the 1.0 US bytes; gta-reversed as a reading
//! aid (the bytes win).

use crate::rdata::{MINUS_ONE_TWENTIETH_871C20};
use sa_core::rdata::{HALF};
use sa_world::views::{Vehicle};
use crate::views::{AutomobileFlags};
use sa_core::view::View;
use crate::views::{Automobile, MonsterTruck, Trailer};
use sa_world::views::{VehicleKind};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{model_info, rd, wr, x};

use sa_world::bindings::entity_clean_up_old_reference as clean_up_old_reference;
use sa_core::bindings::matrix_mul_vec;
use sa_world::bindings::audio_add_event;
use crate::bindings::automobile_ctor;
use sa_core::views::Vector;
orig! {
    fn monster_truck_setup_suspension_lines(v: GPtr<u8>) = thiscall 0x6C7FB0 => crate::views::MonsterTruck::setup_suspension_lines_port;
    fn trailer_setup_suspension_lines(v: GPtr<u8>) = thiscall 0x6CF1A0 => crate::trailer_susp::trailer_setup_suspension_lines;
}

/// Transformed by the vehicle's matrix (`CMatrix * CVector` into a temporary, then copied).
fn hitch(this: Automobile, out: GPtr<u8>, y: f32) {
    let vector = Vector::from(out);
    vector.x().write(0.0);
    vector.y().write(y);
    vector.z().write(x(HALF.get()).fsub_m(this.front_height_above_road().read()).to_f32());
    let mut tmp = [0u32; 3];
    let r = matrix_mul_vec(GPtr::from_raw(&mut tmp as *mut [u32; 3]).cast(), this.matrix().get().ptr(), out);
    for k in 0..3 {
        wr::<u32>(out, 4 * k, rd::<u32>(r, 4 * k));
    }
}

fn col_box(this: Automobile) -> GPtr<u8> {
    rd::<GPtr<u8>>(model_info(i32::from(this.model_index().read() as i16)), 0x14)
}

#[hook]
impl Automobile {
    /// False without the flag; else the point `(0, bbox.max.y - 0.5, 0.5 - height above road)` in
    /// world space, true.
    #[hook(addr = 0x6AF1D0, conv = thiscall, name = "CAutomobile::GetTowHitchPos", this = "CAutomobile",
           expect = "8A 44 24 08 83 EC 0C",
           route = "L2", hazards = "none")]
    pub fn get_tow_hitch_pos(self, out: GPtr<u8>, check: u8, _other: u32) -> u8 {
        if check == 0 {
            return 0;
        }
        let y = x(rd::<f32>(col_box(self), 0x10)).fsub_m(HALF.get()).to_f32();
        hitch(self, out, y);
        1
    }
}

#[hook]
impl Trailer {
    /// Without the flag only models 606/607 (the baggage trailers); the point `(0, bbox.min.y +
    /// 0.05, 0.5 - height above road)` in world space, true.
    #[hook(addr = 0x6CFD60, conv = thiscall, name = "CTrailer::GetTowBarPos", this = "CTrailer",
           expect = "8A 44 24 08 83 EC 0C",
           route = "L2", hazards = "none")]
    pub fn get_tow_bar_pos(self, out: GPtr<u8>, check: u8, _other: u32) -> u8 {
        let mi = self.model_index().read();
        if check == 0 && mi != 0x25E && mi != 0x25F {
            return 0;
        }
        let y = x(rd::<f32>(col_box(self.into()), 0x4)).fsub_m(MINUS_ONE_TWENTIETH_871C20.get()).to_f32();
        hitch(self.into(), out, y);
        1
    }

    #[hook(addr = 0x6CEFB0, conv = thiscall, name = "CTrailer::BreakTowLink", this = "CTrailer",
           expect = "56 57 8B F9 8B 87 C4 04 00 00",
           route = "L2", hazards = "heap-writes",
           note = "CleanUpOldReference edits the entities' reference lists")]
    pub fn break_tow_link(self) -> u8 {
        let tractor: Vehicle = self.towing_vehicle().get();
        if !tractor.is_null() {
            audio_add_event(tractor.ptr().byte_add(0x138), 0x72, 0.0);
        }
        let tractor: Vehicle = self.towing_vehicle().get();
        if !tractor.is_null() {
            let t = GPtr::<u8>::from(tractor.vehicle_being_towed().read());
            if !t.is_null() {
                clean_up_old_reference(t.into(), tractor.ptr().byte_add(0x4C8));
                self.towing_vehicle().get().vehicle_being_towed().clear();
            }
            clean_up_old_reference(GPtr::<u8>::from(self.towing_vehicle().read()).into(), self.ptr().byte_add(0x4C4));
            self.towing_vehicle().write(None);
        }
        let s = rd::<u8>(self.ptr(), 0x36);
        let st = s >> 3;
        if st != 10 && st != 11 {
            return 0;
        }
        wr::<u8>(self.ptr(), 0x36, (s & 7) | 0x20);
        1
    }
}

#[hook]
impl MonsterTruck {
    #[hook(addr = 0x6C8D60, conv = thiscall, name = "CMonsterTruck::Constructor", this = "CMonsterTruck",
           expect = "6A FF E9 DC 86 D3 FF",
           route = "L2", hazards = "entry-protection-read,heap-writes",
           note = "constructs into pool memory; the SEH frame and the entry's protection detour are not reproduced")]
    pub fn constructor(self, mi: u32, created_by: u32) -> GPtr<u8> {
        automobile_ctor(self.into(), (mi as i32) as u32, created_by, 0);
        self.vtable().write(0x0087_17D8);
        for k in 0..4 {
            wr::<u32>(self.ptr(), 0x988 + 4 * k, 0x3F80_0000);
        }
        monster_truck_setup_suspension_lines(self.into());
        self.automobile_flags().update(|f| f | AutomobileFlags::IS_MONSTER_TRUCK);
        self.sub_kind().write(VehicleKind::from_raw(1_i32));
        self.into()
    }
}

#[hook]
impl Trailer {
    #[hook(addr = 0x6D03A0, conv = thiscall, name = "CTrailer::Constructor", this = "CTrailer",
           expect = "6A FF E9 59 10 D3 FF",
           route = "L2", hazards = "heap-writes",
           note = "constructs into pool memory; the SEH frame and the entry's protection detour are not reproduced")]
    pub fn constructor(self, mi: u32, created_by: u32) -> GPtr<u8> {
        automobile_ctor(self.into(), (mi as i32) as u32, created_by, 0);
        for o in [0x9E0, 0x9E4, 0x9EC, 0x9F0] {
            wr::<u32>(self.ptr(), o, 0x3F80_0000);
        }
        self.vtable().write(0x0087_1C28);
        self.sub_kind().write(VehicleKind::from_raw(0xB_i32));
        let m = self.model_index().read();
        if m == 0x25E || m == 0x25F {
            self.trailer_towed_ratio().write(f32::from_bits(0xC47A_0000));
        }
        trailer_setup_suspension_lines(self.into());
        self.info().status().set(4);
        self.into()
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_AUTOMOBILE_GET_TOW_HITCH_POS,
    HOOK_TRAILER_GET_TOW_BAR_POS,
    HOOK_TRAILER_BREAK_TOW_LINK,
    HOOK_TRAILER_CONSTRUCTOR,
    HOOK_MONSTER_TRUCK_CONSTRUCTOR,
];

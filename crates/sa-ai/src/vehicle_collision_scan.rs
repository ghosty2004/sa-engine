//! `CVehiclePotentialCollisionScanner::ScanForVehiclePotentialCollisionEvents` (batch `mvpk-ai-4`): a walking ped about
//! to walk into the vehicle in front of it raises `CEventPotentialWalkIntoVehicle`. Ported from the 1.0 US bytes
//! (gta-reversed as a reading aid; the bytes win). Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;

use crate::bindings::dtor_4ae3c0 as event_walk_into_vehicle_dtor;
use crate::bindings::geometry_line_of_sight_clear;
use crate::bindings::intel_get_move_state_from_go_to_task;
use crate::bindings::task_is_go_to_task;
use sa_core::bindings::tm_get_simplest_active_task;
use sa_world::bindings::entity_get_col_model;
use sa_world::bindings::vector_magnitude_sqr as vector_squared_magnitude;
use crate::bindings::event_walk_into_vehicle_ctor;
use sa_core::bindings::vector_from_multiply;
use sa_world::views::PedFlags3;
use sa_core::rdata::MINUS_ONE;
use sa_core::rdata::FIVE_AT_86C8DC;
use sa_core::rdata::HALF_AT_86C8E0;
use sa_core::rdata::HALF_AT_86C8E8;

/// `CTimer::m_snTimeInMilliseconds` (0xB7CB84)
const TIMER_TIME_MS: usize = 0xB7CB84;

use sa_world::world::common::entity_pos;
use crate::views::EventGroup;
use crate::views::{PedIntelligence, VehiclePotentialCollisionScanner};
use sa_world::views::Ped;
use sa_core::view::View;

#[hook]
impl VehiclePotentialCollisionScanner {
    /// `CVehiclePotentialCollisionScanner::ScanForVehiclePotentialCollisionEvents(const CPed&, CEntity**, int32)` (0x603720,
    /// thiscall, `ret 0xC`; only the ped is used). x87 compares. The task timer (+0 start, +4 period, +8 set, +9 reset):
    /// unset → (now, 500), set; reset → start = now; not yet `now >= start + period` (unsigned) → nothing; else (now, 500).
    ///
    /// The ped's simplest active task must be a go-to task and its intelligence's nearest vehicle (+0x120) present. With
    /// `d = ped - vehicle` (f32), `m1 = FromMultiply(M, box min)`, `m2 = FromMultiply(M, box max)`, the vehicle's "at" row
    /// `a` and `s = -1.0 * a` (f32 per component): the ped lies between the two planes when `a · ped + -(a · m2)` (register)
    /// and `s · ped + f32(-(s · m1))` are both below 0.5. Then the radius `r` = 5.0 (10.0 for vehicle subtype +0x594 == 6);
    /// unless ped +0x474 bit 3, `|d|²` must be below `r²`; `GetIsLineOfSightClear(ped, task +0xC, vehicle, &dist)` (dist
    /// zeroed first) blocked with `dist` above 0.5 → a stack `CEventPotentialWalkIntoVehicle(vehicle, GetMoveStateFromGoToTask())`
    /// into the ped's event group. The original keeps `r` and `dist` in its own ped argument slot (popped by `ret 0xC`).
    #[hook(addr = 0x603720, conv = thiscall, name = "CVehiclePotentialCollisionScanner::ScanForVehiclePotentialCollisionEvents",
           expect = "64 A1 00 00 00 00", route = "L2", hazards = "stack-residue", recs = "grove-walk",
           note = "the event lives on the Rust stack; the ped argument slot holds floats (see doc)")]
    pub fn scan_for_vehicle_potential_collision_events(self, ped: Ped, _list: GPtr<u8>, _n: i32) {
        let now = || g::<u32>(TIMER_TIME_MS).read();
        if self.timer().started().read_raw() == 0 {
            self.timer().start_time().write(now());
            self.timer().started().write_raw(1);
            self.timer().interval().write(0x1f4);
        }
        if self.timer().stopped().read_raw() != 0 {
            self.timer().start_time().write(now());
            self.timer().stopped().write_raw(0);
        }
        let due = (self.timer().interval().read() as u32).wrapping_add(self.timer().start_time().read());
        let t = now();
        if t < due {
            return;
        }
        self.timer().start_time().write(t);
        self.timer().interval().write(0x1f4);
        self.timer().started().write_raw(1);
        let task = tm_get_simplest_active_task(ped.intelligence().read().byte_add(4));
        if task.is_null() || task_is_go_to_task(task) == 0 {
            return;
        }
        let veh = PedIntelligence::from(ped.intelligence().read()).vehicle_scanner().closest_entity_in_range().get();
        if veh.is_null() {
            return;
        }
        let (vp, pp) = (entity_pos(veh.into()), entity_pos(ped.into()));
        let mut d = [
            x(rd::<f32>(pp, 0)).fsub_m(rd::<f32>(vp, 0)).to_f32(),
            x(rd::<f32>(pp, 4)).fsub_m(rd::<f32>(vp, 4)).to_f32(),
            x(rd::<f32>(pp, 8)).fsub_m(rd::<f32>(vp, 8)).to_f32(),
        ];
        let col = entity_get_col_model(veh.into());
        let m = veh.matrix().get();
        let mut m1 = [0f32; 3];
        vector_from_multiply(GPtr::from_raw(m1.as_mut_ptr()).cast(), m.into(), col);
        let mut m2 = [0f32; 3];
        vector_from_multiply(GPtr::from_raw(m2.as_mut_ptr()).cast(), m.into(), col.byte_add(0xC));
        let a = [m.up().x().read(), m.up().y().read(), m.up().z().read()];
        let neg = MINUS_ONE.get();
        let big_a = x(a[2]).fmul_m(m2[2]).fadd(x(a[1]).fmul_m(m2[1])).fadd(x(a[0]).fmul_m(m2[0])).fchs();
        let s = [x(a[0]).fmul_m(neg).to_f32(), x(a[1]).fmul_m(neg).to_f32(), x(a[2]).fmul_m(neg).to_f32()];
        let big_b = x(m1[1]).fmul_m(s[1]).fadd(x(m1[2]).fmul_m(s[2])).fadd(x(s[0]).fmul_m(m1[0])).fchs().to_f32();
        let half = x(HALF_AT_86C8E8.get());
        let pp = entity_pos(ped.into());
        let first = x(a[2]).fmul_m(rd::<f32>(pp, 8)).fadd(x(a[1]).fmul_m(rd::<f32>(pp, 4))).fadd(x(a[0]).fmul_m(rd::<f32>(pp, 0))).fadd(big_a);
        let inside = !first.fcom(half).test_parity(5) && {
            let pp = entity_pos(ped.into());
            let second = x(s[1]).fmul_m(rd::<f32>(pp, 4)).fadd(x(s[2]).fmul_m(rd::<f32>(pp, 8))).fadd(x(s[0]).fmul_m(rd::<f32>(pp, 0))).fadd_m(big_b);
            !second.fcom(half).test_parity(5)
        };
        let r = if rd::<u32>(veh.ptr(), 0x594) == 6 { x(FIVE_AT_86C8DC.get()).fdouble().to_f32() } else { FIVE_AT_86C8DC.get() };
        if !inside {
            return;
        }
        if !ped.ped_flags3().byte_intersects(PedFlags3::HAS_JUST_LEFT_CAR) {
            let m2v = X87::from_f64_exact(vector_squared_magnitude(GPtr::from_raw(d.as_mut_ptr()).cast()).to_f64());
            if x(r).fmul_m(r).fcom(m2v).test_any(0x41) {
                return;
            }
        }
        let mut dist = 0f32;
        if geometry_line_of_sight_clear(ped.into(), task.byte_add(0xC), veh.into(), GPtr::from_raw(&raw mut dist).cast()) != 0 {
            return;
        }
        if x(dist).fcom(x(HALF_AT_86C8E0.get())).test_any(0x41) {
            return;
        }
        let ms = intel_get_move_state_from_go_to_task(ped.intelligence().read()) as u32;
        let mut ev = [0u32; 0x10];
        let ev_p: GPtr<u8> = GPtr::from_raw(ev.as_mut_ptr()).cast();
        event_walk_into_vehicle_ctor(ev_p, veh.into(), ms);
        EventGroup::from(ped.intelligence().read().byte_add(0x68)).add(ev_p.into(), 0);
        event_walk_into_vehicle_dtor(ev_p);
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_VEHICLE_POTENTIAL_COLLISION_SCANNER_SCAN_FOR_VEHICLE_POTENTIAL_COLLISION_EVENTS];

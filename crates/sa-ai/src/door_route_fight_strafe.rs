//! `CTaskComplexGotoDoorAndOpen::CreateFirstSubTask`, `CTaskComplexGoToCarDoorAndStandStill::ComputeRouteToDoor`
//! and the fight task's strafe-anim blend helper `FUN_0061c9b0`, executed by the original under SA:MP 0.3.7
//! (`catalog/samp-priority.csv`) (PORT-AI-8). Ported from the 1.0 US bytes (the exe wins over gta-reversed). Every
//! call to another catalogued function goes through `orig!` at the original address.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::*;
use sa_core::views::PhysicalFlags;
use sa_world::views::Object;


use sa_world::bindings::anim_blend_animation;
use crate::bindings::area_codes_dtor as event_area_codes_dtor;
use sa_core::bindings::clump_get_association;
use crate::bindings::go_to_point_ctor;
use crate::bindings::point_route_new;
use sa_input::bindings::get_pad as pad_get_pad;
use crate::bindings::task_new as task_new_o;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::area_codes_ctor as event_area_codes_ctor;
use sa_world::bindings::get_event_global_group;
use crate::bindings::bbox_planes as geom_compute_entity_bbox_planes;
use crate::bindings::compute_entity_hit_side as geom_compute_entity_hit_side;
use crate::bindings::geom_compute_route_round_entity_bbox;
use sa_world::bindings::add_animation as anim_add_animation;

use sa_core::field::ptr_of as local;

use sa_core::field::gf as k;

use sa_world::world::common::entity_pos as pos_of;
use crate::views::EventGroup;
use crate::views::{TaskComplexGoToCarDoorAndStandStill, TaskComplexGotoDoorAndOpen};
use sa_core::view::View;
use sa_world::views::Ped;
use sa_core::rdata::ZERO;
use sa_core::rdata::ONE;
use crate::views::TaskSimpleFight;

#[hook]
impl TaskComplexGotoDoorAndOpen {
    /// `CTaskComplexGotoDoorAndOpen::CreateFirstSubTask(CPed*)` (0x66BD40, `ret 4`): a player's pad 0 gets bit 3 of
    /// +0x10E and the task flag byte +0x34 bit 3; an area-codes event for the ped (a stack `CEventAreaCodes`) is added
    /// to the global event group; the timer starts (+0x28 = now, +0x2C = 1000, +0x30 = 1). With a door entity (+0xC):
    /// whether the door's position lies ahead of the ped along the door's forward axis (`(door - ped) . forward > 0`)
    /// picks the side; the door position shifted by 0.75 * right becomes the approach point +0x10 (shifted by -0.5 *
    /// forward toward the ped's side) and the target +0x1C (2.0 * forward to the far side); a door with flag 8 (+0x40)
    /// sets +0x34 bit 2 and clears door flags 8 and 4; a playing anim 2 makes the ped blend anim 0 of its group (+0x4D4)
    /// at 1000.0; the result is a new `CTaskSimpleGoToPoint(4, +0x10, 0.35)`. Without a door: null when +0x34 bit 0 is
    /// set, else +0x34 bit 1 and `CTaskSimpleGoToPoint(4, +0x1C, 0.5)`. The event is destroyed before returning.
    #[hook(addr = 0x66BD40, conv = thiscall, name = "CTaskComplexGotoDoorAndOpen::CreateFirstSubTask", expect = "64 A1 00 00 00 00 6A FF",
           route = "L2", hazards = "heap-writes")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if ped_is_player(ped.ptr()) != 0 {
            let pad = pad_get_pad(0);
            wr::<u8>(pad, 0x10E, rd::<u8>(pad, 0x10E) | 8);
            self.flags().write(self.flags().read() | 8);
        }
        let mut ev = [0u32; 8];
        event_area_codes_ctor(local(&mut ev), ped.ptr());
        EventGroup::from(get_event_global_group()).add(local(&mut ev).into(), 0);
        self.start_time().write(sa_core::timer::TIME_MS.get());
        self.offset_time().write(1000);
        self.byte30().write(1);
        let door = self.object().get().ptr();
        let task = if door.is_null() {
            let fl = self.flags().read();
            if fl & 1 != 0 {
                event_area_codes_dtor(local(&mut ev));
                return GPtr::NULL;
            }
            self.flags().write(fl | 2);
            let t = task_new_o(0x30);
            if t.is_null() { GPtr::NULL } else { go_to_point_ctor(t, 4, self.end().ptr(), 0x3F00_0000, 0, 0) }
        } else {
            let dp = pos_of(door);
            let (px, py, pz) = (rd::<f32>(dp, 0), rd::<f32>(dp, 4), rd::<f32>(dp, 8));
            let m = GPtr::<u8>::from(Object::from(door).matrix().read());
            let r = [rd::<f32>(m, 0), rd::<f32>(m, 4), rd::<f32>(m, 8)];
            let f = [rd::<f32>(m, 0x10), rd::<f32>(m, 0x14), rd::<f32>(m, 0x18)];
            let q = pos_of(ped.ptr());
            let dz = x(pz).fsub_m(rd::<f32>(q, 8));
            let dy = x(py).fsub_m(rd::<f32>(q, 4));
            let dx = x(px).fsub_m(rd::<f32>(q, 0));
            let dot = x(f[1]).fmul(dy).fadd(x(f[2]).fmul(dz)).fadd(dx.fmul_m(f[0]));
            let front = !dot.fcom(x(ZERO.get())).test_any(0x41);
            let k1 = k(0x8D2EE0);
            let rz1 = x(r[2]).fmul_m(k1);
            let ry1 = x(r[1]).fmul_m(k1);
            let px1 = f32_of(x(r[0]).fmul_m(k1).fadd_m(px));
            let py1 = f32_of(x(py).fadd(ry1));
            let z = rz1.fadd_m(pz);
            let k2 = k(0x8D2EE4);
            let fz2 = x(f[2]).fmul_m(k2);
            let fy2 = f32_of(x(f[1]).fmul_m(k2));
            let fx2 = f32_of(x(f[0]).fmul_m(k2));
            let k3 = k(0x8D2EE8);
            let (a, b);
            if front {
                a = [f32_of(x(fx2).fadd_m(px1)), f32_of(x(py1).fadd_m(fy2)), f32_of(fz2.fadd(z))];
                let fz3 = x(f[2]).fmul_m(k3);
                let fy3 = f32_of(x(f[1]).fmul_m(k3));
                let fx3 = f32_of(x(f[0]).fmul_m(k3));
                b = [f32_of(x(fx3).fadd_m(px1)), f32_of(x(py1).fadd_m(fy3)), f32_of(z.fadd(fz3))];
            } else {
                a = [f32_of(x(px1).fsub_m(fx2)), f32_of(x(py1).fsub_m(fy2)), f32_of(z.fsub(fz2))];
                let fz3 = x(f[2]).fmul_m(k3);
                let fy3 = f32_of(x(f[1]).fmul_m(k3));
                let fx3 = f32_of(x(f[0]).fmul_m(k3));
                b = [f32_of(x(px1).fsub_m(fx3)), f32_of(x(py1).fsub_m(fy3)), f32_of(z.fsub(fz3))];
            }
            for (i, v) in a.into_iter().enumerate() {
                wr::<f32>(self.ptr(), 0x10 + 4 * i as isize, v);
            }
            for (i, v) in b.into_iter().enumerate() {
                wr::<f32>(self.ptr(), 0x1C + 4 * i as isize, v);
            }
            if Object::from(door).physical_flags().byte_intersects(PhysicalFlags::COLLIDABLE) {
                self.flags().write(self.flags().read() | 4);
                Object::from(door).physical_flags().write(PhysicalFlags::from_bits_retain(Object::from(door).physical_flags().read().bits() & 0xFFFF_FFF7));
                let d2 = self.object().get();
                d2.physical_flags().write(PhysicalFlags::from_bits_retain(d2.physical_flags().read().bits() & 0xFFFF_FFFB));
            }
            if !clump_get_association(ped.rw_object().read(), 2).is_null() {
                anim_blend_animation(ped.rw_object().read(), ped.anim_group().read(), 0, f32::from_bits(0x447A_0000));
            }
            let t = task_new_o(0x30);
            if t.is_null() { GPtr::NULL } else { go_to_point_ctor(t, 4, self.start().ptr(), 0x3EB3_3333, 0, 0) }
        };
        event_area_codes_dtor(local(&mut ev));
        task
    }
}

/// Appends `v` to a `CPointRoute` (count at +0, up to 8 points from +4) when it has room.
pub(crate) fn route_add(route: GPtr<u8>, v: [u32; 3]) {
    let n = rd::<i32>(route, 0);
    if n < 8 {
        let p = route.byte_add(n as isize * 12 + 4);
        wr::<u32>(p, 0, v[0]);
        wr::<u32>(p, 4, v[1]);
        wr::<u32>(p, 8, v[2]);
        wr::<i32>(route, 0, n + 1);
    }
}

#[hook]
impl TaskComplexGoToCarDoorAndStandStill {
    /// `CTaskComplexGoToCarDoorAndStandStill::ComputeRouteToDoor(const CPed&)` (0x645910, `ret 4`): creates the point
    /// route +0x4C on first use (`CPointRoute::operator new(0x64)`, count 0) and empties it; the vehicle's (+0xC)
    /// bounding-box planes at the ped's height give the ped's hit side and the door target's (+0x38) hit side; the ped
    /// and the target are each projected onto their side's plane (`p - (n . p + d) n`), the route round the box between
    /// the two projections is computed into a stack `CPointRoute`, and the route becomes start projection, that route's
    /// points, target projection (each only while fewer than 8 points).
    #[hook(addr = 0x645910, conv = thiscall, name = "CTaskComplexGoToCarDoorAndStandStill::ComputeRouteToDoor", expect = "81 EC CC 00 00 00 57",
           route = "L2", hazards = "heap-writes", recs = "car-ai")]
    pub fn compute_route_to_door(self, ped: GPtr<u8>) {
        if self.route_to_door().read().is_null() {
            let r = point_route_new(0x64);
            if !r.is_null() {
                wr::<u32>(r, 0, 0);
            }
            self.route_to_door().write(r);
        }
        wr::<u32>(self.route_to_door().read(), 0, 0);
        let veh = self.vehicle().bits().read();
        let side1 = geom_compute_entity_hit_side(pos_of(ped), GPtr::from_addr(veh as usize)) as i32;
        let target = self.target_pt().ptr();
        let side2 = geom_compute_entity_hit_side(target, GPtr::<u8>::from(self.vehicle().read())) as i32;
        let mut ds = [0u32; 4];
        let mut planes = [0u32; 12];
        geom_compute_entity_bbox_planes(rd::<u32>(pos_of(ped), 8), GPtr::<u8>::from(self.vehicle().read()), local(&mut planes), local(&mut ds));
        let n = |s: i32, i: usize| f32::from_bits(planes[s as usize * 3 + i]);
        let d = |s: i32| f32::from_bits(ds[s as usize]);
        let p = pos_of(ped);
        let dd = x(n(side1, 2))
            .fmul_m(rd::<f32>(p, 8))
            .fadd(x(n(side1, 1)).fmul_m(rd::<f32>(p, 4)))
            .fadd(x(n(side1, 0)).fmul_m(rd::<f32>(p, 0)))
            .fadd_m(d(side1))
            .fchs();
        let v1x = f32_of(dd.fmul_m(n(side1, 0)));
        let v1y = f32_of(dd.fmul_m(n(side1, 1)));
        let v1z = dd.fmul_m(n(side1, 2));
        let p = pos_of(ped);
        let mut start = [
            f32_of(x(v1x).fadd_m(rd::<f32>(p, 0))).to_bits(),
            f32_of(x(v1y).fadd_m(rd::<f32>(p, 4))).to_bits(),
            f32_of(v1z.fadd_m(rd::<f32>(p, 8))).to_bits(),
        ];
        let mut local_route = [0u32; 0x19];
        let t = |i: isize| rd::<f32>(target, 4 * i);
        let d2 = x(t(2))
            .fmul_m(n(side2, 2))
            .fadd(x(t(1)).fmul_m(n(side2, 1)))
            .fadd(x(t(0)).fmul_m(n(side2, 0)))
            .fadd_m(d(side2))
            .fchs();
        let v2x = d2.fmul_m(n(side2, 0));
        let v2y = f32_of(d2.fmul_m(n(side2, 1)));
        let v2z = f32_of(d2.fmul_m(n(side2, 2)));
        let mut end = [
            f32_of(v2x.fadd_m(t(0))).to_bits(),
            f32_of(x(v2y).fadd_m(t(1))).to_bits(),
            f32_of(x(v2z).fadd_m(t(2))).to_bits(),
        ];
        geom_compute_route_round_entity_bbox(ped, local(&mut start), GPtr::<u8>::from(self.vehicle().read()), local(&mut end), local(&mut local_route), 0);
        route_add(self.route_to_door().read(), start);
        let cnt = local_route[0] as i32;
        for i in 0..cnt.max(0) as usize {
            let q = &local_route[1 + 3 * i..4 + 3 * i];
            route_add(self.route_to_door().read(), [q[0], q[1], q[2]]);
        }
        route_add(self.route_to_door().read(), end);
    }
}

/// `FUN_0061c9b0(CPed*)` (0x61C9B0, `ret 4`; a `CTaskSimpleFight` helper, called from its `ProcessPed` and
/// `MakeAbortable`): the fight strafe anims 0x29..0x2C. Unless a strafe was requested or is active (+0x26 / +0x24)
/// and the player's move vector (player data +0xC, +0x10) is at least 0.1 long, every one of them blends out at
/// -8.0 and +0x24 / +0x27 / +0x26 are cleared. Otherwise the move vector divided by `|x| + |y|` sets the blend
/// amounts directly (x > 0: 0x2C = x, 0x2A = 0; x < 0: 0x2A = -x, 0x2C = 0; y < 0: 0x29 = -y, 0x2B = 0; y > 0:
/// 0x2B = y, 0x29 = 0; missing anims are added with `AddAnimation`), +0x24 = 1, +0x27 = the old +0x26, +0x26 = 0.
#[hook(addr = 0x61C9B0, conv = thiscall, name = "FUN_0061c9b0", expect = "83 EC 08 53 55 56",
       route = "L2", hazards = "heap-writes", recs = "weapon-combat")]
pub fn fight_blend_strafe_anims(this: GPtr<u8>, ped: Ped) {
    let task_simple_fight = TaskSimpleFight::from(this);
    let clump = || ped.rw_object().bits().read();
    let mut a29 = clump_get_association(GPtr::from_addr(clump() as usize), 0x29);
    let mut a2a = clump_get_association(GPtr::from_addr(clump() as usize), 0x2A);
    let mut a2b = clump_get_association(GPtr::from_addr(clump() as usize), 0x2B);
    let mut a2c = clump_get_association(GPtr::from_addr(clump() as usize), 0x2C);
    let mut moving = false;
    let pd = ped.player_data().read();
    if task_simple_fight.next_command().read() != 0 || task_simple_fight.combo_set().read() as u8 != 0 {
        let (mx, my) = (x(rd::<f32>(pd, 0xC)), x(rd::<f32>(pd, 0x10)));
        let len = mx.fmul(mx).fadd(my.fmul(my)).fsqrt();
        moving = len.fcom(x(k(0x858B1C))).test_parity(0x05);
    }
    if !moving {
        for a in [a29, a2a, a2b, a2c] {
            if !a.is_null() {
                wr::<u32>(a, 0x1C, 0xC100_0000);
            }
        }
        task_simple_fight.combo_set().write(0);
        task_simple_fight.last_command().write(0);
        task_simple_fight.next_command().write(0);
        return;
    }
    let s = x(rd::<f32>(pd, 0x10)).fabs().fadd(x(rd::<f32>(pd, 0xC)).fabs());
    let inv = s.fdivr_m(ONE.get());
    let nx = f32_of(inv.fmul_m(rd::<f32>(pd, 0xC)));
    let ny = f32_of(inv.fmul_m(rd::<f32>(pd, 0x10)));
    let zero = x(ZERO.get());
    if !x(nx).fcom(zero).test_any(0x41) {
        if !a2a.is_null() {
            wr::<u32>(a2a, 0x18, 0);
        }
        if a2c.is_null() {
            a2c = anim_add_animation(GPtr::from_addr(clump() as usize), 0, 0x2C);
        }
        wr::<f32>(a2c, 0x18, nx);
    } else if !x(nx).fcom(zero).test_parity(0x05) {
        if !a2c.is_null() {
            wr::<u32>(a2c, 0x18, 0);
        }
        if a2a.is_null() {
            a2a = anim_add_animation(GPtr::from_addr(clump() as usize), 0, 0x2A);
        }
        wr::<f32>(a2a, 0x18, f32_of(x(nx).fchs()));
    }
    if !x(ny).fcom(zero).test_parity(0x05) {
        if !a2b.is_null() {
            wr::<u32>(a2b, 0x18, 0);
        }
        if a29.is_null() {
            a29 = anim_add_animation(GPtr::from_addr(clump() as usize), 0, 0x29);
        }
        wr::<f32>(a29, 0x18, f32_of(x(ny).fchs()));
    } else if !x(ny).fcom(zero).test_any(0x41) {
        if !a29.is_null() {
            wr::<u32>(a29, 0x18, 0);
        }
        if a2b.is_null() {
            a2b = anim_add_animation(GPtr::from_addr(clump() as usize), 0, 0x2B);
        }
        wr::<f32>(a2b, 0x18, ny);
    }
    let old = task_simple_fight.next_command().read();
    task_simple_fight.combo_set().write(1);
    task_simple_fight.last_command().write(old);
    task_simple_fight.next_command().write(0);
}

pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_COMPLEX_GOTO_DOOR_AND_OPEN_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_GO_TO_CAR_DOOR_AND_STAND_STILL_COMPUTE_ROUTE_TO_DOOR,
    HOOK_FIGHT_BLEND_STRAFE_ANIMS,
];

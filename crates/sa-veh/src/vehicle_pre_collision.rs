//! `CVehicle::SpecialEntityPreCollisionStuff`: which vehicle-vs-entity collisions are skipped or
//! softened. Ported from the 1.0 US bytes (gta-reversed `Vehicle.cpp` as a reading aid; the bytes win). Unverified
//! (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::view::View;
use sa_core::views::PhysicalFlags;
use sa_world::views::Vehicle;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;

use crate::common::{rd, wr, x};

use sa_core::bindings::matrix_assign;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_invert;
use sa_core::bindings::matrix_mul_vec;
use sa_world::bindings::entity_get_col_model;
use sa_world::bindings::entity_get_is_static;
use sa_world::bindings::vector_sub;
use sa_world::bindings::does_not_collide_with_flyers as entity_does_not_collide_with_flyers;

use sa_world::world::common::entity_type as ty;
use sa_world::world::object_collision::uses_collision_recording as recording;
use sa_core::views::Physical;
use sa_core::rdata::ZERO;
use sa_core::rdata::ONE;
use sa_core::rdata::ZERO_POINT_66;
fn set(p: GPtr<u8>) {
    p.write(1);
}
use sa_world::world::common::entity_pos;
fn special_model(m: u16) -> bool {
    matches!(m, 0x1B9 | 0x234 | 0x252)
}

/// x87 compares.
///
/// Attached to the other → `ignored`; the other attached to this → `disabled` and flag.
///
/// - An object: flag +0x140 bit 8 with "at" z below 0.66 → `disabled` and its +0x128 = this; models
/// 0x176..0x17D → `disabled`; not type 3 (+0x13C), not +0x140 bit 6 and static → nothing; this
/// model 0x196, 0x1E6 or 0x212 → either recording → `stuck`; damage (+0x144) below 20, not a bike
/// (+0x590 != 9), col box max all below 1.0 → `p = M_obj * (max - min)`; this z above `p.z` →
/// `ignored`, else (this inverse matrix * p).z below 0 → `ignored` (stack `CMatrix`). Then unless
/// `ignored`, `disabled` or `stuck`: the object recording → `unableToMove`.
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x6d6640, conv = thiscall, name = "CVehicle::SpecialEntityPreCollisionStuff", expect = "6A FF 64 A1 00 00 00 00",
       this = "CVehicle", route = "L2", hazards = "none", recs = "driving",
       note = "the CMatrix temporary lives on the Rust stack; the exit chunk 0x4017C2 is a no-CD fragment (SEH restore)")]
pub fn vehicle_special_entity_pre_collision_stuff(
    this: Vehicle,
    other: GPtr<u8>,
    ignore_stuck: u8,
    disabled: GPtr<u8>,
    ignored: GPtr<u8>,
    unable: GPtr<u8>,
    stuck: GPtr<u8>,
) {
    let physical = Physical::from(other);
    let flag = || this.physical_flags().update(|f| f | PhysicalFlags::SKIP_LINE_COL);
    if ty(other) == 3 && (rd::<u32>(other, 0x470) as i32) < 0 && rd::<GPtr<u8>>(other, 0x58C) == this.ptr() {
        set(disabled);
        return;
    }
    if this.physical_flags().byte_intersects(PhysicalFlags::DONT_COLLIDE_WITH_FLYERS) {
        let st = this.info().status().get();
        if st != 0 && st != 8 && entity_does_not_collide_with_flyers(other) != 0 {
            set(disabled);
            return;
        }
    }
    if GPtr::<u8>::from(this.entity_ignored_collision().read()) == other || GPtr::<u8>::from(physical.entity_ignored_collision().read()) == this.ptr() {
        set(ignored);
        flag();
        return;
    }
    if GPtr::<u8>::from(this.attached_to().read()) == other {
        set(ignored);
        return;
    }
    if GPtr::<u8>::from(physical.attached_to().read()) == this.ptr() {
        set(disabled);
        flag();
        return;
    }
    let fl = this.physical_flags().read().bits();
    if fl & 4 != 0 && physical.physical_flags().byte_intersects(PhysicalFlags::DISABLE_COLLISION_FORCE) {
        set(disabled);
        return;
    }
    let rec = recording(this.into());
    if rec && ty(other) == 2 {
        let of = physical.physical_flags().read().bits();
        if of & 4 != 0 && of & 8 == 0 {
            set(ignored);
            flag();
            return;
        }
    }
    if physical.physical_flags().byte_intersects(PhysicalFlags::DISABLE_MOVE_FORCE | PhysicalFlags::INFINITE_MASS | PhysicalFlags::DISABLE_Z) {
        if ignore_stuck != 0 {
            set(ignored);
        } else if rec || recording(other) {
            set(stuck);
        }
        return;
    }
    let t = ty(other);
    if t != 4 {
        if special_model(physical.model_index().read()) || (special_model(this.model_index().read()) && (t == 2 || t == 3)) {
            set(ignored);
            flag();
            return;
        }
        if other == GPtr::<u8>::from(this.towing_vehicle().read()) || other == GPtr::<u8>::from(this.vehicle_being_towed().read()) {
            this.physical_flags().write(PhysicalFlags::from_bits_retain(fl | 0x1000));
            set(stuck);
            return;
        }
        if recording(other) {
            set(unable);
        }
        return;
    }
    object_case(this.into(), other, rec, disabled, ignored, stuck);
    if ignored.read() != 0 || disabled.read() != 0 || stuck.read() != 0 {
        return;
    }
    if recording(other) {
        set(unable);
    }
}

fn object_case(this: GPtr<u8>, other: GPtr<u8>, rec: bool, disabled: GPtr<u8>, ignored: GPtr<u8>, stuck: GPtr<u8>) {
    let vehicle = Vehicle::from(this);
    let of = rd::<u32>(other, 0x140);
    if of & 0x100 != 0 && !x(rd::<f32>(rd::<GPtr<u8>>(other, 0x14), 0x28)).fcom(x(ZERO_POINT_66.get())).test_parity(5) {
        set(disabled);
        wr::<GPtr<u8>>(other, 0x128, this);
        return;
    }
    if (0x176..=0x17D).contains(&rd::<u16>(other, 0x22)) {
        set(disabled);
        return;
    }
    if rd::<u8>(other, 0x13C) != 3 && of & 0x40 == 0 && entity_get_is_static(other) as u8 != 0 {
        return;
    }
    if matches!(vehicle.model_index().read(), 0x196 | 0x1E6 | 0x212) {
        if rec || recording(other) {
            set(stuck);
        }
        return;
    }
    if rd::<u8>(other, 0x144) >= 0x14 || vehicle.kind().raw().read() as u32 == 9 {
        return;
    }
    let col = entity_get_col_model(other);
    for o in [0xCisize, 0x10, 0x14] {
        if x(rd::<f32>(col, o)).fcom(x(ONE.get())).test_parity(5) {
            return;
        }
    }
    let mut cm = [0u32; 0x12];
    let cm_p: GPtr<u8> = GPtr::from_raw(cm.as_mut_ptr()).cast();
    let mut d = [0u32; 3];
    let d_p: GPtr<u8> = GPtr::from_raw(d.as_mut_ptr()).cast();
    vector_sub(d_p, col.byte_add(0xC), col);
    let mut out = [0u32; 3];
    let r = matrix_mul_vec(GPtr::from_raw(out.as_mut_ptr()).cast(), rd::<GPtr<u8>>(other, 0x14), d_p);
    let mut p = [rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8)];
    let p_p: GPtr<u8> = GPtr::from_raw(p.as_mut_ptr()).cast();
    let tm = GPtr::<u8>::from(vehicle.matrix().read());
    let above = !x(rd::<f32>(entity_pos(this), 8)).fcom(x(f32::from_bits(p[2]))).test_any(0x41);
    let hit = above || {
        let inv = matrix_invert(tm, cm_p);
        matrix_assign(cm_p, inv);
        let mut o2 = [0u32; 3];
        let r2 = matrix_mul_vec(GPtr::from_raw(o2.as_mut_ptr()).cast(), cm_p, p_p);
        !x(rd::<f32>(r2, 8)).fcom(x(ZERO.get())).test_parity(5)
    };
    if hit {
        set(ignored);
    }
    matrix_dtor(cm_p);
}

pub const HOOKS: &[HookReg] = &[HOOK_VEHICLE_SPECIAL_ENTITY_PRE_COLLISION_STUFF];

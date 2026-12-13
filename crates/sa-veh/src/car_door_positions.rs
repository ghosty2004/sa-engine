//! `CCarEnterExit` door geometry: `GetPositionToOpenCarDoor` 0x64E740,
//! `IsRoomForPedToLeaveCar` 0x6504C0 (both unreversed in gta-reversed) and `GetNearestCarDoor` 0x6528F0. Ported from
//! the 1.0 US bytes (gta-reversed as a reading aid; where it differs, the bytes are followed). Unverified
//! (docs/verify/HOWTO.md).
//!
//! Door ids: 8 front right, 9 rear right, 10 front left, 11 rear left, 0x12 the bike / quad side entry.
//! Model info (`CModelInfo::ms_modelInfoPtrs`): +0x3C vehicle type (5 = boat), +0x5C the vehicle structure, whose
//! dummy positions are +0x00 (dummy 0), +0x30 (dummy 4, the front seat) and +0x3C (dummy 5, the rear seat).
//! Handling (+0x384): +0xCC model flags (0x8 one rear seat test, 0x200 tandem seats, 0x8000 force door check),
//! +0xD4 the seat offset distance, +0xDE the animation group (`CVehicleAnimGroupData::m_vehicleAnimGroups`,
//! 0xC1CDC0, 0x94 bytes each).

use crate::views::{HandlingData, HandlingModelFlags};
use sa_core::rdata::{HALF, ONE};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{jne_mask, jp5, model_info, rd, wr, x};

use sa_core::bindings::matrix_mul_vec as matrix_mul_vector;
use sa_core::bindings::tm_get_active_task as task_manager_get_active_task;
use sa_stream::bindings::ped_is_player;
use sa_anim::bindings::anim_door_offsets;
use sa_world::bindings::bike_corrected_world_door_position;
use sa_world::bindings::multiply3x3;
use sa_world::bindings::path_to_door_blocked;
use sa_world::bindings::ped_groups_are_in_same_group;
use sa_core::bindings::world_get_is_line_of_sight_clear;
use sa_world::bindings::world_process_vertical_line;
use sa_world::bindings::world_test_sphere_against_world;
use crate::bindings::car_enter_exit_get_position_to_open_car_door as get_position_to_open_car_door_o;
use crate::bindings::car_enter_exit_is_room_for_ped_to_leave_car as is_room_for_ped_to_leave_car_o;
use sa_world::views::VehicleFlags;
use sa_core::views::MatrixLink;
use sa_core::views::Entity;
use sa_core::rdata::PI;
use sa_core::rdata::TWO_PI;
use sa_core::rdata::ONE_FIFTH;
use sa_core::rdata::ONE_AND_A_HALF;
use sa_core::rdata::MINUS_ONE;
use sa_core::rdata::MINUS_PI;
use sa_core::rdata::THREE_FIFTHS;
use sa_core::rdata::NINETEEN_TWENTIETHS;
use sa_core::rdata::SIXTH_PI;
use sa_core::rdata::SEVEN_TWENTIETHS;
orig! {
    fn vehicle_vslot_d4(v: GPtr<u8>) -> f64 = thiscall vslot 0xD4 => unported;
    fn task_get_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

const ANIM_GROUPS: usize = 0xC1CDC0;
const QUICK_DRAGGED_OUT_OFFSET: usize = 0xC18C48;

use sa_core::field::gfu as kf;

use sa_core::field::ptr_of as vp;

use sa_core::field::rd3f as read3;

use sa_core::field::write3;
use sa_world::world::common::entity_pos;
use sa_core::view::View;
use sa_world::views::Ped;
use sa_world::views::Vehicle;

fn front_dummy(mi: GPtr<u8>) -> [f32; 3] {
    let s = rd::<GPtr<u8>>(mi, 0x5C);
    read3(if rd::<u32>(mi, 0x3C) == 5 {
        s
    } else {
        s.byte_add(0x30)
    })
}

fn rear_dummy(mi: GPtr<u8>) -> [f32; 3] {
    read3(rd::<GPtr<u8>>(mi, 0x5C).byte_add(0x3C))
}

/// The animation group's door offset of type `ty` (0 front doors, 1 rear doors, 2 the bike side).
fn door_offset(hd: GPtr<u8>, ty: u32) -> [f32; 3] {
    let g = GPtr::<u8>::from_addr(ANIM_GROUPS + 0x94 * rd::<u8>(hd, 0xDE) as usize);
    let mut d = [0f32; 3];
    anim_door_offsets(g, vp(&mut d), ty as i32);
    d
}

fn f(v: X87) -> f32 {
    v.to_f32()
}

/// Cars (type +0x590 not 9, no tandem seats): seat = 0 for animation group 0x65 and a rear door,
/// else the handling's seat offset; the animation group's door offset C of type 0 (front), 1
/// (rear), 2 (door 0x12), or the seat offset's bits for any other door (as the original passes
/// them). The seat dummy A (front: doors 8 / 10, rear: 9 / 11) is shifted outwards by the seat
/// offset (left doors: A.x = -(A.x + seat); right doors: A.x + seat, C mirrored); other doors take
/// the front dummy and C = 0. Out = position + `Multiply3x3(matrix, B)`; the original's last
/// `Multiply3x3(matrix, A)` writes a local nobody reads (not repeated).
///
/// Other doors: C = offset type 0, A = rear dummy for 9 / 11, else front; right doors (8 / 9)
/// mirror C.x (* -1.0). Otherwise A.x -/+ seat (left / right), out = matrix * (A - C).
#[hook(addr = 0x64E740, conv = cdecl, name = "CCarEnterExit::GetPositionToOpenCarDoor", expect = "83 EC 30 53 55 56 8B 74 24 44",
       route = "L2", hazards = "stack-residue", recs = "enter-car",
       note = "other doors pass the seat offset's float bits as the anim offset type, as the original does; a dead Multiply3x3 into a local is skipped")]
pub fn get_position_to_open_car_door(out: GPtr<u8>, veh: GPtr<u8>, door: i32) -> GPtr<u8> {
    let mi = model_info(i32::from(rd::<i16>(veh, 0x22)));
    let hd = rd::<GPtr<u8>>(veh, 0x384);
    let mat = rd::<GPtr<u8>>(veh, 0x14);
    let vtype = rd::<u32>(veh, 0x590);
    if vtype != 9 && !HandlingData::from(hd).model_flags().read().contains(HandlingModelFlags::TANDEM_SEATS) {
        let seat_bits = if rd::<u8>(hd, 0xDE) == 0x65 && (door == 11 || door == 9) {
            0
        } else {
            rd::<u32>(hd, 0xD4)
        };
        let seat = f32::from_bits(seat_bits);
        let ty = match door {
            10 | 8 => 0,
            11 | 9 => 1,
            0x12 => 2,
            _ => seat_bits,
        };
        let c = door_offset(hd, ty);
        let (mut a, c, right) = match door {
            10 => (front_dummy(mi), c, false),
            8 => (front_dummy(mi), c, true),
            11 => (rear_dummy(mi), c, false),
            9 => (rear_dummy(mi), c, true),
            _ => (front_dummy(mi), [0.0; 3], false),
        };
        let bx = if (8..=11).contains(&door) {
            if right {
                a[0] = f(x(a[0]).fadd_m(seat));
                f(x(a[0]).fsub(x(c[0]).fchs()))
            } else {
                a[0] = f(x(a[0]).fadd_m(seat).fchs());
                f(x(a[0]).fsub(x(c[0])))
            }
        } else {
            f(x(a[0]).fsub(x(c[0])))
        };
        let mut b = [bx, f(x(a[1]).fsub_m(c[1])), f(x(a[2]).fsub_m(c[2]))];
        let sub = rd::<u32>(veh, 0x594);
        if sub == 1 || (rd::<u8>(hd, 0xCC) & 8 != 0 && sub != 4) {
            b[2] = f(X87::from_f64_exact(vehicle_vslot_d4(veh)).fsubr_m(NINETEEN_TWENTIETHS.get()));
        }
        let mut r = [0f32; 3];
        multiply3x3(vp(&mut r), mat, vp(&mut b));
        let p = read3(entity_pos(veh));
        write3(
            out,
            [
                f(x(p[0]).fadd_m(r[0])),
                f(x(p[1]).fadd_m(r[1])),
                f(x(p[2]).fadd_m(r[2])),
            ],
        );
        return out;
    }
    if door == 0x12 {
        let d = door_offset(hd, 2);
        let a = front_dummy(mi);
        let mut b = [
            f(x(a[0]).fadd(x(d[0]).fchs())),
            f(x(d[1]).fadd_m(a[1])),
            f(x(a[2]).fadd(x(d[2]).fchs())),
        ];
        let mut r = [0f32; 3];
        matrix_mul_vector(vp(&mut r), mat, vp(&mut b));
        write3(out, r);
        return out;
    }
    let mut c = door_offset(hd, 0);
    let mut a = if door == 11 || door == 9 {
        rear_dummy(mi)
    } else {
        front_dummy(mi)
    };
    let right = door == 9 || door == 8;
    if vtype == 9 {
        if right {
            c[0] = f(x(c[0]).fmul_m(MINUS_ONE.get()));
        }
        let mut b = [0f32; 3];
        let [ox, oy, oz] = c.map(f32::to_bits);
        let [sx, sy, sz] = a.map(f32::to_bits);
        bike_corrected_world_door_position(veh, vp(&mut b), ox, oy, oz, sx, sy, sz);
        write3(out, b);
        return out;
    }
    let seat = x(rd::<f32>(hd, 0xD4));
    if right {
        c[0] = f(x(c[0]).fmul_m(MINUS_ONE.get()));
        a[0] = f(x(a[0]).fadd(seat));
    } else {
        a[0] = f(x(a[0]).fsub(seat));
    }
    let mut b = [
        f(x(a[0]).fsub_m(c[0])),
        f(x(a[1]).fsub_m(c[1])),
        f(x(a[2]).fsub_m(c[2])),
    ];
    let mut r = [0f32; 3];
    matrix_mul_vector(vp(&mut r), mat, vp(&mut b));
    write3(out, r);
    out
}

/// The door's seat dummy Q (cars: doors 8..11 only, else false; bikes and tandem seats: rear dummy
/// for 9 / 11, else the front one), left doors (10 / 11) mirrored, is taken to the world (`matrix *
/// Q`); T = `GetPositionToOpenCarDoor`, plus `Multiply3x3(matrix, offset)` (offset.x mirrored for
/// doors 8 / 9) when an offset is given. Upside down (up.z < 0): Q.z and T.z + 0.5. The line start
/// L: bikes (T.x, T.y, T.z + 0.2) with T.z raised by 0.2 + 0.35; others Q + (T - Q) * (len + 0.35)
/// / len in the plane (L.z = T.z).
#[hook(addr = 0x6504C0, conv = cdecl, name = "CCarEnterExit::IsRoomForPedToLeaveCar", expect = "81 EC 88 00 00 00 C7 44 24 28",
       route = "L2", hazards = "stack-residue,ax-al-return", recs = "enter-car",
       note = "the TestSphereAgainstWorld buildings flag is pushed as a dword whose upper bytes are stack residue; the second vertical line overwrites the colpoint the comparison reads first")]
pub fn is_room_for_ped_to_leave_car(veh: GPtr<u8>, door: i32, offset: GPtr<u8>) -> u8 {
    let vehicle = Vehicle::from(veh);
    let mi = model_info(i32::from(vehicle.model_index().read() as i16));
    let hd = vehicle.handling_data().read();
    let mat = GPtr::<u8>::from(vehicle.matrix().read());
    let vtype = vehicle.kind().raw().read() as u32;
    let mut p = if vtype != 9 && !HandlingData::from(hd).model_flags().read().contains(HandlingModelFlags::TANDEM_SEATS) {
        match door {
            10 | 8 => front_dummy(mi),
            11 | 9 => rear_dummy(mi),
            _ => return 0,
        }
    } else if door == 11 || door == 9 {
        rear_dummy(mi)
    } else {
        front_dummy(mi)
    };
    if door == 10 || door == 11 {
        p[0] = f(x(p[0]).fchs());
    }
    let mut q = [0f32; 3];
    matrix_mul_vector(vp(&mut q), mat, vp(&mut p));
    let mut t = [0f32; 3];
    get_position_to_open_car_door_o(vp(&mut t), veh, (door as u32) as i32);
    if !offset.is_null() {
        let mut o = read3(offset);
        if door == 8 || door == 9 {
            o[0] = f(x(o[0]).fchs());
        }
        let mut r = [0f32; 3];
        multiply3x3(vp(&mut r), mat, vp(&mut o));
        t = [
            f(x(r[0]).fadd_m(t[0])),
            f(x(r[1]).fadd_m(t[1])),
            f(x(r[2]).fadd_m(t[2])),
        ];
    }
    if !jp5(x(MatrixLink::from(mat).up().z().read()), x(0.0)) {
        q[2] = f(x(q[2]).fadd_m(HALF.get()));
        t[2] = f(x(t[2]).fadd_m(HALF.get()));
    }
    let dx = f(x(t[0]).fsub_m(q[0]));
    let dy = x(t[1]).fsub_m(q[1]);
    let mut l = if vtype == 9 {
        t[2] = f(x(t[2]).fadd_m(ONE_FIFTH.get()));
        let lz = t[2];
        t[2] = f(x(t[2]).fadd_m(SEVEN_TWENTIETHS.get()));
        [t[0], t[1], lz]
    } else {
        let len = dy.fmul(dy).fadd(x(dx).fmul_m(dx)).fsqrt();
        let s = x(SEVEN_TWENTIETHS.get()).fadd(len).fdiv(len);
        let lx = f(x(dx).fmul(s).fadd_m(q[0]));
        let ly = f(x(f(dy.fmul(s))).fadd_m(q[1]));
        [lx, ly, t[2]]
    };
    if world_get_is_line_of_sight_clear(vp(&mut q), vp(&mut l), 1, 0, 0, 1, 0, 0, 0) == 0 {
        return 0;
    }
    let bld = u32::from(vtype != 6);
    let [tx, ty, tz] = t.map(f32::to_bits);
    let hit = world_test_sphere_against_world(sa_math::vector::CVector::new(f32::from_bits(tx), f32::from_bits(ty), f32::from_bits(tz)), f32::from_bits(0x3EB3_3333), veh.addr() as u32, bld, 1, 0, 1, 0, 0);
    if !hit.is_null()
        && !(Entity::from(hit).model_index().read() == 0x260 && vehicle.model_index().read() == 0x241)
        && hit != GPtr::<u8>::from(vehicle.attached_to().read())
    {
        return 0;
    }
    // CColPoint (0x2C bytes; position +0..+8), zeroed z as the original's locals
    let mut cp = [0u32; 11];
    let cpp = GPtr::from_raw(cp.as_mut_ptr()).cast::<u8>();
    let mut ent = 0u32;
    let entp = GPtr::from_raw(&raw mut ent).cast::<u8>();
    let down = world_process_vertical_line(vp(&mut t), f32::from_bits(0x447A_0000), cpp, entp, 1, 0, 0, 1, 0, 0, GPtr::NULL);
    let ground = f32::from_bits(cp[2]);
    if down != 0
        && !jne_mask(x(ground), x(t[2]), 0x41)
        && !jne_mask(x(t[2]).fadd_m(THREE_FIFTHS.get()), x(ground), 0x41)
    {
        return 0;
    }
    let model = vehicle.model_index().read();
    let v = if vtype == 5 || matches!(model, 0x1CC | 0x21B | 0x1BF | 0x1A1) {
        x(f32::from_bits(cp[2])).fsub_m(ONE.get())
    } else {
        if world_process_vertical_line(vp(&mut t), f32::from_bits(0xC47A_0000), cpp, entp, 1, 0, 0, 1, 0, 0, GPtr::NULL) == 0 {
            return 0;
        }
        x(f32::from_bits(cp[2]))
    };
    // fcomp 0.0; test ah, 0x44; jnp: exactly equal to 0.0 → true
    if !x(ground).fcom(x(0.0)).test_parity(0x44) {
        return 1;
    }
    u8::from(jp5(x(ground), v))
}

/// Then a requested door that has room is taken (8 / 10 only, any other door fails). Then, unless
/// the driver is in the ped's group or flagged (+0x46C & 0x20000000): buses or a nearer left door
/// try left then right; otherwise right (switched to left when the first passenger is in the ped's
/// group, flagged or the car a mission vehicle, without tandem seats and not a bike, or with
/// getting-in flag 4, and left has room) then left.
#[hook(addr = 0x6528F0, conv = cdecl, name = "CCarEnterExit::GetNearestCarDoor", expect = "83 EC 2C 53 55 56 8B 74 24 40 90 E9",
       route = "L2", hazards = "ax-al-return", recs = "enter-car",
       note = "entry chunk 0x4058AC (`mov ebp, [esi+0x464]`); the towed-vehicle path test passes the towed vehicle, and door 0x12 also enters the bike branch, as the bytes do (gta-reversed differs)")]
pub fn get_nearest_car_door(ped: GPtr<u8>, veh: GPtr<u8>, out: GPtr<u8>, door: GPtr<u8>) -> u8 {
    let vehicle = Vehicle::from(veh);
    let off = |taken: bool| {
        if taken {
            GPtr::<u8>::from_addr(QUICK_DRAGGED_OUT_OFFSET)
        } else {
            GPtr::NULL
        }
    };
    let mut drv_off = off(vehicle.driver().bits().read() != 0);
    let mut psg_off = off(vehicle.passengers().at(0).bits().read() != 0);
    let mut lf = [0f32; 3];
    let mut rf = [0f32; 3];
    get_position_to_open_car_door_o(vp(&mut lf), veh, 10);
    get_position_to_open_car_door_o(vp(&mut rf), veh, 8);
    let vtype = vehicle.kind().raw().read() as u32;
    let sub = vehicle.sub_kind().raw().read() as u32;
    let take = |d: i32, p: [f32; 3]| {
        wr::<i32>(door, 0, d);
        write3(out, p);
        1
    };
    if (vtype == 9 && sub != 10) || sub == 2 {
        drv_off = GPtr::NULL;
        psg_off = GPtr::NULL;
        if bike_side_entry(ped.into(), veh.into(), door) && is_room_for_ped_to_leave_car_o(veh, 0x12, GPtr::NULL) != 0 {
            wr::<i32>(door, 0, 0x12);
            let mut p = [0f32; 3];
            get_position_to_open_car_door_o(vp(&mut p), veh, 0x12);
            write3(out, p);
            return 1;
        }
    } else if vehicle.vehicle_flags().byte_intersects(VehicleFlags::IS_BUS | VehicleFlags::LOW_VEHICLE) {
        drv_off = GPtr::NULL;
        psg_off = GPtr::NULL;
    }
    let pp = read3(entity_pos(ped));
    let mut dl = [f(x(lf[0]).fsub_m(pp[0])), f(x(lf[1]).fsub_m(pp[1]))];
    let mut dr = [f(x(rf[0]).fsub_m(pp[0])), f(x(rf[1]).fsub_m(pp[1]))];
    let sq = |d: [f32; 2]| x(d[1]).fmul_m(d[1]).fadd(x(d[0]).fmul_m(d[0]));
    let far = f32::from_bits(0x4479_F99A);
    let towed = GPtr::<u8>::from(vehicle.vehicle_being_towed().read());
    if !towed.is_null() {
        // fcompp: ST0 = right, ST1 = left; `test ah, 0x41; jne` taken when right <= left
        if !jne_mask(sq(dr), sq(dl), 0x41) {
            if path_to_door_blocked(ped, towed, vp(&mut lf)) != 0 {
                dl = [far, far];
            }
        } else if path_to_door_blocked(ped, towed, vp(&mut rf)) != 0 {
            dr = [far, far];
        }
    }
    let hd = vehicle.handling_data().read();
    if HandlingData::from(hd).model_flags().read().contains(HandlingModelFlags::FORCE_DOOR_CHECK) && vtype == 0 {
        let node_lf = rd::<u32>(veh, 0x670);
        let node_rf = rd::<u32>(veh, 0x668);
        if node_lf != 0 {
            if node_rf == 0 && is_room_for_ped_to_leave_car_o(veh, 10, drv_off) != 0 {
                return take(10, lf);
            }
            if node_rf == 0 {
                return 0;
            }
        } else {
            if node_rf != 0 && is_room_for_ped_to_leave_car_o(veh, 8, drv_off) != 0 {
                return take(8, rf);
            }
            return 0;
        }
    }
    let want = rd::<i32>(door, 0);
    if want != 0 && is_room_for_ped_to_leave_car_o(veh, (want as u32) as i32, drv_off) != 0 {
        return match rd::<i32>(door, 0) {
            10 => {
                write3(out, lf);
                1
            }
            8 => {
                write3(out, rf);
                1
            }
            _ => 0,
        };
    }
    let drv = GPtr::<u8>::from(vehicle.driver().read());
    if !drv.is_null()
        && (ped_groups_are_in_same_group(drv, ped) != 0 || Ped::from(drv).ped_flags().read().bits() & 0x2000_0000 != 0)
    {
        return 0;
    }
    let left_first = vehicle.vehicle_flags().byte_intersects(VehicleFlags::IS_BUS) || !jne_mask(sq(dr), sq(dl), 0x41);
    if left_first {
        if is_room_for_ped_to_leave_car_o(veh, 10, drv_off) != 0 {
            return take(10, lf);
        }
        if is_room_for_ped_to_leave_car_o(veh, 8, psg_off) != 0 {
            return take(8, rf);
        }
        return 0;
    }
    if is_room_for_ped_to_leave_car_o(veh, 8, psg_off) == 0 {
        if is_room_for_ped_to_leave_car_o(veh, 10, drv_off) != 0 {
            return take(10, lf);
        }
        return 0;
    }
    let p0 = GPtr::<u8>::from(vehicle.passengers().at(0).read());
    if !p0.is_null()
        && vtype != 9
        && !HandlingData::from(hd).model_flags().read().contains(HandlingModelFlags::TANDEM_SEATS)
        && (ped_groups_are_in_same_group(p0, ped) != 0
            || Ped::from(p0).ped_flags().read().bits() & 0x2000_0000 != 0
            || vehicle.created_by().read() == 2)
        && is_room_for_ped_to_leave_car_o(veh, 10, drv_off) != 0
    {
        return take(10, lf);
    }
    if vehicle.getting_in_flags().read() & 4 != 0 && is_room_for_ped_to_leave_car_o(veh, 10, drv_off) != 0 {
        return take(10, lf);
    }
    take(8, rf)
}

fn bike_side_entry(ped: Ped, veh: Vehicle, door: GPtr<u8>) -> bool {
    let task = task_manager_get_active_task(ped.intelligence().read().byte_add(4));
    if task_get_type(task) == 0x2BC {
        return false;
    }
    let m = veh.matrix().get();
    if jp5(x(m.right().z().read()).fabs(), x(kf(0x858B1C))) {
        return false;
    }
    let vp_ = read3(if m.is_null() {
        veh.ptr().byte_add(4)
    } else {
        m.ptr().byte_add(0x30)
    });
    let pp = read3(entity_pos(ped.into()));
    let dx = x(pp[0]).fsub_m(vp_[0]);
    let dy = x(pp[1]).fsub_m(vp_[1]);
    let bearing = dx.fchs().fpatan(dy);
    let heading = if m.is_null() {
        x(veh.placement().heading().read())
    } else {
        x(m.forward().x().read()).fchs().fpatan(x(m.forward().y().read()))
    };
    let mut d = bearing.fsub(heading);
    let pi = x(PI.get());
    if !d.fcom(pi).test_any(0x41) {
        d = d.fsub_m(TWO_PI.get());
    } else if !d.fcom(x(MINUS_PI.get())).test_parity(0x05) {
        d = d.fadd_m(TWO_PI.get());
    }
    if jp5(d.fabs(), x(SIXTH_PI.get())) {
        return false;
    }
    let want = rd::<i32>(door, 0);
    if ped_is_player(ped.into()) != 0 {
        let pd = ped.player_data().read();
        if !jne_mask(x(rd::<f32>(pd, 0x14)), x(ONE_AND_A_HALF.get()), 0x41) && want == 0 {
            return true;
        }
    }
    if ped_is_player(ped.into()) == 0
        && (ped.ped_type().read() as u32) != 6
        && (ped.move_state().read() as u32) == 6
        && rd::<i8>(ped.stats().read(), 0x25) > 0x41
        && want == 0
    {
        return true;
    }
    want == 0x12
}

/// "Try door N": unless `checkRoom` and no room (`IsRoomForPedToLeaveCar(v, N, null)`), the door's
/// position and its 2D offset from the ped; found. With more than two doors 11 and 9 are tried
/// again (force-door-check models need an automobile with the door's node; the second / third
/// passenger and flags 2 / 8 as above). Then `*outPos` = the door 8 slot, `*outDoor` = 8, replaced
/// by 11 when its squared distance is smaller (strictly) and by 9 likewise against the winner. The
/// locals are modelled as the original's frame, so the slots the original shares keep their values:
/// the bike path's positions pass through the door 8 slot, the car path's door 8 position through
/// the door 9 slot. Never-written slots read 0 here (stack garbage in the original, written out
/// when nothing was found).
#[hook(addr = 0x650BB0, conv = cdecl, name = "CCarEnterExit::GetNearestCarPassengerDoor", expect = "83 EC 48 53 56 8B 74 24 58 90 E9",
       route = "L2", hazards = "ax-al-return", recs = "enter-car",
       note = "entry chunk 0x401896 (`mov ecx, [esi+0x384]`); with nothing found the original writes uninitialised stack to *outPos (0 here)")]
pub fn get_nearest_car_passenger_door(
    ped: GPtr<u8>,
    veh: GPtr<u8>,
    out_pos: GPtr<u8>,
    out_door: GPtr<u8>,
    check_occupied: u32,
    check_enterable: u32,
    check_room: u32,
) -> u8 {
    let vehicle = Vehicle::from(veh);
    let (occupied, enterable, room) = (check_occupied as u8 != 0, check_enterable as u8 != 0, check_room as u8 != 0);
    let getting_in = |m: u8| enterable && vehicle.getting_in_flags().read() & m != 0;
    let no_room = |d: i32| room && is_room_for_ped_to_leave_car_o(veh, d, GPtr::NULL) == 0;
    let hd = vehicle.handling_data().read();
    let grp = u32::from(rd::<u8>(hd, 0xDE)) + 0x58;
    if grp == 0x67 || grp == 0x68 {
        if getting_in(4) || no_room(8) {
            return 0;
        }
        let mut p = [0f32; 3];
        get_position_to_open_car_door_o(vp(&mut p), veh, 8);
        write3(out_pos, p);
        wr::<i32>(out_door, 0, 8);
        return 1;
    }
    // the frame after `push edi`: d11 at +0xC, d8 at +0x14, d9 at +0x1C, P11 at +0x24, P9 at +0x30, P8 at +0x3C,
    // the rear doors' result at +0x48
    let mut fr = [0u32; 0x54 / 4];
    let far = 999.0f32.to_bits();
    fr[0xC / 4..0x24 / 4].fill(far);
    let mut found = 0u8;
    let pp = || read3(entity_pos(ped));
    // GetPositionToOpenCarDoor into the frame slot `res`, then the copy to `pos` and the offset `d`
    let try_door = |fr: &mut [u32; 0x54 / 4], door: i32, res: usize, pos: usize, d: usize| {
        let mut p = [0f32; 3];
        get_position_to_open_car_door_o(vp(&mut p), veh, door);
        for k in 0..3 {
            fr[res / 4 + k] = p[k].to_bits();
        }
        for k in 0..3 {
            fr[pos / 4 + k] = p[k].to_bits();
        }
        let q = pp();
        fr[d / 4] = f(x(p[0]).fsub_m(q[0])).to_bits();
        fr[d / 4 + 1] = f(x(p[1]).fsub_m(q[1])).to_bits();
    };
    let vtype = vehicle.kind().raw().read() as u32;
    if vtype != 9 && !HandlingData::from(hd).model_flags().read().contains(HandlingModelFlags::TANDEM_SEATS) {
        if !(occupied && vehicle.passengers().at(0).is_some()) && !getting_in(4) && !no_room(8) {
            try_door(&mut fr, 8, 0x30, 0x3C, 0x14);
            found = 1;
        }
    } else if !(occupied && vehicle.passengers().at(0).is_some()) {
        if !getting_in(2) && !no_room(11) {
            try_door(&mut fr, 11, 0x3C, 0x24, 0xC);
            found = 1;
        }
        if !getting_in(8) && !no_room(9) {
            try_door(&mut fr, 9, 0x3C, 0x30, 0x1C);
            found = 1;
        }
    }
    if rd::<i8>(model_info(i32::from(vehicle.model_index().read() as i16)), 0x4C) > 2 {
        let node_ok = |node: isize| {
            !HandlingData::from(vehicle.handling_data().read()).model_flags().read().contains(HandlingModelFlags::FORCE_DOOR_CHECK) || (vtype == 0 && rd::<u32>(veh, node) != 0)
        };
        if node_ok(0x674) && !(occupied && vehicle.passengers().at(1).is_some()) && !getting_in(2) && !no_room(11) {
            try_door(&mut fr, 11, 0x48, 0x24, 0xC);
            found = 1;
        }
        if node_ok(0x66C) && !(occupied && vehicle.passengers().at(2).is_some()) && !getting_in(8) && !no_room(9) {
            try_door(&mut fr, 9, 0x48, 0x30, 0x1C);
            found = 1;
        }
    }
    let v = |o: usize| f32::from_bits(fr[o / 4]);
    let slot = |o: usize| [v(o), v(o + 4), v(o + 8)];
    let sq = |o: usize| x(v(o + 4)).fmul_m(v(o + 4)).fadd(x(v(o)).fmul_m(v(o)));
    write3(out_pos, slot(0x3C));
    wr::<i32>(out_door, 0, 8);
    let mut best = 0x14;
    // fcompp: ST0 = s8, ST1 = s11; `test ah, 0x41; jne` keeps door 8 on <=, == or NaN
    if !jne_mask(sq(0x14), sq(0xC), 0x41) {
        wr::<i32>(out_door, 0, 11);
        write3(out_pos, slot(0x24));
        best = 0xC;
    }
    let sb = x(v(best)).fmul_m(v(best)).fadd(x(v(best + 4)).fmul_m(v(best + 4)));
    if !jne_mask(sb, sq(0x1C), 0x41) {
        wr::<i32>(out_door, 0, 9);
        write3(out_pos, slot(0x30));
    }
    found
}

pub const HOOKS: &[HookReg] = &[
    HOOK_GET_POSITION_TO_OPEN_CAR_DOOR,
    HOOK_IS_ROOM_FOR_PED_TO_LEAVE_CAR,
    HOOK_GET_NEAREST_CAR_DOOR,
    HOOK_GET_NEAREST_CAR_PASSENGER_DOOR,
];

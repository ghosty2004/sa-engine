//! CTrain. Ported from the 1.0 US bytes; gta-reversed as a reading aid.
//!
//! Fields used: `+0x3D0` cruise speed byte (CAutoPilot), `+0x5A4` train speed, `+0x5B8` train flags
//! (bit 5 mission train, bit 6 direction / side of the station), `+0x5D0` previous carriage,
//! `+0x5D4` next carriage.

use sa_core::rdata::{ONE_FIFTIETH};
use sa_core::view::View;
use crate::views::{Train};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{f32_of, ftol32, rd, wr, x};
use crate::views::TrainFlags;


sa_core::globals! {
    list GLOBALS;
    pub static DISABLE_RANDOM_TRAINS @ 0xC38010: u8 = 0;
}

pub use sa_world::bindings::world_remove;
orig! {
    pub fn entity_vdelete(e: GPtr<u8>, flags: u32) = thiscall vslot 0x0 => unported;
}

const NEXT: isize = 0x5D4;
const PREV: isize = 0x5D0;

#[hook(addr = 0x6F5DB0, conv = cdecl, name = "CTrain::DisableRandomTrains", expect = "8A 44 24 04 A2 10 80 C3 00")]
pub fn disable_random_trains(disable: u32) {
    DISABLE_RANDOM_TRAINS.set(disable as u8);
}

#[hook]
impl Train {
    #[hook(addr = 0x6F5CD0, conv = thiscall, name = "CTrain::FindNumCarriagesPulled", expect = "8B 89 D4 05 00 00", this = "CTrain")]
    pub fn find_num_carriages_pulled(self) -> u32 {
        let mut n = 0u32;
        let mut c = self.next_carriage().get().ptr();
        while !c.is_null() {
            c = rd::<GPtr<u8>>(c, NEXT);
            n = n.wrapping_add(1);
        }
        n
    }

    #[hook(addr = 0x6F5DC0, conv = cdecl, name = "CTrain::RemoveOneMissionTrain", expect = "56 8B 74 24 08")]
    pub fn remove_one_mission_train(train: Train) {
        let mut c = train;
        while !c.is_null() {
            let next = rd::<GPtr<u8>>(c.into(), NEXT);
            world_remove(c.into());
            entity_vdelete(c.into(), 1);
            c = next.into();
        }
    }

    #[hook(addr = 0x6F5DF0, conv = cdecl, name = "CTrain::ReleaseOneMissionTrain", expect = "8B 44 24 04 85 C0")]
    pub fn release_one_mission_train(train: Train) {
        let mut c = train;
        while !c.is_null() {
            wr::<u8>(c.into(), 0x5B8, rd::<u8>(c.into(), 0x5B8) & 0xDF);
            c = (rd::<GPtr<u8>>(c.into(), NEXT)).into();
        }
    }

    #[hook(addr = 0x6F5E20, conv = cdecl, name = "CTrain::SetTrainSpeed", expect = "D9 44 24 08 8B 44 24 04")]
    pub fn set_train_speed(train: Train, speed: f32) {
        let v = x(speed).fmul_m(ONE_FIFTIETH.get());
        train.train_speed().write(v.to_f32());
        if !train.train_flags().byte_intersects(TrainFlags::CLOCKWISE_DIRECTION) {
            train.train_speed().write(v.fchs().to_f32());
        }
    }

    #[hook(addr = 0x6F5E50, conv = cdecl, name = "CTrain::SetTrainCruiseSpeed", expect = "D9 44 24 08 E8 E7 BC 12 00")]
    pub fn set_train_cruise_speed(train: Train, speed: f32) {
        train.auto_pilot().cruise_speed().write(ftol32(x(speed)) as u8);
    }

    #[hook(addr = 0x6F5E70, conv = cdecl, name = "CTrain::FindCaboose", expect = "8B 44 24 04 8B 88 D4 05 00 00")]
    pub fn find_caboose(train: Train) -> GPtr<u8> {
        let mut t = train;
        loop {
            let n = rd::<GPtr<u8>>(t.into(), NEXT);
            if n.is_null() {
                return t.into();
            }
            t = n.into();
        }
    }

    #[hook(addr = 0x6F5E90, conv = cdecl, name = "CTrain::FindEngine", expect = "8B 44 24 04 8B 88 D0 05 00 00")]
    pub fn find_engine(train: Train) -> GPtr<u8> {
        let mut t = train;
        loop {
            let n = rd::<GPtr<u8>>(t.into(), PREV);
            if n.is_null() {
                return t.into();
            }
            t = n.into();
        }
    }

    #[hook(addr = 0x6F5EB0, conv = cdecl, name = "CTrain::FindCarriage", expect = "8A 54 24 08 8B 44 24 04")]
    pub fn find_carriage(train: Train, n: u32) -> GPtr<u8> {
        let n = n as u8;
        let mut t = train;
        let mut k = 0u8;
        while k < n {
            t = (rd::<GPtr<u8>>(t.into(), NEXT)).into();
            if t.is_null() {
                return GPtr::NULL;
            }
            k = k.wrapping_add(1);
        }
        t.into()
    }

    /// Only AL is written (EAX's upper bytes are the caller's).
    #[hook(addr = 0x6F5EF0, conv = thiscall, name = "CTrain::FindSideStationIsOn", expect = "8A 81 B8 05 00 00", this = "CTrain")]
    pub fn find_side_station_is_on(self) -> u8 {
        (rd::<u8>(self.ptr(), 0x5B8) >> 6) & 1
    }

    #[hook(addr = 0x6F5EE0, conv = thiscall, name = "CTrain::IsRoomForPedToLeaveCar", expect = "B0 01 C2 08 00", this = "CTrain")]
    pub fn is_room_for_ped_to_leave_car(self, _door: u32, _offset: GPtr<u8>) -> u8 {
        1
    }

    /// Was closed and the angle changed (+4 != +0xC, unordered counts): `SetAtomicFlagCB(0x400)`
    /// and, with a ped, a quiet sound event (60.0); was open and ratio == 0.0 with a ped: the event
    /// with 120.0 (no door status change, unlike CAutomobile; `playSound` is never read). The
    /// Streak carriage (570) slides: `y = (+0 - +4) * ratio + +4` with the saved x / z; other
    /// models rotate about the door axis (+0xA, unchecked: the original indexes its stack, where
    /// the matrix follows the rotation vector) and add the saved position.
    #[hook(addr = 0x6F6370, conv = thiscall, name = "CTrain::OpenDoor", expect = "64 A1 00 00 00 00 6A FF 68 F8 8A 84 00",
           this = "CTrain", route = "L2", hazards = "heap-writes",
           note = "writes the door frame's RwMatrix; the SEH frame is not reproduced")]
    pub fn open_door(self, ped: GPtr<u8>, _node: i32, door: u32, ratio: f32, _play_sound: u32) {
        use crate::automobile2::{
            add_sound_quiet_event, door_is_closed, door_open, matrix_ctor_attach, matrix_dtor, matrix_set_rotate,
            matrix_update_rw, rw_frame_for_all_objects,
        };
        use sa_core::bindings::matrix_set_translate;
        let node: isize = match door {
            2 => 1,
            3 => 2,
            _ => return,
        };
        let frame = GPtr::<u8>::from(self.train_nodes().at(node as usize).read());
        if frame.is_null() {
            return;
        }
        // the original's stack: the rotation vector, then the CMatrix (0x48 bytes)
        let mut st = [0u32; 3 + 18];
        let base = GPtr::from_raw(st.as_mut_ptr()).cast::<u8>();
        let mp = base.byte_add(0xC);
        matrix_ctor_attach(mp, frame.byte_add(0x10), 0);
        let pos0 = [rd::<f32>(mp, 0x30), rd::<f32>(mp, 0x34), rd::<f32>(mp, 0x38)];
        let d = self.ptr().byte_add(0x5D8 + 0x18 * door as isize);
        let was_closed = door_is_closed(d.into()) != 0;
        if was_closed {
            rw_frame_for_all_objects(GPtr::<u8>::from(self.train_nodes().at(node as usize).read()), 0x4C_7BB0, 0x400);
        }
        door_open(d, ratio);
        if was_closed {
            if x(rd::<f32>(d, 4)).fcom(x(rd::<f32>(d, 0xC))).test_parity(0x44) {
                rw_frame_for_all_objects(GPtr::<u8>::from(self.train_nodes().at(node as usize).read()), 0x4C_7B90, 0x400);
                if !ped.is_null() {
                    add_sound_quiet_event(ped, 60.0);
                }
            }
        } else if !x(ratio).fcom(x(0.0)).test_parity(0x44) && !ped.is_null() {
            add_sound_quiet_event(ped, 120.0);
        }
        if self.model_index().read() == 0x23A {
            let a = x(rd::<f32>(d, 4));
            let y = f32_of(x(rd::<f32>(d, 0)).fsub(a).fmul_m(ratio).fadd(a));
            matrix_set_translate(mp, pos0[0], y, pos0[2]);
        } else {
            let axis = rd::<u8>(d, 0xA) as isize;
            if axis < 21 {
                wr::<f32>(base, 4 * axis, rd::<f32>(d, 0xC));
            }
            let (rx, ry, rz) = (rd::<f32>(base, 0), rd::<f32>(base, 4), rd::<f32>(base, 8));
            matrix_set_rotate(mp, rx, ry, rz);
            for (k, p) in pos0.iter().enumerate() {
                let o = 0x30 + 4 * k as isize;
                wr::<f32>(mp, o, f32_of(x(rd::<f32>(mp, o)).fadd_m(*p)));
            }
        }
        matrix_update_rw(mp);
        matrix_dtor(mp);
    }
}

/// `CTrain::FindNextStationPositionInDirection(forward, position, &stationPos, &station)` (0x6F5F00, cdecl):
/// the first of the six stations beyond `position` (none: 0), one back when not `forward` (wrapping). Within
/// 100 of it, one further in the direction (wrapping). Writes the station and its distance.
/// Native only: the station loop branches back into the first five bytes.
#[sa_core::native(addr = 0x6F5F00, conv = cdecl, name = "CTrain::FindNextStationPositionInDirection")]
pub fn find_next_station_position_in_direction(forward: u8, position: f32, out_pos: GPtr<f32>, out: GPtr<i32>) {
    let dist = |i: i32| crate::train2::STATION_DIST.ptr().cast::<f32>().wrapping_index(i).read();
    let mut i = (0..6).find(|&i| dist(i) > position).unwrap_or(0);
    if forward == 0 {
        i -= 1;
        if i < 0 {
            i += 6;
        }
    }
    if ((position as f64) - (dist(i) as f64)).abs() < sa_core::rdata::HUNDRED.ptr().read() as f64 {
        i += if forward != 0 { 1 } else { -1 };
        if i < 0 {
            i += 6;
        }
        if i >= 6 {
            i = 0;
        }
    }
    out.write(i);
    out_pos.write(dist(i));
}

pub const HOOKS: &[HookReg] = &[
    HOOK_TRAIN_OPEN_DOOR,
    HOOK_DISABLE_RANDOM_TRAINS,
    HOOK_TRAIN_FIND_NUM_CARRIAGES_PULLED,
    HOOK_TRAIN_REMOVE_ONE_MISSION_TRAIN,
    HOOK_TRAIN_RELEASE_ONE_MISSION_TRAIN,
    HOOK_TRAIN_SET_TRAIN_SPEED,
    HOOK_TRAIN_SET_TRAIN_CRUISE_SPEED,
    HOOK_TRAIN_FIND_CABOOSE,
    HOOK_TRAIN_FIND_ENGINE,
    HOOK_TRAIN_FIND_CARRIAGE,
    HOOK_TRAIN_FIND_SIDE_STATION_IS_ON,
    HOOK_TRAIN_IS_ROOM_FOR_PED_TO_LEAVE_CAR,
];

/// Every `#[native]` of this module.
pub const NATIVES: &[sa_core::abi::NativeReg] = &[NATIVE_FIND_NEXT_STATION_POSITION_IN_DIRECTION];

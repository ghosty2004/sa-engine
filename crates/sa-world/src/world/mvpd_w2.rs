//! WRITER-MVP-D (helper-world) WORLD ports, batch `mvpd-world-2`: `CGameLogic` skip / update logic and other
//! per-frame WORLD functions. Ported from the 1.0 US bytes (the exe wins over gta-reversed).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use super::common::{ftol32, g, rd, wr, x};

use crate::bindings::automobile_place_on_road_properly;
use crate::bindings::bike_place_on_road_properly;
use crate::bindings::get_task_swim as ped_intelligence_get_task_swim;
use crate::bindings::hud_set_message;
use crate::bindings::placeable_get_heading;
use crate::bindings::tm_find_active_task_by_type as task_manager_find_active_task_by_type;
use crate::bindings::vector_mul_scalar as vector_mul;
use sa_core::bindings::add_big_message as messages_add_big_message;
use sa_core::bindings::camera_fade;
use sa_core::bindings::camera_set_fade_colour;
use sa_core::bindings::find_player_coors;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_core::bindings::game_logic_pass_time;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_core::bindings::streaming_load_scene;
use sa_core::bindings::streaming_load_scene_collision;
use sa_core::bindings::text_get;
use sa_core::bindings::timer_resume;
use sa_core::bindings::timer_suspend;
use crate::bindings::clear_space_for_mission_entity;
use crate::bindings::find_ground_z_for_coord;
use crate::bindings::placeable_set_heading;
use crate::bindings::skip_can_be_activated as skip_can_be_activated_o;
use sa_core::views::MatrixLink;
use sa_core::rdata::HUNDRED_THOUSAND;
use sa_core::rdata::FOURTEEN;
use sa_core::rdata::ZERO_POINT_9090909;
use sa_core::rdata::ZERO_POINT_48;
use crate::globals::SHOW_UPDATE_STATS;
use crate::world::gamelogic::SKIP_HEADING;
use crate::globals::STAT_UPDATE_MESSAGE_DISPLAYED;
use sa_core::shared_globals::NUM_MENUS_IN_USE;
orig! {
    /// entity virtual +0x38 (`Teleport(CVector, bool)`)
    fn v_teleport(e: GPtr<u8>, x: f32, y: f32, z: f32, b: u32) = thiscall vslot 0x38 => unported;
}

/// `CGameLogic::SkipState` (0x96A8A0): 0 none, 1 available, 2 fading out, 3 fading in, 4 available (swim), 5
/// waiting for the script
const SKIP_STATE: usize = 0x96A8A0;
/// `CGameLogic::SkipPosition` (0x96A8D4)
const SKIP_POSITION: usize = 0x96A8D4;
/// `TheCamera` (0xB6F028)
const THE_CAMERA: usize = 0xB6F028;

/// `CGameLogic::SkipCanBeActivated()` (0x4415C0 -> .HOODLUM 0x1564860, cdecl, bool in AL): false while
/// 0xB72914 or `TheCamera` +0x51 (0xB6F079) is set or the skip state is not 1/4. In a car, bike, monster truck
/// or quad (type 0, 1, 2, 9) or a BMX (10) the skip is allowed when no skip vehicle (0x96A898) is set or it is
/// the player's vehicle; otherwise (no vehicle, another type or vehicle) only in state 4 while swimming.
/// The BMX check's `FindPlayerVehicle` is called through the protection's computed-return trick (target
/// `0x2B70680 ror 3` = 0x56E0D0); its second argument is the protection routine's leftover EAX, passed here
/// as `false` (only a set remote vehicle could tell the difference).
#[hook(addr = 0x4415C0, conv = cdecl, name = "CGameLogic::SkipCanBeActivated", expect = "E9 9B 32 12 01",
       route = "L2", hazards = "none",
       note = "BMX FindPlayerVehicle(-1, leftover EAX of the protection call) modelled with false")]
pub fn game_logic_skip_can_be_activated() -> u8 {
    if (CURR_AREA.get() as u32) != 0 || g::<u8>(0xB6F079).read() != 0 {
        return 0;
    }
    let st = crate::world::gamelogic::SKIP_STATE.get() as u32;
    if st != 1 && st != 4 {
        return 0;
    }
    let mut vehicle_ok = false;
    if !find_player_vehicle(-1, 0).is_null() {
        vehicle_ok = rd::<u32>(find_player_vehicle(-1, 0), 0x594) == 9
            || rd::<u32>(find_player_vehicle(-1, 0), 0x594) == 0
            || rd::<u32>(find_player_vehicle(-1, 0), 0x594) == 1
            || rd::<u32>(find_player_vehicle(-1, 0), 0x594) == 2
            || rd::<u32>(find_player_vehicle(-1, 0), 0x594) == 10;
    }
    if vehicle_ok {
        let sv = SKIP_VEHICLE.get();
        if sv.is_null() || sv == find_player_vehicle(-1, 0) {
            return 1;
        }
    }
    if (crate::world::gamelogic::SKIP_STATE.get() as u32) != 4 {
        return 0;
    }
    let ped = find_player_ped(-1);
    (!ped_intelligence_get_task_swim(rd::<GPtr<u8>>(ped, 0x47C)).is_null()) as u8
}

/// `CGameLogic::UpdateSkip()` (0x442480, cdecl).
///
/// In state 1 the skip is cancelled (state 0) when the player is within 25 units (2D, `fsqrt`) of the skip
/// position; in states 1/4 also 35 s after the skip timer. Then by state: 1/4: when the skip can be activated,
/// pad 0's button +0x16 is just pressed (+0x46 clear) and the player has no active task 0x2C0, state 2, pad
/// +0x10F bit 0 set, black fade out over 2.5 s, timer `now + 3000` and the big message of key 0x859870 (4500 ms,
/// style 1). 2: after the timer, with the timer suspended, the scene at the skip position is loaded; the
/// player's vehicle (or, on foot, the ped) is cleared space for and teleported there: the vehicle gets heading
/// `0x96A8A4 * pi/180`, is placed on the road (bikes, class 9; cars, class 0), gets move speed `forward * 0.4`
/// and the camera's heading slot (`TheCamera.m_aCams[active]` +0x230) `heading - pi/2`; the ped gets `z =
/// ground + 1`. Timer `now + 1500`, `CHud::SetMessage(null)`, timer resumed, `PassTime(dist * 0.05 + 23)`;
/// state 5 (pad bit cleared) when 0x96A894 is set, else a 1.5 s fade in and state 3. 3: after the timer, state 0
/// and the pad bit cleared.
#[hook(addr = 0x442480, conv = cdecl, name = "CGameLogic::UpdateSkip", expect = "A1 A0 A8 96 00",
       route = "L2", hazards = "heap-writes,x87-transcendental",
       note = "the fsqrt distance feeds PassTime's minutes")]
pub fn game_logic_update_skip() {
    let state = g::<u32>(SKIP_STATE);
    let now = || TIME_MS.get();
    let mut tmp = [0f32; 3];
    let tp = GPtr::from_raw(&mut tmp).cast::<u8>();
    let dist2d = |p: GPtr<u8>| {
        let dx = x(rd::<f32>(p, 0)).fsub_m(g::<f32>(SKIP_POSITION).read());
        let dy = x(rd::<f32>(p, 4)).fsub_m(g::<f32>(SKIP_POSITION + 4).read());
        dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt()
    };
    let mut st = state.read();
    let mut cancel = false;
    if st == 1 {
        let p = GPtr::<f32>::cast::<u8>(find_player_coors(tp.cast::<f32>(), -1));
        if !dist2d(p).fcom(x(TWENTY_FIVE.get())).test_parity(5) {
            cancel = true;
        } else {
            st = state.read();
        }
    }
    if !cancel && (st == 4 || st == 1) && now() > SKIP_TIMER.get().wrapping_add(0x88B8) {
        cancel = true;
    }
    if cancel {
        st = 0;
        state.write(0);
    }
    let cam = GPtr::<u8>::from_addr(THE_CAMERA);
    match st {
        1 | 4 => {
            if skip_can_be_activated_o() == 0 {
                return;
            }
            let pad = pad_get_pad(0);
            if rd::<u16>(pad, 0x16) == 0 || rd::<u16>(pad, 0x46) != 0 {
                return;
            }
            let ped = find_player_ped(-1);
            if !task_manager_find_active_task_by_type(rd::<GPtr<u8>>(ped, 0x47C).byte_add(4), 0x2C0).is_null() {
                return;
            }
            state.write(2);
            let pad = pad_get_pad(0);
            wr::<u8>(pad, 0x10F, rd::<u8>(pad, 0x10F) | 1);
            camera_set_fade_colour(cam, 0, 0, 0);
            camera_fade(cam, f32::from_bits(0x4020_0000), 0);
            SKIP_TIMER.set(now().wrapping_add(0xBB8));
            let s = text_get(GPtr::from_addr(0xC1B340), GPtr::from_addr(0x859870));
            messages_add_big_message(s, 0x1194, 1);
        }
        2 => {
            if now() <= SKIP_TIMER.get() {
                return;
            }
            timer_suspend();
            let pos = GPtr::<u8>::from_addr(SKIP_POSITION);
            streaming_load_scene_collision(pos);
            streaming_load_scene(pos.cast::<u32>());
            let p = GPtr::<f32>::cast::<u8>(find_player_coors(tp.cast::<f32>(), -1));
            let dist = dist2d_rev(p).to_f32();
            let (px, py, pz) = (g::<f32>(SKIP_POSITION).read(), g::<f32>(SKIP_POSITION + 4).read(), g::<f32>(SKIP_POSITION + 8).read());
            if !find_player_vehicle(-1, 0).is_null() {
                clear_space_for_mission_entity(pos, find_player_vehicle(-1, 0));
                let v = find_player_vehicle(-1, 0);
                v_teleport(v, px, py, pz, 0);
                let h = x(SKIP_HEADING.ptr().cast::<f32>().read()).fmul_m(PI_OVER_180.get()).to_f32();
                placeable_set_heading(find_player_vehicle(-1, 0), h);
                if rd::<u32>(find_player_vehicle(-1, 0), 0x590) == 9 {
                    bike_place_on_road_properly(find_player_vehicle(-1, 0));
                } else if rd::<u32>(find_player_vehicle(-1, 0), 0x590) == 0 {
                    automobile_place_on_road_properly(find_player_vehicle(-1, 0));
                }
                let fwd = rd::<GPtr<u8>>(find_player_vehicle(-1, 0), 0x14).byte_add(0x10);
                let mut out = [0f32; 3];
                let r = vector_mul(GPtr::from_raw(&mut out).cast(), fwd, f32::from_bits(0x3ECC_CCCD));
                let sp = find_player_vehicle(-1, 0).byte_add(0x44);
                wr::<u32>(sp, 0, rd::<u32>(r, 0));
                wr::<u32>(sp, 4, rd::<u32>(r, 4));
                wr::<u32>(sp, 8, rd::<u32>(r, 8));
                let hd = placeable_get_heading(find_player_vehicle(-1, 0));
                let c = X87::from_f64_exact(hd).fsub_m(HALF_PI.get()).to_f32();
                let active = CAMERA_ACTIVE_CAM.get() as usize;
                g::<f32>(0xB6F258 + 0x238 * active).write(c);
            } else {
                clear_space_for_mission_entity(pos, find_player_ped(-1));
                let ped = find_player_ped(-1);
                v_teleport(ped, px, py, pz, 0);
                let ped = find_player_ped(-1);
                let m = rd::<GPtr<u8>>(ped, 0x14);
                let at = if m.is_null() { ped.byte_add(4) } else { m.byte_add(0x30) };
                let gz = find_ground_z_for_coord(g::<f32>(SKIP_POSITION).read(), g::<f32>(SKIP_POSITION + 4).read());
                wr::<f32>(at, 8, X87::from_f64_exact(gz).fadd_m(ONE.get()).to_f32());
            }
            SKIP_TIMER.set(now().wrapping_add(0x5DC));
            hud_set_message(GPtr::NULL);
            timer_resume();
            let minutes = ftol32(x(dist).fmul_m(ONE_TWENTIETH.get()).fadd_m(TWENTY_THREE.get()));
            game_logic_pass_time(minutes as u32);
            if SKIP_TO_BE_FINISHED_BY_SCRIPT.get() != 0 {
                state.write(5);
                let pad = pad_get_pad(0);
                wr::<u8>(pad, 0x10F, rd::<u8>(pad, 0x10F) & 0xFE);
                return;
            }
            camera_set_fade_colour(cam, 0, 0, 0);
            camera_fade(cam, f32::from_bits(0x3FC0_0000), 1);
            state.write(3);
        }
        3 => {
            if now() <= SKIP_TIMER.get() {
                return;
            }
            state.write(0);
            let pad = pad_get_pad(0);
            wr::<u8>(pad, 0x10F, rd::<u8>(pad, 0x10F) & 0xFE);
        }
        _ => {}
    }
}

/// The state-2 distance: `sqrt(dy*dy + dx*dx)` with `dx = skip.x - p.x`, `dy = skip.y - p.y` (the reverse
/// subtraction of the state-1 check).
fn dist2d_rev(p: GPtr<u8>) -> X87 {
    let dx = x(g::<f32>(SKIP_POSITION).read()).fsub_m(rd::<f32>(p, 0));
    let dy = x(g::<f32>(SKIP_POSITION + 4).read()).fsub_m(rd::<f32>(p, 4));
    dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt()
}

use crate::bindings::get_stat_value as stats_get_stat_value;
use crate::bindings::hud_help_message_displayed;
use crate::bindings::is_stat_capped as stats_is_stat_capped;
use crate::bindings::simple_transform_update_rw_matrix;
use crate::bindings::stats_find_max_number_of_group_members;
use crate::bindings::entity_update_rw_frame;
use sa_core::bindings::matrix_mul_vec;
use sa_core::bindings::matrix_update_rw_matrix;
use crate::bindings::garages_is_model_index_a_door;
use crate::bindings::ropes_find_rope;
use crate::bindings::ropes_register_rope;
orig! {
    /// `CSetPiece::Update()` (0x499A80)
    fn set_piece_update(p: GPtr<u8>) = thiscall 0x499A80 => unported;
    /// `CObject::ProcessSamSiteBehaviour()` (0x5A07D0)
    fn object_process_sam_site_behaviour(o: GPtr<u8>) = thiscall 0x5A07D0 => crate::world::object_sam_site::object_process_sam_site_behaviour;
    /// `CObject::ProcessTrainCrossingBehaviour()` (0x5A0B50)
    fn object_process_train_crossing_behaviour(o: GPtr<u8>) = thiscall 0x5A0B50 => unported;
    /// `CObject::ProcessGarageDoorBehaviour()` (0x44A4D0)
    fn object_process_garage_door_behaviour_o(o: GPtr<u8>) = thiscall 0x44A4D0 => crate::world::mvpd_w2::object_process_garage_door_behaviour;
    /// `CGarages::FindGarageForObject(CObject*)` (0x44A240, cdecl)
    fn garages_find_garage_for_object(o: GPtr<u8>) -> u32 = cdecl 0x44A240 => unported;
    /// `CGarage::BuildRotatedDoorMatrix(CEntity*, float)` (0x4479F0, cdecl)
    fn garage_build_rotated_door_matrix(e: GPtr<u8>, t: f32) = cdecl 0x4479F0 => crate::world::mvpb_world3::garage_build_rotated_door_matrix;
    /// `CHud::SetHelpMessageStatUpdate(eStatUpdateState, uint16 stat, float change, float max)` (0x588D40, cdecl)
    fn hud_set_help_message_stat_update(state: u32, stat: u32, change: f32, max: f32) = cdecl 0x588D40 => unported;
}

/// `CSetPieces::Update()` (0x49AA00 -> .HOODLUM 0x1569C50, cdecl): every frame updates the eighth of the set
/// pieces (`NumSetPieces` 0xA957FC) selected by `frame & 7`: indices `n*f/8 .. n*(f+1)/8` (signed divisions;
/// the end re-read every iteration). The array base comes from the protection routine 0xCB73E0's return value,
/// which is `CSetPieces::aSetPieces` (0xA95818, 0x20-byte entries).
#[hook(addr = 0x49AA00, conv = cdecl, name = "CSetPieces::Update", expect = "E9 4B F2 0C 01",
       route = "L2", hazards = "none",
       note = "array base taken as 0xA95818 (the protection routine's return value)")]
pub fn set_pieces_update() {
    let f = (FRAME_COUNTER.get() & 7) as i32;
    let n = || NUM_SET_PIECES.get() as i32;
    let mut i = n().wrapping_mul(f) / 8;
    while i < n().wrapping_mul(f + 1) / 8 {
        set_piece_update(GPtr::from_addr(0xA95818 + 0x20 * i as usize));
        i += 1;
    }
}

/// `CObject::ProcessControlLogic()` (0x5A29A0): SAM sites (models 0x8CD6AC/0x8CD6B0) and train crossings
/// (0x8CD6B4/0x8CD6B8) run their behaviour; the three crane models (0x8CD6BC/0x8CD6C0/0x8CD6C4) register their
/// rope (`CRopes::RegisterRope(this, type, matrix * offset + (0, 0, slack), false, segments, 1, this, 20000)`):
/// with an existing rope (`FindRope(this)`, 0x328-byte ropes at 0xB76BC0) `segments = _ftol(+0x14 * 32)` and
/// `slack = f32(+0x0 * +0x14 - segments * +0x4)`, else 0; type 4 with offset (0, 36.64, -1.69), type 5/7 (by
/// `0 > pos.x`) with offset 0, type 6 with offset (0, 0, 59). Garage doors then run
/// `ProcessGarageDoorBehaviour`.
#[hook(addr = 0x5A29A0, conv = thiscall, name = "CObject::ProcessControlLogic", this = "CObject", expect = "83 EC 28 53 56 57 8B F9",
       route = "L2", hazards = "heap-writes")]
pub fn object_process_control_logic(this: GPtr<u8>) {
    let object = Object::from(this);
    let m = || object.model_index().read() as i16 as i32;
    let mid = |a: usize| g::<u16>(a).read() as i32;
    if m() == mid(0x8CD6AC) || m() == mid(0x8CD6B0) {
        object_process_sam_site_behaviour(this);
    }
    if m() == mid(0x8CD6B4) || m() == mid(0x8CD6B8) {
        object_process_train_crossing_behaviour(this);
    }
    if m() == mid(0x8CD6BC) || m() == mid(0x8CD6C0) || m() == mid(0x8CD6C4) {
        let mut slack = 0f32;
        let mut segs: u32 = 0;
        let idx = ropes_find_rope(this);
        let zero = ZERO.get();
        let mut off = [zero, zero, zero];
        if idx >= 0 {
            let r = GPtr::<u8>::from_addr(0xB76BC0 + 0x328 * idx as usize);
            segs = ftol32(x(rd::<f32>(r, 0x14)).fmul_m(THIRTY_TWO.get())) as u32;
            let a = x(rd::<f32>(r, 0)).fmul_m(rd::<f32>(r, 0x14));
            slack = a.fsub(X87::from_i32(segs as i32).fmul_m(rd::<f32>(r, 4))).to_f32();
        }
        let ty = if m() == mid(0x8CD6BC) {
            off = [zero, f32::from_bits(0x4212_8F5C), f32::from_bits(0xBFD8_51EC)];
            4
        } else if m() == mid(0x8CD6C0) {
            let mat = GPtr::<u8>::from(object.matrix().read());
            let pos = if mat.is_null() { this.byte_add(4) } else { mat.byte_add(0x30) };
            if x(zero).fcom(x(rd::<f32>(pos, 0))).test_any(0x41) { 7 } else { 5 }
        } else {
            off = [zero, zero, f32::from_bits(0x426C_0000)];
            6
        };
        let mut out = [0f32; 3];
        let o = matrix_mul_vec(GPtr::from_raw(&mut out).cast(), GPtr::<u8>::from(object.matrix().read()), GPtr::from_raw(&mut off).cast());
        let (px, py) = (rd::<f32>(o, 0), rd::<f32>(o, 4));
        let pz = x(rd::<f32>(o, 8)).fadd_m(slack).to_f32();
        ropes_register_rope(this, ty, px, py, pz, 0, segs, 1, this, 0x4E20);
    }
    if garages_is_model_index_a_door(object.model_index().read() as i16 as i32) != 0 {
        object_process_garage_door_behaviour_o(this);
    }
}

/// `CObject::ProcessGarageDoorBehaviour()` (0x44A4D0): finds the door's garage once (+0x147, -1 unknown); with
/// one (`CGarages::aGarages` 0x96C048, 0xD8 bytes: door position +0x38, type +0x4C, flags +0x4E) the door is
/// moved relative to the position of the entity at +0x170, by `h = colmodel height - 0x858B1C`: rotating doors
/// (flag 8) rise `h * door * 0x8599A4` and get `BuildRotatedDoorMatrix(door or -door with flag 0x10)`; type
/// 0x2C sinks by `h * door`; type 0x2D slides along x by `door * right.x * 0x859030`; others rise
/// `h * door * 0x8599A0`. Flag 0x40 is copied into the entity's +0x1C bit 0, then the RW matrix and frame are
/// updated (inlined `UpdateRwMatrix`, tail `UpdateRwFrame`).
#[hook(addr = 0x44A4D0, conv = thiscall, name = "CObject::ProcessGarageDoorBehaviour", this = "CObject", expect = "83 EC 10 56 8B F1",
       route = "L2", hazards = "heap-writes")]
pub fn object_process_garage_door_behaviour(this: Object) {
    if ((this.garage_door_garage_index().read() as u8) as i8) < 0 {
        this.garage_door_garage_index().write((garages_find_garage_for_object(this.into()) as u8) as i8);
    }
    let gi = (this.garage_door_garage_index().read() as u8) as i8;
    if gi < 0 {
        return;
    }
    let base = this.dummy_object().get();
    let bm = base.matrix().get();
    let bp = if bm.is_null() { base.ptr().byte_add(4) } else { bm.ptr().byte_add(0x30) };
    let (bx, bz) = (rd::<f32>(bp, 0), rd::<f32>(bp, 8));
    let mi = g::<GPtr<u8>>(0xA9B0C8 + 4 * (this.model_index().read() as i16) as isize as usize).read();
    let col = rd::<GPtr<u8>>(mi, 0x14);
    let h = x(rd::<f32>(col, 0x14)).fsub_m(rd::<f32>(col, 8)).fsub_m(ONE_TENTH.get());
    let gar = GPtr::<u8>::from_addr((0x96C048 + 0xD8 * gi as isize) as usize);
    let door = rd::<f32>(gar, 0x38);
    let mat = this.matrix().get().ptr();
    if rd::<u8>(gar, 0x4E) & 8 != 0 {
        MatrixLink::from(mat).pos().z().write(h.fmul_m(door).fmul_m(ZERO_POINT_48.get()).fadd_m(bz).to_f32());
        let gar = GPtr::<u8>::from_addr((0x96C048 + 0xD8 * (this.garage_door_garage_index().read() as u8) as i8 as isize) as usize);
        let mut t = rd::<f32>(gar, 0x38);
        if rd::<u8>(gar, 0x4E) & 0x10 != 0 {
            t = x(t).fchs().to_f32();
        }
        garage_build_rotated_door_matrix(this.into(), t);
    } else if rd::<u8>(gar, 0x4C) == 0x2C {
        MatrixLink::from(mat).pos().z().write(x(bz).fsub(h.fmul_m(door)).to_f32());
    } else if rd::<u8>(gar, 0x4C) == 0x2D {
        let v = x(door).fmul_m(MatrixLink::from(mat).right().x().read()).fmul_m(FOURTEEN.get());
        MatrixLink::from(mat).pos().x().write(x(bx).fsub(v).to_f32());
    } else {
        MatrixLink::from(mat).pos().z().write(h.fmul_m(door).fmul_m(ZERO_POINT_9090909.get()).fadd_m(bz).to_f32());
    }
    let gar = GPtr::<u8>::from_addr((0x96C048 + 0xD8 * (this.garage_door_garage_index().read() as u8) as i8 as isize) as usize);
    let bit = ((rd::<u8>(gar, 0x4E) as u32) >> 6) & 1;
    this.flags().write(EntityFlags::from_bits_retain((this.flags().read().bits() & !1) | bit));
    let rw = this.rw_object().read();
    if !rw.is_null() {
        let m = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
        let mat = this.matrix().get();
        if mat.is_null() {
            simple_transform_update_rw_matrix(this.ptr().byte_add(4), m);
        } else {
            matrix_update_rw_matrix(mat.into(), m);
        }
    }
    entity_update_rw_frame(this.into());
}

/// `CStats::DisplayScriptStatUpdateMessage(eStatUpdateState, eStats, float change)` (0x55B980, cdecl): unless
/// pad 0 +0x117, `!0x8CDE56`, 0xB6F065, a displayed help message, 0xB794D4 or 0xBA82E3 (all of which clear
/// 0xB794D4), and unless the stat is capped at 1000 or more, shows `CHud::SetHelpMessageStatUpdate(state, stat,
/// change, max)` with max 10 for stat 0xD2, 1000 for stat 0x40, 1000 for the progress stats (0x15..0x19,
/// 0x45..0x4F, 0x51, 0xA0, 0xA4, 0xA5, 0xDF, 0xE1, 0xE5, 0xE6, 0xE9) only when `change > 1` (or NaN), 100 for
/// 0xFC..0x101, and for 0x150 (gang recruits, with a player ped) the smaller of
/// `FindMaxNumberOfGroupMembers()` and the player data's byte +0x43.
#[hook(addr = 0x55B980, conv = cdecl, name = "CStats::DisplayScriptStatUpdateMessage", expect = "51 56 6A 00 E8 E7 41 FE FF",
       route = "L2", hazards = "none")]
pub fn stats_display_script_stat_update_message(state: u32, stat: u32, change: f32) {
    let flag = STAT_UPDATE_MESSAGE_DISPLAYED.ptr();
    if rd::<u8>(pad_get_pad(0), 0x117) != 0
        || SHOW_UPDATE_STATS.get() == 0
        || CAMERA_WIDE_SCREEN_ON.get() != 0
        || hud_help_message_displayed() != 0
        || flag.read() != 0
        || NUM_MENUS_IN_USE.get() != 0
    {
        flag.write(0);
        return;
    }
    if stats_is_stat_capped(stat) != 0
        && !X87::from_f64_exact(stats_get_stat_value(stat as u16)).fcom(x(THOUSAND.get())).test_any(1)
    {
        return;
    }
    let progress = |s: u32| {
        matches!(s, 0x15..=0x19 | 0x45..=0x4F | 0x51 | 0xA0 | 0xA4 | 0xA5 | 0xDF | 0xE1 | 0xE5 | 0xE6 | 0xE9)
    };
    let max = match stat {
        0xD2 => f32::from_bits(0x4120_0000),
        0x40 => f32::from_bits(0x447A_0000),
        s if progress(s) => {
            if !x(change).fcom(x(ONE.get())).test_parity(0x41) {
                return;
            }
            f32::from_bits(0x447A_0000)
        }
        0xFC..=0x101 => f32::from_bits(0x42C8_0000),
        0x150 => {
            if find_player_ped(-1).is_null() {
                return;
            }
            let ped = find_player_ped(-1);
            let n = rd::<u8>(rd::<GPtr<u8>>(ped, 0x480), 0x43) as i32;
            if (stats_find_max_number_of_group_members() as i32) < n {
                X87::from_i32(stats_find_max_number_of_group_members() as i32).to_f32()
            } else {
                let ped = find_player_ped(-1);
                X87::from_i32(rd::<u8>(rd::<GPtr<u8>>(ped, 0x480), 0x43) as i32).to_f32()
            }
        }
        _ => return,
    };
    hud_set_help_message_stat_update(state, stat, change, max);
}

/// `CGameLogic::CalcDistanceToForbiddenTrainCrossing(CVector point, CVector moveSpeed, bool ignoreMoveSpeed,
/// CVector& out)` (0x4418E0, cdecl, float in ST0): of the three train crossings (82, -1021) (only while stat 0xB5
/// is 0), (-1568, 537) (stat == 1) and (2770, 277) (stat <= 1), those approached (`(c - p).xy . move.xy -
/// p.z * move.z > 0`, NaN counts as not approached) or all with `ignoreMoveSpeed` are measured 2D (`fsqrt`);
/// a closer one than the best so far (first against the constant 100000, later against the stored f32 minimum)
/// stores `(c.x - p.x, c.y - p.y, -p.z)` into `out`. Returns the minimum (initially 100000); a hit on the
/// last crossing returns its unrounded `fsqrt` value.
#[hook(addr = 0x4418E0, conv = cdecl, name = "CGameLogic::CalcDistanceToForbiddenTrainCrossing", expect = "83 EC 18 53 56",
       route = "L2", hazards = "x87-transcendental",
       note = "returns the fsqrt result of the last crossing unrounded")]
#[allow(clippy::too_many_arguments)]
pub fn game_logic_calc_distance_to_forbidden_train_crossing(
    px: f32,
    py: f32,
    pz: f32,
    mx: f32,
    my: f32,
    mz: f32,
    ignore: u8,
    out: GPtr<u8>,
) -> X87 {
    let zero = x(ZERO.get());
    let one = x(ONE.get());
    let mut min = f32::from_bits(0x47C3_5000);
    // `Some(dist)` when the crossing beats the bound and was stored
    let cross = |cxa: usize, cya: usize, bound: X87, min: &mut f32| -> Option<X87> {
        let (cx, cy) = (g::<f32>(cxa).read(), g::<f32>(cya).read());
        let a = x(cx).fsub_m(px);
        let b = x(cy).fsub_m(py).to_f32();
        let npz = x(pz).fchs();
        let t = x(my).fmul_m(b).fadd(x(mz).fmul(npz)).fadd(a.fmul_m(mx));
        if !t.fcom(zero).test_any(0x41) || ignore != 0 {
            let u = x(px).fsub_m(cx);
            let v = x(py).fsub_m(cy);
            let d = v.fmul(v).fadd(u.fmul(u)).fsqrt();
            if !d.fcom(bound).test_parity(5) {
                *min = d.to_f32();
                wr::<f32>(out, 0, a.to_f32());
                wr::<f32>(out, 4, b);
                wr::<f32>(out, 8, npz.to_f32());
                return Some(d);
            }
        }
        None
    };
    if X87::from_f64_exact(stats_get_stat_value(0xB5)).fcom(zero).test_parity(0x44) {
        // skipped: the stat is not 0
    } else {
        cross(0x859834, 0x859830, x(HUNDRED_THOUSAND.get()), &mut min);
    }
    if !X87::from_f64_exact(stats_get_stat_value(0xB5)).fcom(one).test_parity(0x44) {
        let bound = x(min);
        cross(0x85982C, 0x859828, bound, &mut min);
    }
    if !X87::from_f64_exact(stats_get_stat_value(0xB5)).fcom(one).test_parity(0x41) {
        let bound = x(min);
        if let Some(d) = cross(0x859824, 0x859820, bound, &mut min) {
            return d;
        }
    }
    x(min)
}

use crate::bindings::max_f;
use crate::bindings::min_f;
use crate::views::Object;
use crate::world::common::CAMERA_WIDE_SCREEN_ON;
use crate::world::gamelogic::SKIP_TO_BE_FINISHED_BY_SCRIPT;
use crate::world::gamelogic::SKIP_VEHICLE;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::rdata::HALF_PI;
use sa_core::rdata::ONE;
use sa_core::rdata::ONE_TENTH;
use sa_core::rdata::ONE_TWENTIETH;
use sa_core::rdata::PI_OVER_180;
use sa_core::rdata::THIRTY_TWO;
use sa_core::rdata::THOUSAND;
use sa_core::rdata::TWENTY_FIVE;
use sa_core::rdata::TWENTY_THREE;
use sa_core::rdata::ZERO;
use sa_core::timer::FRAME_COUNTER;
use sa_core::view::View;
use sa_core::views::EntityFlags;
use crate::world::gamelogic::SKIP_TIMER;
use sa_core::timer::TIME_MS;
use crate::world::misc2::NUM_SET_PIECES;
use sa_core::game::CURR_AREA;

/// `CStats::GetFatAndMuscleModifier(eStatModAbilities)` (0x559AF0, cdecl, float in ST0): the ability modifiers
/// built from fat (0xB793D4), muscle (0xB793DC), stamina-like 0xB793D8, the int stats 0xB791B8 / 0xB791A4 /
/// 0xB791B4 / 0xB790A0 and the float 0xB793E0, with the tuning floats at 0x8CDE58..0x8CDEC0 (fat offset
/// 0x8CDEC0, muscle offset 0x8CDEB8, stats scaled by `/1000` as `(s - off) / (1000 - off)` or `* 0x858CDC`).
/// Each case's x87 order and clamps (some through `FUN_00420800` max / `FUN_00404330` min) as in the original;
/// ability values above 15 return 1.
#[hook(addr = 0x559AF0, conv = cdecl, name = "CStats::GetFatAndMuscleModifier", expect = "8B 44 24 04 D9 05 24 86 85 00",
       route = "L2", hazards = "none")]
pub fn stats_get_fat_and_muscle_modifier(ability: u32) -> X87 {
    let f = |a: usize| g::<f32>(a).read();
    let one = f(0x858624);
    let k1000 = f(0x858C4C);
    let kint = f(0x858CDC);
    let fat = f(0xB793D4);
    let muscle = f(0xB793DC);
    // `(fat - off) * k / (1000 - off)` and the same for muscle
    let fat_term = |k: usize| x(fat).fsub_m(f(0x8CDEC0)).fmul_m(f(k)).fdiv(x(k1000).fsub_m(f(0x8CDEC0)));
    let muscle_term = |k: usize| x(muscle).fsub_m(f(0x8CDEB8)).fmul_m(f(k)).fdiv(x(k1000).fsub_m(f(0x8CDEB8)));
    // `max(0, f32((fat - off) / (1000 - off))) * k + 1`
    let fat_max_term = |k: usize| {
        let v = x(fat).fsub_m(f(0x8CDEC0)).fdiv(x(k1000).fsub_m(f(0x8CDEC0))).to_f32();
        X87::from_f64_exact(max_f(0.0, v).to_f64()).fmul_m(f(k)).fadd_m(one)
    };
    // the value unless it is below `lo` (ordered)
    let at_least = |v: X87, lo: f32| if v.fcom(x(lo)).test_parity(5) { v } else { x(lo) };
    // the value unless it is above `hi` (ordered)
    let at_most = |v: X87, hi: f32| if v.fcom(x(hi)).test_any(0x41) { v } else { x(hi) };
    let int_stat = |a: usize| X87::from_i32(g::<i32>(a).read()).fmul_m(kint);
    // `min(1, f32(int * k)) * m + 1`
    let capped_int = |m: usize| {
        let v = int_stat(0xB791B4).to_f32();
        X87::from_f64_exact(min_f(one.to_bits(), v.to_bits()).to_f64()).fmul_m(f(m)).fadd_m(one)
    };
    match ability {
        0 => {
            if !x(fat).fcom(x(f(0x8594DC))).test_any(0x41) {
                x(f(0x858CA0))
            } else if !x(fat).fcom(x(f(0x85A700))).test_any(0x41) {
                x(one)
            } else {
                x(f(0x858B50))
            }
        }
        1 => at_least(fat_max_term(0x8CDEBC).fadd(muscle_term(0x8CDEB4)), f(0x858CB0)),
        2 => at_least(fat_max_term(0x8CDEB0).fadd(muscle_term(0x8CDEAC)), f(0x858C98)),
        3 => at_least(fat_term(0x8CDEA8).fadd_m(one).fadd(muscle_term(0x8CDEA4)), f(0x858C98)),
        4 => at_most(fat_term(0x8CDEA0).fadd_m(one).fadd(muscle_term(0x8CDE9C)), f(0x858CA0)),
        5 => {
            let s = fat_term(0x8CDE98).fadd_m(one).fadd(muscle_term(0x8CDE94));
            let s = s.fadd(x(f(0xB793D8)).fmul_m(kint).fmul_m(f(0x8CDE90)));
            let s = s.fadd(int_stat(0xB791B8).fmul_m(f(0x8CDE8C)));
            if !s.fcom(x(f(0x858CA0))).test_any(0x41) { x(f(0x858CA0)) } else { at_least(s, f(0x858C84)) }
        }
        6 => {
            let s = fat_term(0x8CDE88).fadd_m(one).fadd(int_stat(0xB791B8).fmul_m(f(0x8CDE84)));
            if !s.fcom(x(f(0x858CA0))).test_any(0x41) { x(f(0x858CA0)) } else { at_least(s, f(0x858B8C)) }
        }
        7 => x(f(0xB793D8)).fmul_m(kint).fmul_m(f(0x8CDE80)).fadd_m(f(0x858A28)),
        8 => X87::from_i32(g::<i32>(0xB791A4).read()).fadd_m(f(0xB793D8)).fmul_m(f(0x859978)).fmul_m(f(0x8CDE7C)).fadd_m(k1000),
        9 => x(f(0xB793E0)).fmul_m(kint).fmul_m(f(0x8CDE78)),
        10 => x(f(0x8CDE78)),
        11 => capped_int(0x8CDE74),
        12 => capped_int(0x8CDE70),
        13 => capped_int(0x8CDE6C),
        14 => {
            let a = fat_term(0x8CDE68);
            let b = int_stat(0xB790A0).fmul_m(f(0x8CDE64)).fadd_m(one);
            at_most(a.fadd(b), one)
        }
        15 => at_least(fat_term(0x8CDE60).fadd_m(one).fadd(muscle_term(0x8CDE5C)), f(0x8CDE58)),
        _ => x(one),
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_GAME_LOGIC_SKIP_CAN_BE_ACTIVATED,
    HOOK_GAME_LOGIC_UPDATE_SKIP,
    HOOK_SET_PIECES_UPDATE,
    HOOK_OBJECT_PROCESS_CONTROL_LOGIC,
    HOOK_OBJECT_PROCESS_GARAGE_DOOR_BEHAVIOUR,
    HOOK_STATS_DISPLAY_SCRIPT_STAT_UPDATE_MESSAGE,
    HOOK_GAME_LOGIC_CALC_DISTANCE_TO_FORBIDDEN_TRAIN_CROSSING,
    HOOK_STATS_GET_FAT_AND_MUSCLE_MODIFIER,
];

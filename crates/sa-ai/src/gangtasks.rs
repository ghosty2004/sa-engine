//! Gang and partner tasks (PORT-AI-5, helper B): `CTaskComplexGangLeader`, `CTaskGangHasslePed`,
//! `CTaskComplexSignalAtPed`, `CTaskComplexGangFollower`, `CTaskComplexPartner`, `CTaskComplexPartnerChat`,
//! `CTaskComplexBeInCouple`. Ported from the 1.0 US bytes (the exe wins over gta-reversed and the specs in
//! `docs/re/specs/AI/`). Every call to another catalogued function goes through `orig!` at the original address
//! (the locomotion tasks these create are constructed through their original constructors); tasks come from the
//! original task pool. Every `rand()` names its original return address.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::orig::at_site;
use sa_core::{hook, orig};

use crate::common::*;
use sa_core::views::Entity;
use sa_world::views::PedFlags4;
use sa_core::rdata::HALF;
use sa_core::rdata::ONE_OVER_32767;
use sa_core::rdata::ONE_OVER_32768;
use sa_core::rdata::THREE;
use sa_core::rdata::ZERO_POINT_040000003;
use sa_core::rdata::NINE_AT_86F838;
use crate::globals::STR_GANGS;
use sa_core::rdata::ONE_AT_86FC2C;
use crate::globals::HEADING_A;
use crate::globals::HEADING_B;
use sa_core::shared_globals::G_IK_CHAIN_MAN;

/// `CAnimManager::ms_aAnimBlocks` +0x10 (`bLoaded`), stride 0x20.
const ANIM_BLOCK_LOADED: u32 = 0xB5D4B0;

use sa_core::field::gf as c;

use sa_world::world::common::entity_pos as ent_pos;

/// `(float)(rand() & 0xFFFF) * 3.0517578e-05f [0x858B14] * k` (fild, fmul, fmul) then `_ftol`.
fn rand_scaled(site: u32, k_addr: usize) -> i32 {
    let r = at_site(site, rand) & 0xFFFF;
    ftol32(xi(r).fmul_m(ONE_OVER_32768.get()).fmul_m(c(k_addr)))
}

use crate::bindings::be_in_couple_abort_arm_ik;
use crate::bindings::do_gang_abuse_speech_orig;
use sa_anim::bindings::ik_abort_look_at;
use crate::bindings::membership_count_members;
use crate::bindings::partner_ctor_orig;
use crate::bindings::ped_is_playing_hand_signal;
use crate::bindings::ped_stop_playing_hand_signal;
use crate::bindings::play_hand_signal_anim_ctor_61b2b0 as play_hand_signal_anim_ctor;
use sa_world::bindings::seek_entity_xy_offset_ctor;
use crate::bindings::should_load_gang_anims;
use sa_pop::bindings::wander_gang_ctor;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::find_player_ped as world_find_player_ped;
use sa_core::bindings::general_get_radian_angle_between_points as general_radian_angle_between_points;
use sa_core::bindings::general_limit_radian_angle;
use sa_core::bindings::general_random_int_in_range;
use sa_stream::bindings::streaming_request_model;
use sa_core::bindings::vector_from_multiply3x3 as vector_from_multiply_3x3;
use sa_anim::bindings::anim_add_block_ref;
use sa_stream::bindings::anim_remove_block_ref;
use sa_stream::bindings::ped_is_player;
use sa_stream::bindings::streaming_is_very_busy;
use sa_world::bindings::ik_is_looking;
use sa_world::bindings::ik_look_at;
use sa_world::bindings::membership_get_member;
use sa_world::bindings::ped_drop_held_entity;
use sa_world::bindings::ped_say;
use sa_world::bindings::simple_car_drive_ctor;
use crate::bindings::task_complex_ctor;
use crate::bindings::task_simple_ctor;
use sa_world::bindings::task_walk_alongside_ctor as walk_alongside_ped_ctor;
use sa_world::bindings::turn_to_face_entity_ctor;
use sa_core::bindings::get_animation_block_index as anim_get_block_index;
use sa_world::bindings::kill_ped_on_foot_ctor;
use sa_world::bindings::leave_car_ctor;
use sa_world::bindings::run_anim_ctor;
use sa_world::bindings::seek_entity_standard_ctor;
use sa_world::bindings::stand_still_ctor;
use sa_world::bindings::wander_standard_ctor;
use crate::views::TaskManager;
use crate::views::{TaskComplexBeInCouple, TaskComplexGangFollower, TaskComplexPartner, TaskComplexPartnerChat, TaskGangHasslePed};
use sa_core::view::View;
use sa_world::world::cworld::PLAYER_IN_FOCUS;
use sa_world::views::Ped;
use crate::views::{TaskComplexGangLeader, TaskComplexSignalAtPed};
orig! {
    // ---- virtual slots ----
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, priority: i32, event: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CTaskComplex::CreateNextSubTask(CPed*)` (vtable +0x20)
    fn v_create_next_sub_task(t: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x20 => unported;
    /// `CTaskComplexPartner::StreamRequiredAnims()` (vtable +0x2C)
    fn v_partner_stream_required_anims(t: GPtr<u8>) = thiscall vslot 0x2C => unported;
    /// `FUN_0065e710(CPed*)` (0x65E710, cdecl; a gang ambient anim id)
    fn gang_anim_65e710(ped: GPtr<u8>) -> i32 = cdecl 0x65E710 => unported;
}

/// `fstp dword` of an f64 an original callee returned in ST0.
fn st0_f32(v: f64) -> f32 {
    X87::from_f64_exact(v).to_f32()
}

// ======================================================================================================
// CTaskComplexGangLeader
// ======================================================================================================

#[hook]
impl TaskComplexGangLeader {
    /// `CTaskComplexGangLeader::CreateFirstSubTask(CPed*)` (0x65E1F0): `mov eax, [ecx]; jmp [eax+0x20]`, a tail call of
    /// the virtual `CreateNextSubTask(ped)`.
    #[hook(addr = 0x65E1F0, conv = thiscall, name = "CTaskComplexGangLeader::CreateFirstSubTask", expect = "8B 01 FF 60 20")]
    pub fn create_first_sub_task(self, ped: GPtr<u8>) -> GPtr<u8> {
        v_create_next_sub_task(self.ptr(), ped)
    }

    /// `CTaskComplexGangLeader::CreateNextSubTask(CPed*)` (0x65DFF0, `ret 4`). `n = CountMembers()` of the group
    /// (+0xC, membership at +8). After a 0xCB or (second `GetTaskType`) 0x1AA sub-task: member `_ftol(n * ((rand() &
    /// 0xFFFF) * 3.0517578e-05f))` (`rand()` 0x65E049); when it exists, a new `CTaskComplexTurnToFaceEntityOrCoord(member,
    /// [0x86FC7C], [0x86FC80])`. Otherwise `p = _ftol((rand() & 0xFFFF) * 3.0517578e-05f * 100.0f)` (0x65E0C8): n >= 3 and p
    /// <= 95 -> `CTaskSimpleStandStill(5000, false, false, 8.0f)`; else the wander timer (+0x10 = now, +0x14 = 15000 -
    /// `_ftol(r * -15000.0f)` with `rand()` 0x65E13C, +0x18 = 1) and `CTaskComplexWanderGang(4, _ftol(r * 8.0f), 5000,
    /// true, 0.05f)` (`rand()` 0x65E191 only after a successful allocation).
    #[hook(addr = 0x65DFF0, conv = thiscall, name = "CTaskComplexGangLeader::CreateNextSubTask", expect = "6A FF 68 91 43 84 00")]
    pub fn create_next_sub_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        let membership = || self.gang().get().ptr().byte_add(8);
        let n = membership_count_members(membership());
        let sub = || self.sub_task().get().ptr();
        if !sub().is_null() && (v_task_type(sub()) == 0xCB || v_task_type(sub()) == 0x1AA) {
            let r = at_site(0x65E049, rand) & 0xFFFF;
            let rk = xi(r).fmul_m(ONE_OVER_32768.get());
            let idx = ftol32(xi(n).fmul(rk));
            let m = membership_get_member(membership(), idx);
            if !m.is_null() {
                let mem = task_new(0x28);
                if mem.is_null() {
                    return GPtr::NULL;
                }
                let b = HEADING_B.get();
                let a = HEADING_A.get();
                return turn_to_face_entity_ctor(mem, m, a, b);
            }
        }
        let p = rand_scaled(0x65E0C8, 0x858628);
        if n >= 3 && p <= 0x5F {
            let mem = task_new(0x20);
            if mem.is_null() {
                return GPtr::NULL;
            }
            return stand_still_ctor(mem, 0x1388, 0, 0, f32::from_bits(0x4100_0000));
        }
        let k = rand_scaled(0x65E13C, 0x86F934);
        let now = sa_core::timer::TIME_MS.get();
        self.wander_timer().start_time().write(now);
        self.wander_timer().interval().write(0x3A98i32.wrapping_sub(k));
        self.wander_timer().started().write(true);
        let mem = task_new(0x38);
        if mem.is_null() {
            return GPtr::NULL;
        }
        let dir = rand_scaled(0x65E191, 0x859000);
        wander_gang_ctor(mem, 4, dir, 0x1388, 1, 0x3D4C_CCCD)
    }
}

/// `CTaskComplexGangLeader::GetRandomGangAmbientAnim(CPed*, CEntity* held)` (0x65E730, cdecl). Holding the model
/// [0x8CD728]: `rand()` (0x65E750) < 0x3FFF -> 0x12D for ped models 0x67 / 0x69, else 0x12B; otherwise 0x117 +
/// `GetRandomNumberInRange(0, 4)`. Holding the model [0x8CD72C]: `rand()` (0x65E796) < 0x3FFF -> `FUN_0065e710(ped)`,
/// else 0x117 + `GetRandomNumberInRange(0, 8)`. Anything else (or nothing held): 0x117 - `_ftol((rand() & 0xFFFF) *
/// 3.0517578e-05f * -8.0f)` (`rand()` 0x65E7C2; the original stores the masked value in its dead `held` slot).
#[hook(addr = 0x65E730, conv = cdecl, name = "CTaskComplexGangLeader::GetRandomGangAmbientAnim", expect = "8B 44 24 08 85 C0")]
pub fn gang_leader_get_random_gang_ambient_anim(ped: Ped, held: GPtr<u8>) -> i32 {
    let entity = Entity::from(held);
    if !held.is_null() {
        let mi = i32::from(entity.model_index().read() as i16);
        if mi == i32::from(g::<u16>(0x8CD728).read()) {
            if at_site(0x65E750, rand) < 0x3FFF {
                let pm = i32::from(ped.model_index().read() as i16);
                return if pm == 0x67 || pm == 0x69 { 0x12D } else { 0x12B };
            }
            return general_random_int_in_range(0, 4).wrapping_add(0x117);
        }
        if mi == i32::from(g::<u16>(0x8CD72C).read()) {
            if at_site(0x65E796, rand) < 0x3FFF {
                return gang_anim_65e710(ped.ptr());
            }
            return general_random_int_in_range(0, 8).wrapping_add(0x117);
        }
    }
    0x117i32.wrapping_sub(rand_scaled(0x65E7C2, 0x85B320))
}

/// `CTaskComplexGangLeader::ShouldLoadGangAnims()` (0x65E7F0, static; `nop; nop; jmp 0x40142C`, the island loads
/// `CWorld::PlayerInFocus`). False when the focus player is in a vehicle (+0x46C bit 8, +0x58C) whose squared move
/// speed is above 0.04 [0x863244] (`test ah, 0x41; je`), or when `CStreaming::IsVeryBusy()`; else true. Returns AL
/// (upper EAX bits are left over in the original).
#[hook(addr = 0x65E7F0, conv = cdecl, name = "CTaskComplexGangLeader::ShouldLoadGangAnims", expect = "90 90 E9 35 2C DA FF")]
pub fn gang_leader_should_load_gang_anims() -> u8 {
    let focus = u32::from(PLAYER_IN_FOCUS.get());
    let ped = g::<GPtr<u8>>(focus.wrapping_mul(0x190).wrapping_add(0xB7CD98) as usize).read();
    let flags = Ped::from(ped).ped_flags().read().bits();
    let v = GPtr::<u8>::from(Ped::from(ped).vehicle().read());
    if flags & 0x100 != 0 && !v.is_null() {
        let vz = x(rd::<f32>(v, 0x4C));
        let vy = x(rd::<f32>(v, 0x48));
        let vx = x(rd::<f32>(v, 0x44));
        let sum = vx.fmul(vx).fadd(vy.fmul(vy)).fadd(vz.fmul(vz));
        if !sum.fcom(x(ZERO_POINT_040000003.get())).test_any(0x41) {
            return 0;
        }
    }
    if streaming_is_very_busy() as u8 != 0 { 0 } else { 1 }
}

/// `CTaskComplexGangLeader::DoGangAbuseSpeech(CPed* talker, CPed* target)` (0x65E860, cdecl). Only for a gang
/// talker (ped type 7..16) and a gang or player target: `talker->Say(id, 0, 1.0f, 0, 0, 0)` with id 1 for target
/// type 7, 4 for type 8 or a player, 7 / 8 / 6 / 5 / 3 for types 0xA..0xE (none otherwise). The target's type is
/// re-read before each compare.
#[hook(addr = 0x65E860, conv = cdecl, name = "CTaskComplexGangLeader::DoGangAbuseSpeech", expect = "56 8B 74 24 08")]
pub fn gang_leader_do_gang_abuse_speech(talker: GPtr<u8>, target: GPtr<u8>) {
    let talker_ped = Ped::from(talker);
    let target_ped = Ped::from(target);
    let tt = talker_ped.ped_type().read();
    if !(7..=0x10).contains(&tt) {
        return;
    }
    let t = target_ped.ped_type().read();
    if !(7..=0x10).contains(&t) && ped_is_player(target) == 0 {
        return;
    }
    let say = |id: u32| {
        ped_say(talker, id, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
    };
    let t = target_ped.ped_type().read();
    if t == 7 {
        say(1);
        return;
    }
    if t == 8 || ped_is_player(target) != 0 {
        say(4);
        return;
    }
    let id = match target_ped.ped_type().read() {
        0xA => 7,
        0xB => 8,
        0xC => 6,
        0xD => 5,
        0xE => 3,
        _ => return,
    };
    say(id);
}

// ======================================================================================================
// CTaskGangHasslePed
// ======================================================================================================

#[hook]
impl TaskGangHasslePed {
    /// `CTaskGangHasslePed::CreateFirstSubTask(CPed*)` (0x664380, `ret 4`). Null without a target (+0xC). Two `rand()`
    /// calls (return addresses 0x6643AD, 0x6643D2): `r = rand() * 3.0518509e-05f * 2 + 3.0f` and +0x24 = +0x14 +
    /// `_ftol((+0x18 - +0x14) * ((rand() & 0xFFFF) * 3.0517578e-05f))`; +0x20 = now, +0x28 = 1. Then
    /// `new CTaskComplexSeekEntityStandard(target, 999999, 1000, r * [0x86FC2C], [0x86FC28], [0x86FC30], false, true)`.
    #[hook(addr = 0x664380, conv = thiscall, name = "CTaskGangHasslePed::CreateFirstSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_first_sub_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        if self.ped().get().ptr().is_null() {
            return GPtr::NULL;
        }
        let r1 = at_site(0x6643AD, rand);
        let hi = self.rnd_max().read();
        let lo = self.rnd_min().read();
        let k = xi(r1).fmul_m(ONE_OVER_32767.get());
        let radius = f32_of(k.fdouble().fadd_m(THREE.get()));
        let r2 = at_site(0x6643D2, rand) & 0xFFFF;
        let now = sa_core::timer::TIME_MS.get();
        let f = xi(r2).fmul_m(ONE_OVER_32768.get());
        self.time().write(now as i32);
        let n = ftol32(xi(hi.wrapping_sub(lo)).fmul(f));
        self.some_random_shit().write(n.wrapping_add(lo));
        self.first_sub_task_initialised().write(1);
        let mem = task_new(0x4C);
        if mem.is_null() {
            return GPtr::NULL;
        }
        let c30 = g::<u32>(0x86FC30).read();
        let r = f32_of(x(ONE_AT_86FC2C.get()).fmul_m(radius));
        let c28 = g::<u32>(0x86FC28).read();
        seek_entity_standard_ctor(
            mem,
            self.ped().get().ptr(),
            0xF423F,
            0x3E8,
            f32::from_bits(r.to_bits()),
            c28,
            c30,
            0,
            1,
        )
    }

    /// `CTaskGangHasslePed::ControlSubTask(CPed*)` (0x65FFE0, `ret 4`). Null without a target (+0xC). With the timer
    /// running (+0x28; +0x29 restarts it at now): once `now >= +0x20 + +0x24` (unsigned), mode +0x10 == 2 switches to a new
    /// `CTaskComplexKillPedOnFoot(target, -1, 0, 0, 0, true)` unless the sub-task already is a 0x3E8 (allocation failure:
    /// null), mode 1 continues, any other mode returns null. Then the "gangs" anim block (flag +0x1C); with it loaded,
    /// no hand signal playing and no secondary task 4: `r = GetRandomNumberInRange(0, 200)`, 50 < r < 56 -> secondary
    /// `CTaskSimpleRunAnim(0x34, 0x117 + _ftol((rand() & 0xFFFF) * 3.0517578e-05f * 8.0f), 4.0f, false)` (`rand()`
    /// 0x66019E, after the allocation), r == 100 -> secondary `CTaskComplexPlayHandSignalAnim(-1, 4.0f)` (a failed
    /// allocation sets a null secondary task). Mode 0: `ped->Say(0x56, 0, 1.0f, 0, 0, 0)`; modes 1 and 2:
    /// `DoGangAbuseSpeech(ped, target)`. Returns the sub-task.
    #[hook(addr = 0x65FFE0, conv = thiscall, name = "CTaskGangHasslePed::ControlSubTask", expect = "6A FF 68 B1 45 84 00")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        if self.ped().get().ptr().is_null() {
            return GPtr::NULL;
        }
        if self.first_sub_task_initialised().read() != 0 {
            if self.refresh_time().read() {
                self.time().write((sa_core::timer::TIME_MS.get()) as i32);
                self.refresh_time().write(false);
            }
            let end = (self.some_random_shit().read() as u32).wrapping_add(self.time().read() as u32);
            if sa_core::timer::TIME_MS.get() >= end {
                match self.dword10().read() {
                    2 => {
                        if v_task_type(self.sub_task().get().ptr()) != 0x3E8 {
                            let mem = task_new(0x38);
                            if mem.is_null() {
                                return GPtr::NULL;
                            }
                            return kill_ped_on_foot_ctor(mem, self.ped().get().ptr(), -1, 0, 0, 0, 1);
                        }
                    }
                    1 => {}
                    _ => return GPtr::NULL,
                }
            }
        }
        TaskComplexSignalAtPed::from(self.ptr()).gang_anims_stream(0x1C);
        if self.anim_block_ref_added().read()
            && ped_is_playing_hand_signal(ped.ptr()) == 0
            && TaskManager::from(ped.intelligence().read().byte_add(4)).get_task_secondary(4).is_none()
        {
            let r = general_random_int_in_range(0, 0xC8);
            let task = if r > 0x32 && r < 0x38 {
                let mem = task_new(0x20);
                if mem.is_null() {
                    Some(GPtr::NULL)
                } else {
                    let i = rand_scaled(0x66019E, 0x859000);
                    Some(run_anim_ctor(mem, 0x34, i.wrapping_add(0x117) as u32, f32::from_bits(0x4080_0000), 0))
                }
            } else if r == 0x64 {
                let mem = task_new(0x18);
                if mem.is_null() {
                    Some(GPtr::NULL)
                } else {
                    Some(play_hand_signal_anim_ctor(mem, -1i32 as u32, f32::from_bits(0x4080_0000)))
                }
            } else {
                None
            };
            if let Some(t) = task {
                TaskManager::from(ped.intelligence().read().byte_add(4)).set_task_secondary(t.into(), 4);
            }
        }
        match self.dword10().read() {
            0 => {
                ped_say(ped.ptr(), 0x56, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
            }
            1 | 2 => do_gang_abuse_speech_orig(ped.ptr(), self.ped().get().ptr()),
            _ => {}
        }
        self.sub_task().get().ptr()
    }
}

// ======================================================================================================
// CTaskComplexSignalAtPed
// ======================================================================================================

#[hook]
impl TaskComplexSignalAtPed {
    /// `CTaskComplexSignalAtPed::CreateNextSubTask(CPed*)` (0x660B30, `ret 4`). After a 0x398 (stand still): a new
    /// `CTaskSimpleStandStill(+0x10, false, false, 8.0f)` (+0x10 == -1: `_ftol((rand() & 0xFFFF) * 3.0517578e-05f *
    /// 2000.0f)`, `rand()` 0x660B67, before the allocation). After a 0xCB (`GetTaskType` called again): an inlined
    /// `CTaskSimpleDoHandSignal` (0xC bytes: `CTaskSimple`, vtable 0x86FA68, +8 = 0). After a 0x4BE (third call), with
    /// +0x15 and +0x14 set: `CTaskSimpleRunAnim(0x34, 0x117 - _ftol((rand() & 0xFFFF) * 3.0517578e-05f * -8.0f), 4.0f,
    /// false)` (`rand()` 0x660C5A, after the allocation). Else null.
    #[hook(addr = 0x660B30, conv = thiscall, name = "CTaskComplexSignalAtPed::CreateNextSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_next_sub_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        let sub = || self.sub_task().get().ptr();
        if v_task_type(sub()) == 0x398 {
            let mut time = self.initial_pause().read();
            if time == -1 {
                time = rand_scaled(0x660B67, 0x8631F0);
            }
            let mem = task_new(0x20);
            if mem.is_null() {
                return GPtr::NULL;
            }
            return stand_still_ctor(mem, time, 0, 0, f32::from_bits(0x4100_0000));
        }
        if v_task_type(sub()) == 0xCB {
            let mem = task_new(0xC);
            if mem.is_null() {
                return GPtr::NULL;
            }
            task_simple_ctor(mem);
            wr::<u32>(mem, 0, 0x86FA68);
            wr::<u8>(mem, 8, 0);
            return mem;
        }
        if v_task_type(sub()) == 0x4BE && self.are_anims_referenced().read() && self.play_anim_at_end().read() {
            let mem = task_new(0x20);
            if mem.is_null() {
                return GPtr::NULL;
            }
            let i = rand_scaled(0x660C5A, 0x85B320);
            return run_anim_ctor(mem, 0x34, 0x117i32.wrapping_sub(i) as u32, f32::from_bits(0x4080_0000), 0);
        }
        GPtr::NULL
    }

    /// `CTaskComplexSignalAtPed::CreateFirstSubTask(CPed*)` (0x660CC0, `ret 4`). Null without a target (+0xC) or when
    /// `ShouldLoadGangAnims()` is false; else `ped->StopPlayingHandSignal()`, `g_ikChainMan.LookAt(0x86FAB8, ped, target,
    /// 5000, 5, null, true, 0.3f, 500, 3, false)` and a new `CTaskComplexTurnToFaceEntityOrCoord(target, [0x86FC7C],
    /// [0x86FC80])`.
    #[hook(addr = 0x660CC0, conv = thiscall, name = "CTaskComplexSignalAtPed::CreateFirstSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_first_sub_task(self, ped: GPtr<u8>) -> GPtr<u8> {
        if self.ped_to_signal_at().get().ptr().is_null() || should_load_gang_anims() == 0 {
            return GPtr::NULL;
        }
        ped_stop_playing_hand_signal(ped);
        ik_look_at(
            G_IK_CHAIN_MAN.ptr().cast(),
            GPtr::from_addr(0x86FAB8),
            ped,
            self.ped_to_signal_at().get().ptr(),
            0x1388,
            5,
            GPtr::NULL,
            1,
            f32::from_bits(0x3E19_999A),
            0x1F4,
            3,
            0,
        );
        let mem = task_new(0x28);
        if mem.is_null() {
            return GPtr::NULL;
        }
        let b = HEADING_B.get();
        let a = HEADING_A.get();
        turn_to_face_entity_ctor(mem, self.ped_to_signal_at().get().ptr(), a, b)
    }
}

impl TaskComplexSignalAtPed {
    /// The "gangs" anim block handling shared by the gang tasks (flag byte at `this + off`): without the flag, when
    /// `ShouldLoadGangAnims()`: add a reference if the block is loaded (and set the flag), else request it; with the
    /// flag, when `!ShouldLoadGangAnims()`: drop the reference and clear the flag.
    fn gang_anims_stream(self, off: isize) {
        if rd::<u8>(self.ptr(), off) == 0 {
            if should_load_gang_anims() != 0 {
                let idx = anim_get_block_index(STR_GANGS.ptr().cast());
                if g::<u8>((idx as u32).wrapping_shl(5).wrapping_add(ANIM_BLOCK_LOADED) as usize).read() == 1 {
                    anim_add_block_ref(idx);
                    wr::<u8>(self.ptr(), off, 1);
                } else {
                    streaming_request_model(idx.wrapping_add(0x63E7), 8);
                }
            }
        } else if should_load_gang_anims() == 0 {
            anim_remove_block_ref(anim_get_block_index(STR_GANGS.ptr().cast()) as u32);
            wr::<u8>(self.ptr(), off, 0);
        }
    }
}

#[hook]
impl TaskComplexSignalAtPed {
    /// `CTaskComplexSignalAtPed::ControlSubTask(CPed*)` (0x660D80, `ret 4`). The "gangs" anim block (flag +0x15), then,
    /// with a target, `ped->m_fAimingRotation (+0x55C) = LimitRadianAngle(GetRadianAngleBetweenPoints(dx, dy, 0, 0))`
    /// (d = target - ped, both stored as f32; the original keeps the angle in its dead `ped` argument slot). Returns
    /// the sub-task.
    #[hook(addr = 0x660D80, conv = thiscall, name = "CTaskComplexSignalAtPed::ControlSubTask", expect = "83 EC 0C 56 8B F1")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        self.gang_anims_stream(0x15);
        let t = self.ped_to_signal_at().get().ptr();
        if !t.is_null() {
            let pp = ent_pos(ped.ptr());
            let tp = ent_pos(t);
            let dx = f32_of(x(rd::<f32>(tp, 0)).fsub_m(rd::<f32>(pp, 0)));
            let dy = f32_of(x(rd::<f32>(tp, 4)).fsub_m(rd::<f32>(pp, 4)));
            let a = st0_f32(general_radian_angle_between_points(
                f32::from_bits(dx.to_bits()),
                f32::from_bits(dy.to_bits()),
                f32::from_bits(0),
                f32::from_bits(0),
            ).to_f64());
            let l = st0_f32(general_limit_radian_angle(f32::from_bits(a.to_bits())));
            ped.aiming_rotation().write(l);
        }
        self.sub_task().get().ptr()
    }
}

// ======================================================================================================
// CTaskComplexGangFollower
// ======================================================================================================

#[hook]
impl TaskComplexGangFollower {
    /// `CTaskComplexGangFollower::Constructor(CPedGroup*, CPed* leader, uint8, CVector offset (by value), float)`
    /// (0x65EAA0, `ret 0x1C`). `CTaskComplex` base, vtable 0x86F938, +0x40 = +0x44 = 0, bytes +0x48 = +0x49 = 0, +0xC =
    /// group, +0x3C = the byte, +0x2C and +0x20 = offset, +0x38 = the float, +0x10 = leader, +0x3D |= 0x14; with a leader
    /// it is registered and its position copied to +0x14; +0x3D &= 0xFC; bit 3 of +0x3D = (leader ==
    /// `FindPlayerPed(0)`).
    #[hook(addr = 0x65EAA0, conv = thiscall, name = "CTaskComplexGangFollower::Constructor", expect = "6A FF 68 E8 43 84 00")]
    #[allow(clippy::too_many_arguments)]
    pub fn constructor(self, group: u32,
        leader: GPtr<u8>,
        b: u32,
        vx: u32,
        vy: u32,
        vz: u32,
        f: u32,
    ) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        self.vtable().write(0x86F938);
        self.dword40().write(0);
        self.dword44().write(0);
        self.byte48().write(0);
        self.byte49().write(0);
        self.ped_group().bits().write(group);
        self.byte3_c().write(b as u8);
        self.dword2_c().x().bits().write(vx);
        self.dword2_c().y().bits().write(vy);
        self.dword2_c().z().bits().write(vz);
        self.dword20().x().bits().write(vx);
        self.dword20().y().bits().write(vy);
        self.dword20().z().bits().write(vz);
        self.dword38().bits().write(f);
        let fl = self.flags().read() | 0x14;
        let leader_ref = self.leader().ptr();
        wr::<GPtr<u8>>(leader_ref, 0, leader);
        self.flags().write(fl);
        if !leader.is_null() {
            entity_register_reference(leader.into(), leader_ref);
            let p = ent_pos(rd::<GPtr<u8>>(leader_ref, 0));
            self.ped_posn().x().bits().write(rd::<u32>(p, 0));
            self.ped_posn().y().bits().write(rd::<u32>(p, 4));
            self.ped_posn().z().bits().write(rd::<u32>(p, 8));
        }
        self.flags().write(self.flags().read() & 0xFC);
        let player = world_find_player_ped(0);
        let fl = self.flags().read();
        self.flags().write(if self.leader().get().ptr() == player {
                fl | 8
            } else {
                fl & 0xF7
            });
        self.ptr()
    }

    /// `CTaskComplexGangFollower::CalculateOffsetPosition(CVector* out)` (0x65ED40, `ret 4`). Leader running (move
    /// state 4, 6 or 7): +0x20 = `FromMultiply3x3(leader matrix, (ms_offsetsRun[+0x3C] at 0xC19728, 0))` and +0x3D bit 4
    /// cleared (the leader's last position +0x14 is kept). Otherwise, when the leader moved more than 3 units (squared
    /// distance > 9.0 [0x86F838], `test ah, 0x41; je`) or +0x3D bit 4 is clear: +0x14 = leader position, +0x20 =
    /// (ms_offsets[+0x3C] at 0xC196E8, 0) and bit 4 set. Copies +0x20 to `out`. The offset vector lives on the
    /// original's stack (a Rust local).
    #[hook(addr = 0x65ED40, conv = thiscall, name = "CTaskComplexGangFollower::CalculateOffsetPosition", expect = "83 EC 14 56 8B F1")]
    pub fn calculate_offset_position(self, out: GPtr<u8>) {
        let task_complex_gang_follower = TaskComplexGangFollower::from(out);
        let leader = self.leader().get().ptr();
        let ms = Ped::from(leader).move_state().read();
        let running = ms == 4 || ms == 6 || ms == 7;
        if running {
            let idx = u32::from(self.byte3_c().read());
            let ox = g::<u32>(idx.wrapping_mul(8).wrapping_add(0xC19728) as usize).read();
            let oy = g::<u32>(idx.wrapping_mul(8).wrapping_add(0xC1972C) as usize).read();
            let mut v = [ox, oy, 0u32];
            let vp: GPtr<u8> = GPtr::from_raw(&mut v as *mut [u32; 3]).cast();
            vector_from_multiply_3x3(self.dword20().ptr(), GPtr::<u8>::from(Ped::from(leader).matrix().read()), vp);
            self.flags().write(self.flags().read() & 0xEF);
        } else {
            let p = ent_pos(leader);
            let dx = x(rd::<f32>(p, 0)).fsub_m(self.ped_posn().x().read());
            let dy = x(rd::<f32>(p, 4)).fsub_m(self.ped_posn().y().read());
            let dz = x(rd::<f32>(p, 8)).fsub_m(self.ped_posn().z().read());
            let sum = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
            let far = !sum.fcom(x(NINE_AT_86F838.get())).test_any(0x41);
            if far || self.flags().read() & 0x10 == 0 {
                let p = ent_pos(leader);
                self.ped_posn().x().bits().write(rd::<u32>(p, 0));
                self.ped_posn().y().bits().write(rd::<u32>(p, 4));
                let z = rd::<u32>(p, 8);
                let idx = u32::from(self.byte3_c().read());
                self.ped_posn().z().bits().write(z);
                let ox = g::<u32>(idx.wrapping_mul(8).wrapping_add(0xC196E8) as usize).read();
                let oy = g::<u32>(idx.wrapping_mul(8).wrapping_add(0xC196EC) as usize).read();
                self.dword20().x().bits().write(ox);
                self.dword20().y().bits().write(oy);
                self.dword20().z().write(0.0);
                self.flags().write(self.flags().read() | 0x10);
            }
        }
        task_complex_gang_follower.vtable().write(self.dword20().x().bits().read());
        task_complex_gang_follower.parent().bits().write(self.dword20().y().bits().read());
        task_complex_gang_follower.sub_task().bits().write(self.dword20().z().bits().read());
    }

    /// `CTaskComplexGangFollower::CreateFirstSubTask(CPed*)` (0x666160, `ret 4`). No leader: ped +0x478 bit 16 cleared,
    /// null. In the leader's vehicle: `CTaskSimpleCarDrive(vehicle, 0, 0)`; in another vehicle: `CTaskComplexLeaveCar(
    /// vehicle, 0, 0, true, false)`. On foot, with +0x3D bit 2 and the intelligence value +0x274 not above [0x86C938]
    /// (signed): `CTaskComplexSeekEntity<XYOffset>(leader, 50000, 1000, [0x86FC2C] * 0.5f, [0x86F830], [0x86FC30], false,
    /// true)` with its offset (+0x44) = +0x20, +0x54 |= 8, +0x50 = 7 (written through the result also when the
    /// allocation failed, as the original does); else `CTaskSimpleStandStill(500, false, false, 8.0f)`.
    #[hook(addr = 0x666160, conv = thiscall, name = "CTaskComplexGangFollower::CreateFirstSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        let leader = self.leader().get().ptr();
        if leader.is_null() {
            ped.ped_flags4().update(|f| f - PedFlags4::MOVE_ANIM_SPEED_HAS_BEEN_SET_BY_TASK);
            return GPtr::NULL;
        }
        let in_veh = (ped.ped_flags().read().bits() >> 8) & 1 != 0;
        if in_veh {
            let v = ped.vehicle().get().ptr();
            if !v.is_null() && GPtr::<u8>::from(Ped::from(leader).vehicle().read()) == v {
                let mem = task_new(0x60);
                if mem.is_null() {
                    return GPtr::NULL;
                }
                return simple_car_drive_ctor(mem, ped.vehicle().get().ptr(), GPtr::NULL, 0);
            }
            if !ped.vehicle().get().ptr().is_null() {
                let mem = task_new(0x34);
                if mem.is_null() {
                    return GPtr::NULL;
                }
                return leave_car_ctor(mem, ped.vehicle().get().ptr(), 0, 0, 1, 0);
            }
        }
        let v274 = rd::<i32>(ped.intelligence().read(), 0x274);
        let limit = g::<i32>(0x86C938).read();
        if self.flags().read() & 4 != 0 && v274 <= limit {
            let mem = task_new(0x58);
            let t = if mem.is_null() {
                GPtr::NULL
            } else {
                let c30 = g::<u32>(0x86FC30).read();
                let r = x(ONE_AT_86FC2C.get()).fmul_m(HALF.get());
                let c830 = g::<u32>(0x86F830).read();
                seek_entity_xy_offset_ctor(
                    mem,
                    self.leader().get().ptr(),
                    0xC350,
                    0x3E8,
                    f32_of(r).to_bits(),
                    c830,
                    c30,
                    0,
                    1,
                )
            };
            let (ox, oy, oz) = (
                self.dword20().x().bits().read(),
                self.dword20().y().bits().read(),
                self.dword20().z().bits().read(),
            );
            wr::<u32>(t, 0x44, ox);
            wr::<u32>(t, 0x48, oy);
            wr::<u32>(t, 0x4C, oz);
            wr::<u8>(t, 0x54, rd::<u8>(t, 0x54) | 8);
            wr::<u32>(t, 0x50, 7);
            return t;
        }
        let mem = task_new(0x20);
        if mem.is_null() {
            return GPtr::NULL;
        }
        stand_still_ctor(mem, 0x1F4, 0, 0, f32::from_bits(0x4100_0000))
    }
}

// ======================================================================================================
// CTaskComplexPartner / CTaskComplexPartnerChat / CTaskComplexBeInCouple
// ======================================================================================================

#[hook]
impl TaskComplexPartner {
    /// `CTaskComplexPartner::Constructor(const char* name (unused), CPed* partner, bool lead, float distance, bool
    /// face, int8 updateDirection, CVector point (by value))` (0x681E70, `ret 0x24`). `CTaskComplex` base, vtable
    /// 0x870664, +0x58 lead, +0x5D face, +0x3C distance, +0x5B update count, +0x40..+0x48 point, +0x38 partner
    /// (registered when non-null), +0x59 = 1, +0x5C = 0, +0x5A = 0xFF, +0x6E = 0, +0x5E = 0.
    #[hook(addr = 0x681E70, conv = thiscall, name = "CTaskComplexPartner::Constructor", expect = "6A FF 68 D8 64 84 00")]
    #[allow(clippy::too_many_arguments)]
    pub fn constructor(self, _name: GPtr<u8>,
        partner: GPtr<u8>,
        lead: u32,
        dist: u32,
        face: u32,
        upd: u32,
        vx: u32,
        vy: u32,
        vz: u32,
    ) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        self.lead_speaker().write_raw(lead as u8);
        self.make_ped_always_face_partner().write_raw(face as u8);
        self.distance_multiplier().bits().write(dist);
        self.update_direction_count().write((upd as u8) as i8);
        self.point().x().bits().write(vx);
        self.point().y().bits().write(vy);
        self.vtable().write(0x870664);
        self.partner().write(partner.into());
        self.point().z().bits().write(vz);
        self.partner_state().write(1);
        self.task_completed().write(false);
        self.first_to_target_flag().write(-1);
        self.required_anims_streamed_in().write(false);
        wr::<u8>(self.ptr(), 0x5E, 0);
        if !partner.is_null() {
            entity_register_reference(partner.into(), self.partner().ptr());
        }
        self.ptr()
    }
}

#[hook]
impl TaskComplexPartnerChat {
    /// `CTaskComplexPartnerChat::Constructor(const char* name, CPed* partner, bool lead, float distance, int8
    /// updateDirection, bool a5, bool a6, CVector point (by value))` (0x684290, `ret 0x28`). `CTaskComplexPartner(name,
    /// partner, lead, distance, false, updateDirection, point)` through 0x681E70, vtable 0x8707C4, +0x34 = 0x4B4, +0x76 =
    /// 0, +0x74 = a5 (and +0x5B = 4 when set), +0x75 = a6, then the name is copied to +0x14 (unbounded `strcpy`).
    #[hook(addr = 0x684290, conv = thiscall, name = "CTaskComplexPartnerChat::Constructor", expect = "8B 54 24 24 56")]
    #[allow(clippy::too_many_arguments)]
    pub fn constructor(self, name: GPtr<u8>,
        partner: GPtr<u8>,
        lead: u32,
        dist: u32,
        upd: u32,
        a5: u32,
        a6: u32,
        vx: u32,
        vy: u32,
        vz: u32,
    ) -> GPtr<u8> {
        partner_ctor_orig(self.ptr(), name, partner, lead, dist, 0, upd, vx, vy, vz);
        let a5 = a5 as u8;
        self.vtable().write(0x8707C4);
        self.task_id().write(0x4B4);
        self.ped_conversation_loaded().write(false);
        self.conversation_enabled().write_raw(a5);
        if a5 != 0 {
            self.update_direction_count().write(4);
        }
        self.field_75().write((a6 as u8) as i8);
        let mut i = 0isize;
        loop {
            let ch = rd::<u8>(name, i);
            wr::<u8>(self.ptr(), 0x14 + i, ch);
            i += 1;
            if ch == 0 {
                break;
            }
        }
        self.ptr()
    }
}

/// `CTaskComplexPartner::ControlSubTask(CPed*)` (0x6840D0, `ret 4`). The sub-task is asked to abort (priority 1)
/// when the state +0x59 > 1 (signed), there is no partner, or +0x5C is set, unless the partner runs a task of type
/// +0x34 (`FindActiveTaskByType`) whose +0x38 is this ped and +0x5C is clear; a 0x387 sub-task also when the
/// counter +0x70 (i16, incremented) exceeds 150. An aborted sub-task returns null; else
/// `DropEntityThatThisPedIsHolding(true)`, `StreamRequiredAnims()` (vtable +0x2C), the IK look-at is aborted (500
/// ms) when looking, and the sub-task is returned.
#[hook(addr = 0x6840D0, conv = thiscall, name = "CTaskComplexPartner::ControlSubTask", expect = "56 8B F1 80 7E 59 01")]
pub fn partner_control_sub_task(this: GPtr<u8>, ped: GPtr<u8>) -> GPtr<u8> {
    let task_complex_partner = TaskComplexPartner::from(this);
    let sub = || GPtr::<u8>::from(task_complex_partner.sub_task().read());
    let skip_abort =
        task_complex_partner.partner_state().read() as i8 <= 1 && !GPtr::<u8>::from(task_complex_partner.partner().read()).is_null() && task_complex_partner.task_completed().read_raw() == 0;
    let try_abort = if skip_abort {
        false
    } else {
        let partner = GPtr::<u8>::from(task_complex_partner.partner().read());
        if partner.is_null() {
            true
        } else {
            let tm = rd::<GPtr<u8>>(partner, 0x47C).byte_add(4);
            let t = GPtr::<u8>::from(TaskManager::from(tm).find_active_task_by_type((task_complex_partner.task_id().read() as u32) as i32));
            t.is_null() || rd::<GPtr<u8>>(t, 0x38) != ped || task_complex_partner.task_completed().read_raw() != 0
        }
    };
    if try_abort && v_make_abortable(sub(), ped, 1, GPtr::NULL) != 0 {
        return GPtr::NULL;
    }
    if v_task_type(sub()) == 0x387 {
        let n = rd::<i16>(this, 0x70).wrapping_add(1);
        wr::<i16>(this, 0x70, n);
        if rd::<i16>(this, 0x70) > 0x96 && v_make_abortable(sub(), ped, 1, GPtr::NULL) != 0 {
            return GPtr::NULL;
        }
    }
    ped_drop_held_entity(ped, 1);
    v_partner_stream_required_anims(this);
    if ik_is_looking(G_IK_CHAIN_MAN.ptr().cast(), ped) != 0 {
        ik_abort_look_at(G_IK_CHAIN_MAN.ptr().cast(), ped, 0x1F4);
    }
    GPtr::<u8>::from(task_complex_partner.sub_task().read())
}

#[hook]
impl TaskComplexBeInCouple {
    /// `CTaskComplexBeInCouple::CreateNextSubTask(CPed*)` (0x684840, `ret 4`). `AbortArmIK(ped)` on every path. No
    /// partner (+0x10): null. With +0x14 set: a new `CTaskComplexWanderStandard(4, GetRandomNumberInRange(0, 8), true)`
    /// (the draw after the allocation); else a new `CTaskComplexWalkAlongsidePed(partner, +0x18)`.
    #[hook(addr = 0x684840, conv = thiscall, name = "CTaskComplexBeInCouple::CreateNextSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_next_sub_task(self, ped: GPtr<u8>) -> GPtr<u8> {
        if self.partner().get().ptr().is_null() {
            be_in_couple_abort_arm_ik(self.ptr(), ped);
            return GPtr::NULL;
        }
        if self.is_leader().read() {
            be_in_couple_abort_arm_ik(self.ptr(), ped);
            let mem = task_new(0x38);
            if mem.is_null() {
                return GPtr::NULL;
            }
            let dir = general_random_int_in_range(0, 8);
            return wander_standard_ctor(mem, 4, dir as u32, 1);
        }
        be_in_couple_abort_arm_ik(self.ptr(), ped);
        let mem = task_new(0x20);
        if mem.is_null() {
            return GPtr::NULL;
        }
        walk_alongside_ped_ctor(mem, self.partner().get().ptr(), self.give_up_dist().bits().read())
    }
}

/// Registrations of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_COMPLEX_GANG_LEADER_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_GANG_LEADER_CREATE_NEXT_SUB_TASK,
    HOOK_GANG_LEADER_GET_RANDOM_GANG_AMBIENT_ANIM,
    HOOK_GANG_LEADER_SHOULD_LOAD_GANG_ANIMS,
    HOOK_GANG_LEADER_DO_GANG_ABUSE_SPEECH,
    HOOK_TASK_GANG_HASSLE_PED_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_GANG_HASSLE_PED_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_SIGNAL_AT_PED_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_SIGNAL_AT_PED_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_SIGNAL_AT_PED_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_GANG_FOLLOWER_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_GANG_FOLLOWER_CALCULATE_OFFSET_POSITION,
    HOOK_TASK_COMPLEX_GANG_FOLLOWER_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_PARTNER_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_PARTNER_CHAT_CONSTRUCTOR,
    HOOK_PARTNER_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_BE_IN_COUPLE_CREATE_NEXT_SUB_TASK,
];

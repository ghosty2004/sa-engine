//! PORT-AI-4: falling and landing — `CTaskComplexInAirAndLand`, `CTaskSimpleInAir`, `CTaskSimpleLand`.
//! Ported from the 1.0 US bytes (gta-reversed and `docs/re/specs/AI` as reading aids only).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use crate::bindings::in_air_ctor;
use sa_anim::views::PedIkFlags;
use sa_world::views::PedFlags3;
use sa_world::views::PedFlags2;
use sa_anim::views::AnimBlendAssociation;
use sa_core::views::MatrixLink;
use sa_core::views::Entity;
use sa_anim::views::AnimFlags;
use sa_core::views::Vector;
use crate::views::TaskComplex;
use sa_world::views::PedFlags4;
use sa_core::rdata::THREE_TENTHS;
use sa_core::rdata::FOUR_FIFTHS;
use sa_core::rdata::ONE_FIFTIETH;
use sa_core::rdata::THREE;
use sa_core::rdata::FIFTY;
use sa_core::rdata::FOUR;
use sa_core::rdata::THOUSAND;
use sa_core::rdata::TWO_TO_THE_32;
use sa_core::rdata::THREE_QUARTERS;
use sa_core::rdata::ONE_OVER_125;
use crate::globals::HEADING_B;
use sa_core::rdata::ZERO_AT_87039C;
use sa_core::rdata::HALF_AT_8703A4;
use sa_core::rdata::SEVEN_TWENTIETHS_AT_8703AC;
use crate::globals::MAX_SLOW_FALL_FRAMES;
use sa_world::views::Vehicle;

sa_core::globals! {
    list GLOBALS;
    /// `m_nMaxPlayerDownTime`
    pub(crate) static MAX_PLAYER_DOWN_TIME @ 0x8D2EF4: u32 = 0x1F4;
}

/// `CTimer::ms_fTimeStep`
const TIME_STEP: usize = 0xB7CB5C;
/// `CTaskSimpleInAir::DeleteAnimCB` (passed as the delete callback)
const IN_AIR_DELETE_ANIM_CB: u32 = 0x678E60;
/// `CDefaultAnimCallback::DefaultAnimCB` (0x4D1390, the "no callback" the original installs)
const DEFAULT_ANIM_CB: u32 = 0x4D1390;

use sa_world::bindings::anim_blend_animation;
use sa_anim::bindings::anim_set_delete_callback as assoc_set_delete_callback;
use sa_anim::bindings::assoc_set_finish_callback;
use crate::bindings::climb_test_for_climb;
use sa_core::bindings::clump_get_association;
use sa_anim::bindings::assoc_set_current_time;
use sa_world::bindings::entity_register_reference;
use sa_input::bindings::get_pad as pad_get_pad;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::achieve_heading_ctor;
use sa_world::bindings::clothes_get_is_wearing_balaclava as clothes_is_wearing_balaclava;
use sa_world::bindings::damage_calc_compute_damage_response;
use sa_world::bindings::damage_calc_ctor;
use sa_world::bindings::damage_calc_dtor;
use sa_world::bindings::event_damage_affects_ped;
use sa_world::bindings::event_damage_ctor;
use sa_world::bindings::event_damage_dtor;
use crate::bindings::event_sound_quiet_dtor as sound_quiet_dtor;
use sa_world::bindings::get_event_global_group;
use sa_world::bindings::get_pad_from_player as player_get_pad;
use sa_world::bindings::ped_audio_add_audio_event;
use sa_world::bindings::ped_say;
use sa_world::bindings::ped_set_ped_state;
use sa_world::bindings::physical_apply_move_force_5429f0 as physical_apply_move_force_vec;
use crate::bindings::task_complex_ctor;
use crate::bindings::task_simple_ctor;
use sa_world::bindings::vector_mul_scalar as vector_mul;
use sa_world::bindings::vehicle_is_pointer_valid;
use sa_world::bindings::world_process_vertical_line;
use crate::bindings::climb_ctor;
use sa_core::bindings::general_get_radian_angle_between_points;
use sa_world::bindings::clump_get_first_association_4d6a70 as clump_get_first_association_flags;
use sa_world::bindings::event_sound_quiet_ctor as sound_quiet_ctor;
use sa_world::bindings::pad_get_ped_walk_left_right;
use sa_world::bindings::pad_get_ped_walk_up_down;
use sa_world::bindings::physical_apply_move_force;
use sa_world::bindings::placeable_get_matrix;
use sa_world::bindings::process_col_models as collision_process_col_models;
orig! {
    /// `CTask::GetTaskType()` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> u32 = thiscall vslot 0x10 => unported;
    /// `CTaskSimpleFall::CTaskSimpleFall(AnimationId, AssocGroupId, int32)` (0x6782C0, `ret 0xC`)
    fn fall_ctor(t: GPtr<u8>, anim: u32, group: u32, time: u32) -> GPtr<u8> = thiscall 0x6782C0 => unported;
    /// `CTaskSimpleGetUp::CTaskSimpleGetUp()` (0x677F50)
    fn get_up_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x677F50 => unported;
    /// `CTaskSimpleGetUp::StartAnim(CPed*)` (0x67C770, `ret 4`)
    fn get_up_start_anim(t: GPtr<u8>, ped: GPtr<u8>) -> u8 = thiscall 0x67C770 => unported;
    /// `CTaskSimpleFall::StartAnim(CPed*)` (0x67CA40, `ret 4`)
    fn fall_start_anim(t: GPtr<u8>, ped: GPtr<u8>) -> u8 = thiscall 0x67CA40 => unported;
    /// `CTaskSimpleFall::ProcessFall(CPed*)` (0x6784C0, `ret 4`)
    fn fall_process_fall(t: GPtr<u8>, ped: GPtr<u8>) -> u8 = thiscall 0x6784C0 => unported;
    /// `CTaskSimpleEvasiveStep::CTaskSimpleEvasiveStep(CEntity*)` (0x653160, `ret 4`)
    fn evasive_step_simple_ctor(t: GPtr<u8>, e: u32) -> GPtr<u8> = thiscall 0x653160 => unported;
    /// `CEvent::GetEventType()` (vtable +4)
    fn v_get_event_type(e: GPtr<u8>) -> u32 = thiscall vslot 0x4 => unported;
    /// `CEvent::GetEventPriority()` (vtable +8)
    fn v_get_event_priority(e: GPtr<u8>) -> u32 = thiscall vslot 0x8 => unported;
    /// `CPedPlacement::IsPositionClearOfCars(const CPed*)` (0x616A40)
    fn ped_placement_is_position_clear_of_cars(ped: GPtr<u8>) -> GPtr<u8> = cdecl 0x616A40 => unported;
}

use sa_core::field::ptr_of as buf;

use sa_world::world::garage_update::now as time_ms;
/// `fld dword [addr]`
fn gf(addr: usize) -> X87 {
    x(gm(addr))
}

use sa_core::field::gf as gm;
use crate::views::EventGroup;
use crate::views::{TaskComplexEvasiveStep, TaskComplexFallAndGetUp, TaskComplexInAirAndLand, TaskSimpleEvasiveStep, TaskSimpleFall, TaskSimpleGetUp, TaskSimpleInAir, TaskSimpleInAirFlags, TaskSimpleLand};
use sa_core::view::View;
use sa_core::timer::FRAME_COUNTER;
use sa_world::views::Ped;
use sa_world::views::PedFlags;

// ---- constructors and leaves ----------------------------------------------------------------------------

#[hook]
impl TaskComplexInAirAndLand {
    /// `CTaskComplexInAirAndLand::CTaskComplexInAirAndLand(bool usingJumpGlide, bool fallAfterVault)` (0x678C80,
    /// `ret 8`; the vtable 0x8704AC is written by the island 0x405FDF): +0xC/+0xD = the bools, +0xE = 0.
    #[hook(addr = 0x678C80, conv = thiscall, name = "CTaskComplexInAirAndLand::Constructor", expect = "56 8B F1 E8 28 17 FA FF")]
    pub fn constructor(self, glide: u8, vault: u8) -> GPtr<u8> {
        task_complex_ctor(self.ptr().addr() as u32);
        self.using_jump_glide().write_raw(glide);
        self.vtable().write(0x8704AC);
        self.using_fall_glide().write_raw(vault);
        self.invalid_climb().write(false);
        self.ptr()
    }
}

#[hook]
impl TaskSimpleInAir {
    /// `CTaskSimpleInAir::CTaskSimpleInAir(bool usingJumpGlide, bool fallAfterVault, bool usingFallGlide)` (0x678CD0,
    /// `ret 0xC`): vtable 0x8704D8; +0x24 = (+0x24 & 0xF8) | bits 0..2 from the bools; +0x1C/+0x20/+0x28/+0x38 = 0;
    /// the timer +0x2C = now, +0x30 = 500, started (+0x34 = 1, +0x35 = 0).
    #[hook(addr = 0x678CD0, conv = thiscall, name = "CTaskSimpleInAir::Constructor", expect = "56 8B F1 E8 B8 16 FA FF")]
    pub fn constructor(self, glide: u8, vault: u8, fall_glide: u8) -> GPtr<u8> {
        task_simple_ctor(self.ptr());
        let old = self.flags().read().bits();
        let bits = ((((fall_glide & 1) << 1) | (vault & 1)) << 1) | (old & 0xF8) | (glide & 1);
        self.anim().write(None);
        self.min_z_speed().write(0.0);
        self.process_counter().write(0);
        self.vtable().write(0x8704D8);
        self.flags().write(TaskSimpleInAirFlags::from_bits_retain(bits));
        self.timer().start_time().write(0);
        self.timer().interval().write(0);
        self.timer().started().write(false);
        self.timer().stopped().write(false);
        self.climb_entity().write(None);
        self.timer().start_time().write(time_ms());
        self.timer().interval().write(0x1F4);
        self.timer().started().write(true);
        self.ptr()
    }
}

/// `CTaskSimpleLand::FinishAnimCB(CAnimBlendAssociation*, void* task)` (0x678FA0, cdecl): a task gets +0x10 |= 1
/// (finished) and its anim pointer +8 cleared; an association with anim id 0x77 or 0xA gets blend delta -100.
#[hook(addr = 0x678FA0, conv = cdecl, name = "CTaskSimpleLand::FinishAnimCB", expect = "8B 44 24 08 85 C0")]
pub fn land_finish_anim_cb(assoc: GPtr<u8>, task: GPtr<u8>) {
    let anim_blend_association = AnimBlendAssociation::from(assoc);
    if !task.is_null() {
        wr::<u8>(task, 0x10, rd::<u8>(task, 0x10) | 1);
        wr::<u32>(task, 8, 0);
    }
    if !assoc.is_null() {
        let id = anim_blend_association.anim_id().read() as u16;
        if id == 0x77 || id == 0xA {
            anim_blend_association.blend_delta().write(-100.0);
        }
    }
}

impl TaskSimpleLand {
    /// The foot-landed tests: anim time (+0x20) >= `c` and time - delta (+0x28) < `c` (ordered).
    fn foot_landed(self, c: usize) -> u8 {
        let a = self.anim().get().ptr();
        if a.is_null() || x(AnimBlendAssociation::from(a).current_time().read()).fcom(gf(c)).test_any(1) {
            return 0;
        }
        let t = x(AnimBlendAssociation::from(a).current_time().read()).fsub_m(AnimBlendAssociation::from(a).time_step().read());
        (!t.fcom(gf(c)).test_parity(5)) as u8
    }
}

#[hook]
impl TaskSimpleLand {
    /// `CTaskSimpleLand::RightFootLanded()` (0x678FE0): the anim (+8) crossed time [0x858B1C] this frame.
    #[hook(addr = 0x678FE0, conv = thiscall, name = "CTaskSimpleLand::RightFootLanded", expect = "8B 49 08 85 C9")]
    pub fn right_foot_landed(self) -> u8 {
        self.foot_landed(0x858B1C)
    }

    /// `CTaskSimpleLand::LeftFootLanded()` (0x679010): the anim (+8) crossed time [0x858CC4] this frame.
    #[hook(addr = 0x679010, conv = thiscall, name = "CTaskSimpleLand::LeftFootLanded", expect = "8B 49 08 85 C9")]
    pub fn left_foot_landed(self) -> u8 {
        self.foot_landed(0x858CC4)
    }
}

// ---- CTaskComplexInAirAndLand ---------------------------------------------------------------------------

#[hook]
impl TaskComplexInAirAndLand {
    /// `CTaskComplexInAirAndLand::CreateFirstSubTask(CPed*)` (0x67CC30, `ret 4`): a pool `CTaskSimpleInAir(+0xC != 0,
    /// +0xD != 0, false)` (null when the pool is full). The original pushes the two setne bytes inside dwords whose
    /// upper bytes are leftover register contents; the constructor reads only the low bytes.
    #[hook(addr = 0x67CC30, conv = thiscall, name = "CTaskComplexInAirAndLand::CreateFirstSubTask", expect = "6A FF 68 4B 63 84 00")]
    pub fn create_first_sub_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        let t = task_new(0x3C);
        if t.is_null() {
            return GPtr::NULL;
        }
        let b = (self.using_fall_glide().read()) as u32;
        let a = (self.using_jump_glide().read()) as u32;
        in_air_ctor(t, a, b, 0)
    }
}

/// The inlined `CTaskSimpleLand(AnimationId)` constructor (pool slot 0x14): `CTaskSimple` base, vtable 0x8704FC,
/// +8 = 0, +0xC = anim id, +0x10 = (+0x10 & `and`) | `or`. Null when the pool is full.
fn land_new(id: u32, and: u8, or: u8) -> GPtr<u8> {
    let t = task_new(0x14);
    if t.is_null() {
        return GPtr::NULL;
    }
    task_simple_ctor(t);
    let f = rd::<u8>(t, 0x10);
    wr::<u32>(t, 0, 0x8704FC);
    wr::<u32>(t, 8, 0);
    wr::<u32>(t, 0xC, id);
    wr::<u8>(t, 0x10, (f & and) | or);
    t
}

/// Landing noise (0x67CE7C / 0x67D0E2): `AddAudioEvent(event, 0, 1.0, 0...)` on the ped's audio entity (+0x138);
/// with ped data (+0x480) a stack `CEventSoundQuiet(ped, volume (balaclava: `loud`), -1, (0,0,0))` is added to the
/// global event group and destroyed.
fn landing_noise(ped: Ped, event: u32, quiet: u32, loud: u32) {
    ped_audio_add_audio_event(ped.ped_audio().ptr(), event, f32::from_bits(0), f32::from_bits(0x3F80_0000), GPtr::NULL, 0, 0, 0);
    let pd = ped.player_data().read();
    if pd.is_null() {
        return;
    }
    let vol = if clothes_is_wearing_balaclava(rd::<GPtr<u8>>(pd, 4)) != 0 { loud } else { quiet };
    let mut v = [0u32; 3];
    let mut ev = [0u32; 0x12];
    let ep = buf(&mut ev);
    sound_quiet_ctor(ep, ped.ptr(), f32::from_bits(vol), 0xFFFF_FFFF, buf(&mut v));
    EventGroup::from(get_event_global_group()).add(ep.into(), 0);
    sound_quiet_dtor(ep);
}

#[hook]
impl TaskComplexInAirAndLand {
    /// `CTaskComplexInAirAndLand::CreateNextSubTask(CPed*)` (0x67CCB0, `ret 4`; the epilogue continues through the
    /// island 0x40A1F1). By the sub-task type: 0xCF → a pool `CTaskSimpleGetUp`; 0xF1 (in air) → a land task, see
    /// below; anything else → null. In air after a vault (+0xD): the in-air anim (sub +0x1C) gets +0x2E |= 4, blend
    /// delta -8 and the default finish callback, and is dropped; land anim 0x1A (flags |4) when ped velocity z
    /// (+0x4C) < [0x858EF4], else -1 (flags |6, bit 0 cleared). Otherwise: a fall anim 0x78 → `CTaskSimpleFall(0x1A, 0,
    /// 700)` when sub +0x20 < [0x858F0C], else land 0x7B, then landing noise (event 0x3B, volume 60/75); else land
    /// 0xA after anim 9, for a player land 0x77 when ped data +0x14 > [0x858CE8], a pad exists and either stick axis
    /// differs from [0x858B50], else 0x7A; then landing noise (event 0x3A, volume 55/70).
    #[hook(addr = 0x67CCB0, conv = thiscall, name = "CTaskComplexInAirAndLand::CreateNextSubTask", expect = "6A FF 64 A1 00 00 00 00")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = self.sub_task().get().ptr();
        match v_get_task_type(sub) {
            0xCF => {
                let t = task_new(0x10);
                if t.is_null() { GPtr::NULL } else { get_up_ctor(t) }
            }
            0xF1 => {
                if self.using_fall_glide().read() {
                    let a = rd::<GPtr<u8>>(self.sub_task().get().ptr(), 0x1C);
                    if !a.is_null() {
                        wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) | 4);
                        wr::<u32>(a, 0x1C, 0xC100_0000);
                        assoc_set_finish_callback(a, DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                        wr::<u32>(self.sub_task().get().ptr(), 0x1C, 0);
                    }
                    let vz = x(ped.move_speed().z().read());
                    if !vz.fcom(gf(0x858EF4)).test_parity(5) {
                        land_new(0x1A, 0xFC, 4)
                    } else {
                        land_new(0xFFFF_FFFF, 0xFE, 6)
                    }
                } else {
                    let s = self.sub_task().get().ptr();
                    let a = rd::<GPtr<u8>>(s, 0x1C);
                    if !a.is_null() && rd::<u16>(a, 0x2C) == 0x78 {
                        let t = if !x(rd::<f32>(s, 0x20)).fcom(gf(0x858F0C)).test_parity(5) {
                            let t = task_new(0x20);
                            if t.is_null() { GPtr::NULL } else { fall_ctor(t, 0x1A, 0, 0x2BC) }
                        } else {
                            land_new(0x7B, 0xFC, 4)
                        };
                        landing_noise(ped, 0x3B, 0x4270_0000, 0x4296_0000);
                        t
                    } else {
                        let t = if ped_is_player(ped.ptr()) != 0 {
                            let pad = player_get_pad(ped.ptr());
                            let a = rd::<GPtr<u8>>(self.sub_task().get().ptr(), 0x1C);
                            if !a.is_null() && rd::<u16>(a, 0x2C) == 9 {
                                land_new(0xA, 0xFC, 4)
                            } else {
                                let pd = ped.player_data().read();
                                let moving = !x(rd::<f32>(pd, 0x14)).fcom(gf(0x858CE8)).test_any(0x41)
                                    && !pad.is_null()
                                    && (x87_axis(pad_get_ped_walk_left_right(pad) as u16).fcom(gf(0x858B50)).test_parity(0x44)
                                        || x87_axis(pad_get_ped_walk_up_down(pad) as u16).fcom(gf(0x858B50)).test_parity(0x44));
                                if moving { land_new(0x77, 0xFC, 4) } else { land_new(0x7A, 0xFC, 4) }
                            }
                        } else {
                            land_new(0x7A, 0xFC, 4)
                        };
                        landing_noise(ped, 0x3A, 0x425C_0000, 0x428C_0000);
                        t
                    }
                }
            }
            _ => GPtr::NULL,
        }
    }
}

/// `fild` of a pad axis (`movsx` of AX).
fn x87_axis(v: u16) -> X87 {
    xi(v as i16 as i32)
}

#[hook]
impl TaskComplexInAirAndLand {
    /// `CTaskComplexInAirAndLand::ControlSubTask(CPed*)` (0x67D230, `ret 4`): unless +0xD (vault) or +0xE, an in-air
    /// sub-task (0xF1) that found a climb entity (+0x38) is replaced by a pool `CTaskSimpleClimb(entity, sub +8,
    /// heading sub +0x14, surface byte sub +0x18, height, false)`; height 2 when [0x8D2F34] - [0x858C24] > sub +0x10 -
    /// ped z, else 1 (the original passes the height byte inside a dword whose upper bytes are the task pointer's;
    /// the constructor reads the byte). Otherwise the current sub-task.
    #[hook(addr = 0x67D230, conv = thiscall, name = "CTaskComplexInAirAndLand::ControlSubTask", expect = "6A FF 68 EB 63 84 00")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let sub = self.sub_task().get().ptr();
        if self.using_fall_glide().read() || sub.is_null() || v_get_task_type(sub) != 0xF1 || self.invalid_climb().read() {
            return sub;
        }
        let s = self.sub_task().get().ptr();
        if rd::<u32>(s, 0x38) == 0 {
            return sub;
        }
        let m = ped.matrix().get().ptr();
        let pos = if m.is_null() { ped.placement().ptr() } else { m.byte_add(0x30) };
        let a = x(rd::<f32>(s, 0x10)).fsub_m(rd::<f32>(pos, 8));
        let b = gf(0x8D2F34).fsub_m(THREE_TENTHS.get());
        let height = if b.fcom(a).test_any(0x41) { 1 } else { 2 };
        let t = task_new(0x30);
        if t.is_null() {
            return GPtr::NULL;
        }
        let e = rd::<u32>(s, 0x38);
        let surf = rd::<u8>(s, 0x18) as u32;
        climb_ctor(t, GPtr::from_addr(e as usize), s.byte_add(8), rd::<u32>(s, 0x14), surf, height, 0)
    }
}

// ---- CTaskSimpleInAir::ProcessPed -----------------------------------------------------------------------

/// The fall-anim test (0x680702 / 0x6807B6): an association whose blend amount < [0x858624] and delta <=
/// [0x858B50] (ordered) may be replaced; a null one too.
fn assoc_fading(a: GPtr<u8>) -> bool {
    a.is_null()
        || (!x(rd::<f32>(a, 0x18)).fcom(gf(0x858624)).test_parity(5)
            && !x(rd::<f32>(a, 0x1C)).fcom(gf(0x858B50)).test_parity(0x41))
}

/// The landing end (0x680C0C): with an anim and +0x24 bit 1 the anim gets delta -1000, +0x2E |= 4 and the
/// default finish callback and is dropped; ped +0x46C bit 0x200 cleared; true.
fn in_air_done(this: GPtr<u8>, ped: Ped) -> u8 {
    let task_simple_in_air = TaskSimpleInAir::from(this);
    let a = GPtr::<u8>::from(task_simple_in_air.anim().read());
    if !a.is_null() && task_simple_in_air.flags().read().contains(TaskSimpleInAirFlags::USING_FALL_GLIDE) {
        AnimBlendAssociation::from(a).blend_delta().write(-1000.0);
        let a = task_simple_in_air.anim().get();
        a.flags().byte_insert(AnimFlags::IS_BLEND_AUTO_REMOVE);
        assoc_set_finish_callback(GPtr::<u8>::from(task_simple_in_air.anim().read()), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
        task_simple_in_air.anim().clear();
    }
    ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() & 0xFFFF_FDFF));
    1
}

/// Ground contact (0x680A44): done when the ped stands less than [0x859918] above the line hit (colpoint z), is
/// standing (+0x46C bit 0) or attached (+0xFC); otherwise the task goes on (the climb test at 0x680A7A).
fn in_air_landed(this: GPtr<u8>, ped: Ped, hit_z: f32) -> Option<u8> {
    let m = ped.matrix().get();
    let h = x(m.pos().z().read()).fsub_m(hit_z);
    if !h.fcom(gf(0x859918)).test_parity(5) {
        return Some(in_air_done(this, ped));
    }
    if ped.ped_flags().read().bits() & 1 != 0 || ped.attached_to().is_some() {
        return Some(in_air_done(this, ped));
    }
    None
}

/// `CTaskSimpleInAir::ProcessPed(CPed*)` (0x680600, `ret 4`; the climb test continues through the island 0x404880,
/// which loads ped +0x530). Fall shout once the 500 ms timer expired (`Say(0x166 player / 0x15A)` unless state
/// 0x27, when vz·[0x858B40] <= [0x870644]); first frame (no anim +0x1C): ped +0x46C |= 0x200 and the jump-glide
/// (0x76/0x80; the blend result is not stored, as in the original), vault (0x79, with a second delete callback)
/// or fall-glide (0x79) anim; the glide anim 0x80 pushes the ped up (`ApplyMoveForce(0, 0, step·mass·k)`);
/// climbing out of a jump (parent's parent 0xD3, falling-towards-wall dot < k, counter +0x28 < 1000) applies
/// `forward·(k - dot)·mass` and advances the counter by `_ftol(step·[0x858B38]·[0x858C4C])`; otherwise the
/// minimum vz is tracked, a vertical line below the ped (unless already on ground) or the vault counter decides
/// landing; still falling fast without a fall anim → the fall anim 0x78. A jump-glide (+0x24 bit 0) player with no
/// climb entity yet tests for a climb (`TestForClimb`, reference registered on +0x38) or marks the parent jump
/// task (+0xE) when the heading +0x14 < [0x859948]. The original keeps `&this->+0x38` in its own argument slot.
/// Ported, not registered: the first build set ped +0x46C bit 0 (standing) on every landing, which the bytes do
/// only after the slow-fall counter (0x680A3D, the `or` sits just before the 0x680A44 target); the grove walk
/// diverged at frame 257 (`peds`) with it. Fixed after the verification runs; needs an L3 rerun before the hook
/// is registered again. SAMP-4: registered for phase B only (`#[native]`; phase A keeps the original until that
/// rerun): native sa-game reaches it whenever the player falls (a spawn sets the ped 0.5 m above the point).
pub fn in_air_process_ped(this: GPtr<u8>, ped: Ped) -> u8 {
    let task_simple_in_air = TaskSimpleInAir::from(this);
    let m = ped.matrix().get().ptr();
    let mut pos = [MatrixLink::from(m).pos().x().bits().read(), f32_of(x(MatrixLink::from(m).pos().y().read())).to_bits(), f32_of(x(MatrixLink::from(m).pos().z().read())).to_bits()];
    let z_end = f32_of(x(MatrixLink::from(m).pos().z().read()).fsub_m(FOUR.get()));
    let clump = ped.rw_object().bits().read();
    if task_simple_in_air.timer().started().read_raw() != 0 {
        if task_simple_in_air.timer().stopped().read_raw() != 0 {
            task_simple_in_air.timer().start_time().write(time_ms());
            task_simple_in_air.timer().stopped().write_raw(0);
        }
        let end = (task_simple_in_air.timer().interval().read() as u32).wrapping_add(task_simple_in_air.timer().start_time().read());
        if time_ms() >= end
            && (ped.ped_state().read() as u32) != 0x27
            && !x(ped.move_speed().z().read()).fmul_m(FIFTY.get()).fcom(gf(0x870644)).test_parity(0x41)
        {
            let id = if ped_is_player(ped.ptr()) != 0 { 0x166 } else { 0x15A };
            ped_say(ped.ptr(), id, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
            task_simple_in_air.timer().started().write_raw(0);
        }
    }
    if !task_simple_in_air.anim().is_some() {
        ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() | 0x200));
        let fl = task_simple_in_air.flags().read().bits();
        if fl & 1 != 0 {
            let mut a = clump_get_association(GPtr::from_addr(clump as usize), 0x76);
            task_simple_in_air.anim().set_raw(a);
            if a.is_null() {
                a = clump_get_association(ped.rw_object().read(), 0x80);
                task_simple_in_air.anim().set_raw(a);
            }
            if assoc_fading(GPtr::<u8>::from(task_simple_in_air.anim().read())) {
                anim_blend_animation(ped.rw_object().read(), 0, 0x76, f32::from_bits(0x4080_0000));
            }
        } else if fl & 2 != 0 {
            if !x(ped.move_speed().z().read()).fcom(gf(0x8703A8)).test_parity(0x41) {
                let a = anim_blend_animation(ped.rw_object().read(), 0, 0x79, f32::from_bits(0x4080_0000));
                task_simple_in_air.anim().set_raw(a);
                assoc_set_delete_callback(a, IN_AIR_DELETE_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((this.addr() as u32) as usize)) as u32);
                task_simple_in_air.anim().get().blend_delta().write(0.5);
                task_simple_in_air.anim().get().blend_amount().write(1.0);
            }
        } else {
            if !task_simple_in_air.anim().is_some() {
                let a = clump_get_association(ped.rw_object().read(), 0x80);
                task_simple_in_air.anim().set_raw(a);
            }
            if assoc_fading(GPtr::<u8>::from(task_simple_in_air.anim().read())) {
                let a = anim_blend_animation(ped.rw_object().read(), 0, 0x79, f32::from_bits(0x4080_0000));
                task_simple_in_air.anim().set_raw(a);
            }
        }
        let a = GPtr::<u8>::from(task_simple_in_air.anim().read());
        if !a.is_null() {
            assoc_set_delete_callback(a, IN_AIR_DELETE_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((this.addr() as u32) as usize)) as u32);
        }
    }
    'body: {
        let a = GPtr::<u8>::from(task_simple_in_air.anim().read());
        if !a.is_null() && AnimBlendAssociation::from(a).anim_id().read() as u16 == 0x80 && !ped.ped_flags().byte_intersects(PedFlags::IS_STANDING) {
            let cur = x(AnimBlendAssociation::from(a).current_time().read());
            let total = x(rd::<f32>(GPtr::<u8>::from(AnimBlendAssociation::from(a).hierarchy().read()), 0x10));
            if !total.fcom(cur).test_any(0x41)
                && (!x(AnimBlendAssociation::from(a).blend_amount().read()).fcom(gf(0x858624)).test_any(1)
                    || !x(AnimBlendAssociation::from(a).blend_delta().read()).fcom(gf(0x858B50)).test_any(0x41))
            {
                let f = gf(TIME_STEP).fmul_m(ped.mass().read()).fmul_m(SEVEN_TWENTIETHS_AT_8703AC.get()).fmul_m(ONE_OVER_125.get());
                physical_apply_move_force(ped.ptr(), 0.0, 0.0, f32_of(f));
                break 'body;
            }
        }
        let c0 = gf(0x858B50);
        let vz_up = x(ped.move_speed().z().read()).fcom(c0).test_parity(0x41);
        let moving = vz_up
            && (x(ped.move_speed().x().read()).fcom(c0).test_parity(0x44)
                || x(ped.move_speed().y().read()).fcom(c0).test_parity(0x44)
                || x(ped.move_speed().z().read()).fcom(c0).test_parity(0x44));
        let climb_out = moving
            || (!task_simple_in_air.flags().read().contains(TaskSimpleInAirFlags::USING_FALL_GLIDE) && matches!(ped.ped_state().read() as u32, 0x36 | 0x37));
        if climb_out {
            if task_simple_in_air.flags().read().contains(TaskSimpleInAirFlags::USING_FALL_GLIDE) {
                break 'body;
            }
            let p = GPtr::<u8>::from(task_simple_in_air.parent().read());
            if p.is_null() {
                break 'body;
            }
            let pp = GPtr::<u8>::from(TaskComplex::from(p).parent().read());
            if pp.is_null() || v_get_task_type(pp) != 0xD3 {
                break 'body;
            }
            let m = ped.matrix().get().ptr();
            let fwd = m.byte_add(0x10);
            let dot = f32_of(
                x(ped.move_speed().z().read())
                    .fmul_m(MatrixLink::from(m).forward().z().read())
                    .fadd(x(ped.move_speed().y().read()).fmul_m(Vector::from(fwd).y().read()))
                    .fadd(x(ped.move_speed().x().read()).fmul_m(Vector::from(fwd).x().read())),
            );
            let k = f32_of(gf(0x8703B0).fmul_m(HALF_AT_8703A4.get()));
            if x(dot).fcom(x(k)).test_parity(5) || task_simple_in_air.process_counter().read() as i32 >= 0x3E8 {
                break 'body;
            }
            let f = f32_of(x(k).fsub_m(dot).fmul_m(ped.mass().read()));
            let mut out = [0u32; 3];
            let op = buf(&mut out);
            vector_mul(op, fwd, f);
            physical_apply_move_force_vec(ped.ptr(), sa_math::vector::CVector::new(f32::from_bits(out[0]), f32::from_bits(out[1]), f32::from_bits(out[2])));
            let n = ftol32(gf(TIME_STEP).fmul_m(ONE_FIFTIETH.get()).fmul_m(THOUSAND.get()));
            task_simple_in_air.process_counter().write(((task_simple_in_air.process_counter().read() as i32).wrapping_add(n)) as u32);
            break 'body;
        }
        // 0x6809AF
        if !x(ped.move_speed().z().read()).fcom(x(task_simple_in_air.min_z_speed().read())).test_parity(5) {
            task_simple_in_air.min_z_speed().bits().write(ped.move_speed().z().bits().read());
        }
        let mut cp = [0u32; 0xB];
        let mut hit_ent = [0u32; 1];
        let ground = if ped.ped_flags().byte_intersects(PedFlags::IS_STANDING) {
            true
        } else {
            world_process_vertical_line(
                buf(&mut pos), f32::from_bits(z_end.to_bits()), buf(&mut cp), buf(&mut hit_ent), 1, 1, 0, 1, 0, 0, GPtr::NULL,
            ) != 0
        };
        let hit_z = f32::from_bits(cp[2]);
        if task_simple_in_air.flags().read().contains(TaskSimpleInAirFlags::USING_FALL_GLIDE) {
            let vz = x(ped.move_speed().z().read());
            if !vz.fcom(gf(0x858B50)).test_parity(0x41) && !x(ped.move_speed().z().read()).fcom(gf(0x8D2EFC)).test_any(0x41) {
                let n = (task_simple_in_air.process_counter().read() as i32).wrapping_add(1);
                task_simple_in_air.process_counter().write(n as u32);
                if n > MAX_SLOW_FALL_FRAMES.get() {
                    // 0x680A3D: only the slow-fall counter marks the ped standing (+0x46C bit 0)
                    ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() | 1));
                    if let Some(r) = in_air_landed(this, ped, hit_z) {
                        return r;
                    }
                    break 'body;
                }
            } else {
                task_simple_in_air.process_counter().write(0);
            }
        }
        if ground {
            if let Some(r) = in_air_landed(this, ped, hit_z) {
                return r;
            }
            break 'body;
        }
        if ped.ped_state().read() as u32 == 0x27 || x(ped.move_speed().z().read()).fcom(gf(0x858EF4)).test_parity(5) {
            break 'body;
        }
        let a = GPtr::<u8>::from(task_simple_in_air.anim().read());
        if a.is_null() || AnimBlendAssociation::from(a).anim_id().read() as u16 == 0x78 {
            break 'body;
        }
        assoc_set_delete_callback(a, DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
        let n = anim_blend_animation(ped.rw_object().read(), 0, 0x78, f32::from_bits(0x4080_0000));
        task_simple_in_air.anim().set_raw(n);
        assoc_set_delete_callback(n, IN_AIR_DELETE_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((this.addr() as u32) as usize)) as u32);
    }
    // 0x680A7A
    if !task_simple_in_air.flags().read().contains(TaskSimpleInAirFlags::USING_JUMP_GLIDE) || task_simple_in_air.climb_entity().is_some() {
        return 0;
    }
    let st = ped.ped_state().read() as u32;
    if st == 0x36 || st == 0x37 || ped_is_player(ped.ptr()) == 0 || g::<u32>(0xB72914).read() != 0 {
        return 0;
    }
    if x(ped.move_speed().z().read()).fcom(gf(0x858FDC)).test_any(0x41) {
        return 0;
    }
    let (vy, vx) = (x(ped.move_speed().y().read()), x(ped.move_speed().x().read()));
    let sp = vx.fmul(vx).fadd(vy.fmul(vy)).fsqrt();
    if sp.fcom(gf(0x858C28)).test_any(0x41) {
        return 0;
    }
    let mut jump = GPtr::<u8>::NULL;
    let p = GPtr::<u8>::from(task_simple_in_air.parent().read());
    if !p.is_null() && v_get_task_type(p) == 0xF0 {
        jump = GPtr::<u8>::from(task_simple_in_air.parent().read());
        if !jump.is_null() && rd::<u8>(jump, 0xE) != 0 {
            return 0;
        }
    }
    let r = climb_test_for_climb(ped.ptr(), this.byte_add(8), this.byte_add(0x14), this.byte_add(0x18), 0);
    task_simple_in_air.climb_entity().set_raw(r);
    if !r.is_null() {
        entity_register_reference(r.into(), this.byte_add(0x38));
        return 0;
    }
    if !x(task_simple_in_air.angle().read()).fcom(gf(0x859948)).test_parity(5) && !jump.is_null() {
        wr::<u8>(jump, 0xE, 1);
    }
    0
}

// ---- CTaskSimpleGetUp / CTaskSimpleFall / evasive step --------------------------------------------------

#[hook]
impl TaskSimpleGetUp {
    /// `CTaskSimpleGetUp::ProcessPed(CPed*)` (0x67FA80, `ret 4`): ped +0x528 |= 8; finished (+9) → true. Without an anim
    /// (+0xC) `StartAnim`; with one the ped's +0x478 bit 3 is cleared. Until the anim passed [0x858F34] of its length
    /// (or without an anim) ped +0x474 |= 0x100000. False.
    #[hook(addr = 0x67FA80, conv = thiscall, name = "CTaskSimpleGetUp::ProcessPed", expect = "56 57 8B 7C 24 0C")]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        let ped_view = Ped::from(ped);
        ped_view.ped_ik().flags().update(|f| f | PedIkFlags::SLOPE_PITCH);
        if self.is_finished().read() {
            return 1;
        }
        let has = self.anim().is_some() || {
            get_up_start_anim(self.ptr(), ped);
            self.anim().is_some()
        };
        if has {
            ped_view.ped_flags4().update(|f| f - PedFlags4::STUCK_UNDER_CAR);
        }
        let a = self.anim().get().ptr();
        let early = a.is_null() || {
            let cur = x(AnimBlendAssociation::from(a).current_time().read());
            let part = x(rd::<f32>(GPtr::<u8>::from(AnimBlendAssociation::from(a).hierarchy().read()), 0x10)).fmul_m(THREE_QUARTERS.get());
            !part.fcom(cur).test_any(0x41)
        };
        if early {
            ped_view.ped_flags3().update(|f| f | PedFlags3::FALLEN_DOWN);
        }
        0
    }
}

/// `CTaskSimpleGetUp::FinishGetUpAnimCB(CAnimBlendAssociation*, void* task)` (0x678110, cdecl): the task's anim
/// (+0xC, no null check) gets blend delta -1000 and is dropped; +9 (finished) and +8 set.
#[hook(addr = 0x678110, conv = cdecl, name = "CTaskSimpleGetUp::FinishGetUpAnimCB", expect = "8B 44 24 08 8B 50 0C")]
pub fn get_up_finish_anim_cb(_assoc: GPtr<u8>, task: GPtr<u8>) {
    let a = rd::<GPtr<u8>>(task, 0xC);
    wr::<u8>(task, 9, 1);
    wr::<u32>(a, 0x1C, 0xC47A_0000);
    wr::<u32>(task, 0xC, 0);
    wr::<u8>(task, 8, 1);
}

#[hook]
impl TaskSimpleFall {
    /// `CTaskSimpleFall::ProcessPed(CPed*)` (0x67FAF0, `ret 4`): ped +0x528 |= 8, +0x474 |= 0x100000. Landed (+8) on
    /// the ground (+0x46C bit 0 or +0x470 bit 0x80000): the down time +0x1C counts down by `_ftol(step·[0x858B38]·
    /// [0x858C4C])` (unsigned; true once it ran out, +0x1C = 0); above [0x8D2EF4] a player with a pad whose word
    /// +0x10E is 0 (not +0x474 bit 6, state != 0x3F) is cut to [0x8D2EF4] minus one step. Otherwise the fall anim is
    /// started when there is none (+0x14) and not landed, and `ProcessFall` runs. False unless done.
    #[hook(addr = 0x67FAF0, conv = thiscall, name = "CTaskSimpleFall::ProcessPed", expect = "56 8B 74 24 08")]
    pub fn process_ped(self, ped: GPtr<u8>) -> u8 {
        let ped_view = Ped::from(ped);
        ped_view.ped_ik().flags().update(|f| f | PedIkFlags::SLOPE_PITCH);
        ped_view.ped_flags3().update(|f| f | PedFlags3::FALLEN_DOWN);
        let landed = self.is_finished().read_raw();
        let step = || ftol32(gf(TIME_STEP).fmul_m(ONE_FIFTIETH.get()).fmul_m(THOUSAND.get())) as u32;
        if landed != 0 && (rd::<u8>(ped, 0x46C) & 1 != 0 || ped_view.ped_flags2().read().contains(PedFlags2::IS_DROWNING)) {
            let n = step();
            let t = self.current_down_time().read();
            if t <= n {
                self.current_down_time().write(0);
                return 1;
            }
            let t = t - n;
            self.current_down_time().write(t);
            if t > MAX_PLAYER_DOWN_TIME.get()
                && ped_is_player(ped) != 0
                && !ped_view.ped_flags3().byte_intersects(PedFlags3::IS_BEING_ARRESTED)
                && ped_view.ped_state().read() as u32 != 0x3F
                && !player_get_pad(ped).is_null()
                && rd::<u16>(player_get_pad(ped), 0x10E) == 0
            {
                let n = step();
                self.current_down_time().write(MAX_PLAYER_DOWN_TIME.get().wrapping_sub(n));
            }
            return 0;
        }
        if !self.anim().is_some() && landed == 0 {
            fall_start_anim(self.ptr(), ped);
        }
        fall_process_fall(self.ptr(), ped);
        0
    }
}

#[hook]
impl TaskComplexEvasiveStep {
    /// `CTaskComplexEvasiveStep::CreateSubTask(int32 type)` (0x6533E0, `ret 4`): 0x1F5 → `CTaskSimpleEvasiveStep(+0x18)`;
    /// 0x386 → `CTaskSimpleAchieveHeading(f32(GetRadianAngleBetweenPoints(-dir.x, -dir.y, 0, 0)), 2, [0x86FC80])` (the
    /// angle computed after the allocation); anything else null.
    #[hook(addr = 0x6533E0, conv = thiscall, name = "CTaskComplexEvasiveStep::CreateSubTask", expect = "6A FF 68 06 34 84 00")]
    pub fn create_sub_task(self, ty: u32) -> GPtr<u8> {
        match ty {
            0x1F5 => {
                let t = task_new(0x14);
                if t.is_null() { GPtr::NULL } else { evasive_step_simple_ctor(t, self.entity().bits().read()) }
            }
            0x386 => {
                let t = task_new(0x18);
                if t.is_null() {
                    return GPtr::NULL;
                }
                let y = f32_of(x(self.pos().y().read()).fchs());
                let xx = f32_of(x(self.pos().x().read()).fchs());
                let h = f32_of(X87::from_f64_exact(general_get_radian_angle_between_points(xx, y, 0.0, 0.0).to_f64()));
                let k = HEADING_B.get();
                achieve_heading_ctor(t, f32::from_bits(h.to_bits()), 0x4000_0000, k)
            }
            _ => GPtr::NULL,
        }
    }
}

#[hook]
impl TaskSimpleEvasiveStep {
    /// `CTaskSimpleEvasiveStep::StartAnim(CPed*)` (0x655EA0, `ret 4`): blends anim 0x7E (delta 8) into +0x10, clears
    /// its +0x2E bit 2 and sets `FinishAnimEvasiveStepCB` (0x653290) with this task.
    #[hook(addr = 0x655EA0, conv = thiscall, name = "CTaskSimpleEvasiveStep::StartAnim", expect = "8B 44 24 04 56")]
    pub fn start_anim(self, ped: Ped) {
        let a = anim_blend_animation(ped.rw_object().read(), 0, 0x7E, f32::from_bits(0x4100_0000));
        self.assoc().write(a.into());
        wr::<u8>(a, 0x2E, rd::<u8>(a, 0x2E) & 0xFB);
        assoc_set_finish_callback(self.assoc().get().ptr(), 0x653290, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
    }
}

/// `fild` of a dword the original treats as unsigned (`fild`, then `fadd [0x858C54]` = 2^32 when negative).
pub(crate) fn fild_u32(v: i32) -> X87 {
    let f = xi(v);
    if v < 0 { f.fadd_m(TWO_TO_THE_32.get()) } else { f }
}

#[hook]
impl TaskSimpleGetUp {
    /// `CTaskSimpleGetUp::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x677FE0, `ret 0xC`). Priority 2: the
    /// anim (+0xC) gets blend delta -1000, ped +0x478 bit 3 cleared, true. Priority 1: a damage event (type 9) with
    /// both +0x40 and +0xC bytes set keeps the anim (but aborts); another damage event keeps it when one frame
    /// (`_ftol(step·[0x858B38]·[0x858C4C])`·[0x858B3C]) is less than the time since the event (+0x18), both as unsigned
    /// floats; other events abort only with priority >= 0x3D. Aborting drops the anim (default finish callback),
    /// sets +9 and +8 and clears ped +0x478 bit 3; with a kept anim the task aborts only when already finished (+8)
    /// or for the first damage case. Other priorities: false.
    #[hook(addr = 0x677FE0, conv = thiscall, name = "CTaskSimpleGetUp::MakeAbortable", expect = "8B 44 24 08 83 F8 02")]
    pub fn make_abortable(self, ped: GPtr<u8>, prio: i32, ev: GPtr<u8>) -> u8 {
        let done = |ped: GPtr<u8>| {
            wr::<u32>(ped, 0x478, rd::<u32>(ped, 0x478) & 0xFFFF_FFF7);
            1
        };
        if prio == 2 {
            let a = self.anim().get().ptr();
            if !a.is_null() {
                AnimBlendAssociation::from(a).blend_delta().write(-1000.0);
            }
            return done(ped);
        }
        if prio != 1 {
            return 0;
        }
        let mut keep = false;
        let mut flag = false;
        if !ev.is_null() {
            if v_get_event_type(ev) == 9 {
                if rd::<u8>(ev, 0x40) != 0 && rd::<u8>(ev, 0xC) != 0 {
                    flag = true;
                } else {
                    let d = fild_u32(sa_core::timer::TIME_MS.get().wrapping_sub(rd::<u32>(ev, 0x18)) as i32);
                    let n = ftol32(gf(TIME_STEP).fmul_m(ONE_FIFTIETH.get()).fmul_m(THOUSAND.get()));
                    let f = fild_u32(n).fmul_m(THREE.get());
                    if !f.fcom(d).test_parity(5) {
                        keep = true;
                    }
                }
            } else if (v_get_event_priority(ev) as i32) < 0x3D {
                return 0;
            }
        }
        let a = self.anim().get().ptr();
        if !a.is_null() && !keep {
            assoc_set_finish_callback(a, DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
            self.anim().write(None);
            self.is_finished().write(true);
            self.has_ped_got_up().write(true);
            return done(ped);
        }
        if self.has_ped_got_up().read() || flag {
            return done(ped);
        }
        0
    }
}

#[hook]
impl TaskSimpleFall {
    /// `CTaskSimpleFall::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x678370, `ret 0xC`): the get-up anim
    /// 0x7D (else 0x7C) of the ped; priority 2: the fall anim (+0xC id) and that anim get delta -1000, +8 = 1, +0x1C =
    /// 0, true. Priority 1 with a damage event (type 9) on a ped whose +0x540 < [0x858624], or an event of type 0x42,
    /// priority 0x47 or type 0x5D (each asked again): blend delta [0x85B320] for 0x42/0x5D, else -2, written to the
    /// get-up anim and the task's anim (+0x14, dropped with the default finish callback); +0x14/+0x1C = 0, +8 = 1,
    /// true. Otherwise false.
    #[hook(addr = 0x678370, conv = thiscall, name = "CTaskSimpleFall::MakeAbortable", expect = "53 8B 5C 24 08")]
    pub fn make_abortable(self, ped: Ped, prio: i32, ev: GPtr<u8>) -> u8 {
        let mut up = clump_get_association(ped.rw_object().read(), 0x7D);
        if up.is_null() {
            up = clump_get_association(ped.rw_object().read(), 0x7C);
        }
        if prio == 2 {
            let a = clump_get_association(ped.rw_object().read(), self.anim_id().read() as u32);
            if !a.is_null() {
                AnimBlendAssociation::from(a).blend_delta().write(-1000.0);
            }
            if !up.is_null() {
                wr::<u32>(up, 0x1C, 0xC47A_0000);
            }
            self.is_finished().write(true);
            self.current_down_time().write(0);
            return 1;
        }
        if prio != 1 || ev.is_null() {
            return 0;
        }
        let go = (v_get_event_type(ev) == 9 && !x(ped.health().read()).fcom(gf(0x858624)).test_parity(5))
            || v_get_event_type(ev) == 0x42
            || v_get_event_priority(ev) == 0x47
            || v_get_event_type(ev) == 0x5D;
        if !go {
            return 0;
        }
        let v = if v_get_event_type(ev) == 0x42 || v_get_event_type(ev) == 0x5D { gf(0x85B320) } else { x(-2.0) };
        if !up.is_null() {
            wr::<f32>(up, 0x1C, f32_of(v));
        }
        let a = self.anim().get().ptr();
        if !a.is_null() {
            AnimBlendAssociation::from(a).blend_delta().write(f32_of(v));
            assoc_set_finish_callback(self.anim().get().ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
        }
        self.anim().write(None);
        self.current_down_time().write(0);
        self.is_finished().write(true);
        1
    }
}

#[hook]
impl TaskComplexFallAndGetUp {
    /// `CTaskComplexFallAndGetUp::CreateSubTask(int32 type)` (0x678900, `ret 4`): 0xCD → the inlined `CTaskSimpleGetUp`
    /// (pool slot 0x10: `CTaskSimple` base, +8/+9 = 0, +0xC = 0, vtable 0x8703E0); 0xCF → `CTaskSimpleFall(+0xC, +0x10,
    /// +0x14)`; anything else null.
    #[hook(addr = 0x678900, conv = thiscall, name = "CTaskComplexFallAndGetUp::CreateSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_sub_task(self, ty: u32) -> GPtr<u8> {
        match ty {
            0xCD => {
                let t = task_new(0x10);
                if t.is_null() {
                    return GPtr::NULL;
                }
                task_simple_ctor(t);
                wr::<u8>(t, 8, 0);
                wr::<u8>(t, 9, 0);
                wr::<u32>(t, 0xC, 0);
                wr::<u32>(t, 0, 0x8703E0);
                t
            }
            0xCF => {
                let t = task_new(0x20);
                if t.is_null() {
                    return GPtr::NULL;
                }
                let (c, b, a) = (self.fall_down_time().read() as u32, self.fall_anim_group().read() as u32, self.fall_anim_id().read() as u32);
                fall_ctor(t, a, b, c)
            }
            _ => GPtr::NULL,
        }
    }
}

#[hook]
impl TaskSimpleFall {
    /// `CTaskSimpleFall::StartAnim(CPed*)` (0x67CA40, `ret 4`): false while the ped stands on something (+0xFC).
    /// Anim 0xBF reuses 0x69 (else 0x6A) when the ped plays it; another anim id (+0xC) already playing is restarted
    /// (time 0, blend 0, delta 8, flags |5 & ~8); else it is blended in (group +0x10, delta 8, flags |4 & ~8) and 0x6A
    /// starts at 0.4. Every found/blended anim gets `FinishFallAnimCB` (0x6786B0) with this task. True.
    #[hook(addr = 0x67CA40, conv = thiscall, name = "CTaskSimpleFall::StartAnim", expect = "56 57 8B 7C 24 0C")]
    pub fn start_anim(self, ped: Ped) -> u8 {
        if ped.attached_to().is_some() {
            return 0;
        }
        let id = self.anim_id().read() as u32;
        let me = self.ptr().addr() as u32;
        if id == 0xBF {
            let mut a = clump_get_association(ped.rw_object().read(), 0x69);
            self.anim().write(a.into());
            if a.is_null() {
                a = clump_get_association(ped.rw_object().read(), 0x6A);
                self.anim().write(a.into());
            }
            let a = self.anim().get().ptr();
            if !a.is_null() {
                assoc_set_finish_callback(a, 0x6786B0, GPtr::<u8>::addr(GPtr::from_addr(me as usize)) as u32);
            }
            return 1;
        }
        let a = clump_get_association(ped.rw_object().read(), id);
        self.anim().write(a.into());
        if !a.is_null() {
            assoc_set_current_time(a, 0.0);
            self.anim().get().blend_amount().write(0.0);
            self.anim().get().blend_delta().write(8.0);
            let a = self.anim().get();
            a.flags().byte_insert(AnimFlags::IS_PLAYING | AnimFlags::IS_BLEND_AUTO_REMOVE);
            let a = self.anim().get();
            a.flags().byte_remove(AnimFlags::IS_FINISH_AUTO_REMOVE);
            assoc_set_finish_callback(self.anim().get().ptr(), 0x6786B0, GPtr::<u8>::addr(GPtr::from_addr(me as usize)) as u32);
            return 1;
        }
        let (id, grp) = (self.anim_id().read() as u32, self.anim_group().read() as u32);
        let a = anim_blend_animation(ped.rw_object().read(), grp, id, f32::from_bits(0x4100_0000));
        self.anim().write(a.into());
        AnimBlendAssociation::from(a).flags().byte_insert(AnimFlags::IS_BLEND_AUTO_REMOVE);
        let a = self.anim().get();
        a.flags().byte_remove(AnimFlags::IS_FINISH_AUTO_REMOVE);
        assoc_set_finish_callback(self.anim().get().ptr(), 0x6786B0, GPtr::<u8>::addr(GPtr::from_addr(me as usize)) as u32);
        if self.anim_id().read() as u32 == 0x6A {
            assoc_set_current_time(self.anim().get().ptr(), f32::from_bits(0x3ECC_CCCD));
        }
        1
    }

    /// `CTaskSimpleFall::ProcessFall(CPed*)` (0x6784C0, `ret 4`; EAX not meaningful). A falling player (+0x470 bit 4
    /// or sign bit) not yet on the ground: the get-up anim (the first 0x10-flag association when it is 0x7C/0x7D,
    /// else 0x7C, else 0x7D) is fast-forwarded to [0x87039C] (flags |1) once it crossed [0x8703A0] with blend >
    /// [0x858C24] and delta >= [0x858B50]; without one, a first 0x10-flag anim past [0x858C98] of its length blends
    /// 0x7D (its flag bit 11) or 0x7C. Otherwise (or a non-player) on the ground (+0x46C bit 0, not bit 1): a get-up
    /// anim 0x7C/0x7D gets speed 3 and clears +0x470 bit 4; else the bit is cleared when the first 0x10-flag anim
    /// has flags bit 0 clear.
    #[hook(addr = 0x6784C0, conv = thiscall, name = "CTaskSimpleFall::ProcessFall", expect = "53 55 56 8B 74 24 10")]
    pub fn process_fall(self, ped: GPtr<u8>) {
        let ped_view = Ped::from(ped);
        let falling = |ped: GPtr<u8>| {
            let fl = rd::<u32>(ped, 0x470);
            fl & 0x10 != 0 || (fl as i32) < 0
        };
        if ped_is_player(ped) != 0 && falling(ped) && !ped_view.ped_flags().byte_intersects(PedFlags::IS_STANDING) {
            let first = clump_get_first_association_flags(ped_view.rw_object().read(), 0x10);
            let mut up = if !first.is_null() && matches!(rd::<u16>(first, 0x2C), 0x7C | 0x7D) {
                first
            } else {
                clump_get_association(ped_view.rw_object().read(), 0x7C)
            };
            if up.is_null() {
                up = clump_get_association(ped_view.rw_object().read(), 0x7D);
            }
            if up.is_null() {
                if first.is_null() {
                    return;
                }
                let cur = x(rd::<f32>(first, 0x20));
                let part = x(rd::<f32>(rd::<GPtr<u8>>(first, 0x14), 0x10)).fmul_m(FOUR_FIFTHS.get());
                if part.fcom(cur).test_parity(5) {
                    return;
                }
                let bit = (rd::<u16>(first, 0x2E) as u32 >> 0xB) & 1 != 0;
                let id = if bit { 0x7D } else { 0x7C };
                anim_blend_animation(ped_view.rw_object().read(), 0, id, f32::from_bits(0x4100_0000));
                return;
            }
            if x(rd::<f32>(up, 0x18)).fcom(gf(0x858C24)).test_any(0x41)
                || x(rd::<f32>(up, 0x1C)).fcom(gf(0x858B50)).test_any(1)
                || x(rd::<f32>(up, 0x20)).fcom(gf(0x8703A0)).test_any(0x41)
                || x(rd::<f32>(up, 0x20)).fsub_m(rd::<f32>(up, 0x28)).fcom(gf(0x8703A0)).test_parity(0x41)
            {
                return;
            }
            assoc_set_current_time(up, ZERO_AT_87039C.get());
            wr::<u16>(up, 0x2E, rd::<u16>(up, 0x2E) | 1);
            return;
        }
        if !falling(ped) || !ped_view.ped_flags().byte_intersects(PedFlags::IS_STANDING) || ped_view.ped_flags().read().contains(PedFlags::WAS_STANDING) {
            return;
        }
        let mut a = clump_get_association(ped_view.rw_object().read(), 0x7C);
        if a.is_null() {
            a = clump_get_association(ped_view.rw_object().read(), 0x7D);
        }
        if !a.is_null() {
            ped_view.ped_flags2().update(|f| f - PedFlags2::KNOCKED_UP_INTO_AIR);
            wr::<u32>(a, 0x24, 0x4040_0000);
            return;
        }
        let f = clump_get_first_association_flags(ped_view.rw_object().read(), 0x10);
        if f.is_null() || rd::<u8>(f, 0x2E) & 1 != 0 {
            return;
        }
        ped_view.ped_flags2().update(|f| f - PedFlags2::KNOCKED_UP_INTO_AIR);
    }
}

/// The damage branch of `CTaskSimpleGetUp::StartAnim` (0x67C870): ped +0x478 |= 8; a player takes `step` (when >
/// [0x858B50]), any other ped with pad 0 word +0x10E set takes 1000, as weapon 0x32 damage to body part 3 from the
/// blocking vehicle: stack `CPedDamageResponseCalculator` + `CEventDamage` (the bool argument is the dword
/// `(ped +0x46C >> 8) & 0xFFFFFF01`, as pushed), `ComputeDamageResponse` into the event's response (+0x38) when
/// it affects the ped, else event +0x42 = 1; added to the ped's event group (+0x68 of intelligence); false.
fn get_up_damage(ped: Ped, veh: GPtr<u8>) -> u8 {
    ped.ped_flags4().update(|f| f | PedFlags4::STUCK_UNDER_CAR);
    let dmg = if ped_is_player(ped.ptr()) != 0 {
        let ts = gm(TIME_STEP);
        if x(ts).fcom(gf(0x858B50)).test_any(0x41) {
            return 0;
        }
        ts
    } else {
        if rd::<u16>(pad_get_pad(0), 0x10E) == 0 {
            return 0;
        }
        1000.0
    };
    let mut calc = [0u32; 5];
    let mut ev = [0u32; 0x11];
    let cp = buf(&mut calc);
    let ep = buf(&mut ev);
    damage_calc_ctor(cp, veh.addr() as u32, f32::from_bits(dmg.to_bits()).to_bits(), 0x32, 3, 0);
    let flag = (ped.ped_flags().read().bits() >> 8) & 0xFFFF_FF01;
    event_damage_ctor(ep, veh, sa_core::timer::TIME_MS.get(), 0x32, 3, 0, 0, flag);
    if event_damage_affects_ped(ep, ped.ptr()) != 0 {
        damage_calc_compute_damage_response(cp, ped.ptr(), ep.byte_add(0x38), 1);
    } else {
        wr::<u8>(ep, 0x42, 1);
    }
    EventGroup::from(ped.intelligence().read().byte_add(0x68)).add(ep.into(), 0);
    event_damage_dtor(ep);
    damage_calc_dtor(cp);
    0
}

#[hook]
impl TaskSimpleGetUp {
    /// `CTaskSimpleGetUp::StartAnim(CPed*)` (0x67C770, `ret 4`). A car blocking the spot (`IsPositionClearOfCars`, not
    /// wrecked/state 9, not +0x594 == 2, not the ped's ground entity +0xFC or +0x568) → damage branch. Otherwise a
    /// valid vehicle in ped +0x128 (type bits 2, same checks): on the ped's 8-frame slot ((+0x20 + frame - 3) & 7 ==
    /// 0) its collision with the ped is tested (`ProcessColModels` into 0xC18F98), a hit or another frame → damage
    /// branch. Else ped +0x128 = 0, the get-up anim 0x73 (with an 0x800-flag association) or 0x70 is blended (delta
    /// 1000, `FinishGetUpAnimCB` with this task, stored in +0xC), `SetPedState(1)`, true. The original keeps the step /
    /// 1000 in its ped argument slot (a Rust local here).
    #[hook(addr = 0x67C770, conv = thiscall, name = "CTaskSimpleGetUp::StartAnim", expect = "6A FF 68 30 63 84 00")]
    pub fn start_anim(self, ped: Ped) -> u8 {
        let veh = ped_placement_is_position_clear_of_cars(ped.ptr());
        if !veh.is_null()
            && Vehicle::from(veh).kind().raw().read() as u32 != 9
            && Vehicle::from(veh).sub_kind().raw().read() as u32 != 2
            && veh != ped.attached_to().get().ptr()
            && veh != ped.standing_on_entity().get().ptr()
        {
            return get_up_damage(ped, veh);
        }
        let a = ped.entity_ignored_collision().get().ptr();
        if !a.is_null()
            && Entity::from(a).info().kind().get() == 2
            && rd::<u32>(a, 0x590) != 9
            && rd::<u32>(a, 0x594) != 2
            && vehicle_is_pointer_valid(a) != 0
        {
            let slot = (ped.random_seed().ptr().cast::<u8>().read() as u32).wrapping_add(FRAME_COUNTER.get()).wrapping_sub(3);
            if slot & 7 != 0 {
                return get_up_damage(ped, veh);
            }
            let mi = |e: GPtr<u8>| g::<GPtr<u8>>(0xA9B0C8 + (rd::<i16>(e, 0x22) as i32 as usize).wrapping_mul(4)).read();
            let vc = rd::<u32>(mi(ped.entity_ignored_collision().get().ptr()), 0x14);
            let pc = rd::<u32>(mi(ped.ptr()), 0x14);
            let pm = ped.matrix().bits().read();
            let vm = GPtr::<u8>::addr(placeable_get_matrix(ped.entity_ignored_collision().get().ptr())) as u32;
            if collision_process_col_models(GPtr::from_addr(pm as usize), GPtr::from_addr(pc as usize), GPtr::from_addr(vm as usize), GPtr::from_addr(vc as usize), GPtr::from_addr(0xC18F98), GPtr::NULL, GPtr::NULL, 0) > 0 {
                return get_up_damage(ped, veh);
            }
        }
        ped.entity_ignored_collision().write(None);
        let f = clump_get_first_association_flags(ped.rw_object().read(), 0x800);
        let id = if f.is_null() { 0x70 } else { 0x73 };
        let a = anim_blend_animation(ped.rw_object().read(), 0, id, f32::from_bits(0x447A_0000));
        self.anim().write(a.into());
        assoc_set_finish_callback(a, 0x678110, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
        ped_set_ped_state(ped.ptr(), 1);
        1
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_COMPLEX_IN_AIR_AND_LAND_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_IN_AIR_CONSTRUCTOR,
    HOOK_LAND_FINISH_ANIM_CB,
    HOOK_TASK_SIMPLE_LAND_RIGHT_FOOT_LANDED,
    HOOK_TASK_SIMPLE_LAND_LEFT_FOOT_LANDED,
    HOOK_TASK_COMPLEX_IN_AIR_AND_LAND_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_IN_AIR_AND_LAND_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_IN_AIR_AND_LAND_CONTROL_SUB_TASK,
    HOOK_TASK_SIMPLE_GET_UP_PROCESS_PED,
    HOOK_GET_UP_FINISH_ANIM_CB,
    HOOK_TASK_SIMPLE_FALL_PROCESS_PED,
    HOOK_TASK_COMPLEX_EVASIVE_STEP_CREATE_SUB_TASK,
    HOOK_TASK_SIMPLE_EVASIVE_STEP_START_ANIM,
    HOOK_TASK_SIMPLE_GET_UP_MAKE_ABORTABLE,
    HOOK_TASK_SIMPLE_FALL_MAKE_ABORTABLE,
    HOOK_TASK_COMPLEX_FALL_AND_GET_UP_CREATE_SUB_TASK,
    HOOK_TASK_SIMPLE_FALL_START_ANIM,
    HOOK_TASK_SIMPLE_FALL_PROCESS_FALL,
    HOOK_TASK_SIMPLE_GET_UP_START_ANIM,
];

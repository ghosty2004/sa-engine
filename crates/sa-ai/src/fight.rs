//! Hand-ported `CTaskSimpleFight` / `CMeleeInfo` and `CTaskSimpleDuck` (PORT-AI-2, helper B). Ported from the 1.0 US bytes (the exe wins over gta-reversed and the specs).
//! Every call to another catalogued function goes through `orig!` at the original address; task objects
//! keep their original vtables and come from the original task pool (`common::task_new`).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;
use sa_core::view::View;
use sa_anim::views::AnimBlendAssociation;
use sa_core::views::Entity;
use sa_anim::views::AnimFlags;

/// `CAnimBlendAssociation` finish/delete callback that does nothing (`CDefaultAnimCallback::DefaultAnimCB`).
const DEFAULT_ANIM_CB: u32 = 0x4D1390;
/// `CTaskSimpleDuck::DeleteDuckAnimCB` (0x692550), passed as the original address.
const DELETE_DUCK_ANIM_CB: u32 = 0x692550;
/// `CTimer::ms_fTimeStep`
const TIME_STEP: usize = 0xB7CB5C;

use sa_world::bindings::anim_blend_animation;
use sa_anim::bindings::anim_set_delete_callback;
use sa_anim::bindings::assoc_set_finish_callback as anim_set_finish_callback;
use sa_core::bindings::clump_get_association as clump_get_association_id;
use crate::bindings::fight_61c9b0;
use crate::bindings::fight_6240b0;
use crate::bindings::fight_dtor_orig;
use sa_world::bindings::ped_set_move_state;
use crate::bindings::use_gun_clear_anim;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::get_weapon_info as weapon_info_get;
use sa_core::bindings::intel_get_task_use_gun as ped_intelligence_get_task_use_gun;
use sa_core::bindings::matrix_mul_vec;
use sa_stream::bindings::streaming_request_model;
use sa_core::bindings::tm_get_simplest_active_task as task_manager_get_simplest_active_task;
use sa_anim::bindings::anim_add_block_ref;
use sa_stream::bindings::anim_remove_block_ref;
use sa_stream::bindings::get_anim_group_name as anim_get_anim_group_name;
use sa_stream::bindings::ped_is_player;
use sa_anim::bindings::get_animation_block as anim_get_animation_block;
use sa_world::bindings::get_pad_from_player as player_get_pad_from_player;
use sa_world::bindings::pad_get_target;
use sa_world::bindings::ped_audio_add_audio_event;
use sa_world::bindings::ped_get_weapon_skill;
use sa_world::bindings::ped_weapon_audio_add_audio_event;
use crate::bindings::task_simple_ctor;
use crate::bindings::task_simple_dtor;
use sa_anim::bindings::assoc_set_current_time as anim_set_current_time;
use sa_core::bindings::file_close as file_mgr_close_file;
use sa_stream::bindings::load_line as file_loader_load_line;
use sa_core::bindings::open_file as file_mgr_open_file;
use sa_core::bindings::strncmp as crt_strncmp;
use sa_world::bindings::anim_get_anim_block_name;
use sa_world::bindings::vector_add_assign;
use sa_world::bindings::vector_mul_scalar as vector_mul_float;
use crate::views::TaskManager;
use crate::be_hit::{melee_combos, melee_hit_offsets};
use sa_anim::manager::assoc_group;
use crate::views::{TaskSimpleDuck, TaskSimpleFight};
use sa_anim::manager::ANIM_ASSOC_GROUPS;
use sa_anim::manager::NUM_ANIM_ASSOC_DEFINITIONS;
use sa_core::game::STR_RB;
use sa_core::rdata;
use sa_input::pad::USE_MOUSE_3RD_PERSON;
use sa_world::views::Ped;
use sa_world::views::PedFlags;
orig! {
    // ---- virtual slots ----
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTask::MakeAbortable(CPed*, int32 priority, const CEvent*)` (vtable +0x18)
    fn v_make_abortable(t: GPtr<u8>, ped: GPtr<u8>, priority: i32, event: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
    /// `CEvent::GetEventType` (CEvent vtable +4)
    fn v_event_get_type(e: GPtr<u8>) -> i32 = thiscall vslot 0x4 => unported;
    /// `CEvent::GetSourceEntity` (CEvent vtable +0x28)
    fn v_event_get_source_entity(e: GPtr<u8>) -> u32 = thiscall vslot 0x28 => unported;

    // ---- this module's own functions (called through the original address) ----
    /// `CTaskSimpleDuck::Destructor` (0x692030)
    pub(crate) fn duck_dtor_orig(t: GPtr<u8>) = thiscall 0x692030 => unported;
    /// `CTaskSimpleDuck::SetMoveAnim(CPed*)` (0x6939F0, `ret 4`)
    fn duck_set_move_anim_orig(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x6939F0 => unported;

    // ---- other catalogued functions ----
    /// `CTaskSimpleDuck::AbortBecauseOfOtherDuck(CPed*)` (0x692340, `ret 4`)
    fn duck_abort_because_of_other_duck(t: GPtr<u8>, ped: GPtr<u8>) = thiscall 0x692340 => unported;
    /// `FUN_0061c7f0(CPed*, int8 command)` (0x61C7F0, `ret 8`; a `CTaskSimpleFight` method choosing the
    /// next combo move; reads only the low byte of `command`)
    fn fight_61c7f0(t: GPtr<u8>, ped: GPtr<u8>, command: u32) -> u8 = thiscall 0x61C7F0 => unported;
    /// `FUN_00624710(CPed*)` (0x624710, `ret 4`; returns an int16 in AX)
    fn fight_624710(t: GPtr<u8>, ped: GPtr<u8>) -> u32 = thiscall 0x624710 => unported;
    /// `FUN_00624a40(CPed*)` (0x624A40, `ret 4`; returns an int16 in AX)
    fn fight_624a40(t: GPtr<u8>, ped: GPtr<u8>) -> u32 = thiscall 0x624A40 => unported;
    /// `FUN_00623b10(CPed*, int32)` (0x623B10, `ret 8`)
    fn fight_623b10(t: GPtr<u8>, ped: GPtr<u8>, a: i32) = thiscall 0x623B10 => unported;
    /// CRT `_sscanf` (0x8220AD) with two outputs
    fn crt_sscanf2(s: GPtr<u8>, fmt: u32, a0: GPtr<u8>, a1: GPtr<u8>) -> i32 = cdecl 0x8220AD => unported;
    /// CRT `_sscanf` (0x8220AD) with three outputs
    fn crt_sscanf3(s: GPtr<u8>, fmt: u32, a0: GPtr<u8>, a1: GPtr<u8>, a2: GPtr<u8>) -> i32 = cdecl 0x8220AD => unported;
    /// CRT `_sscanf` (0x8220AD) with four outputs
    fn crt_sscanf4(s: GPtr<u8>, fmt: u32, a0: GPtr<u8>, a1: GPtr<u8>, a2: GPtr<u8>, a3: GPtr<u8>) -> i32 = cdecl 0x8220AD => unported;
    /// CRT `_sscanf` (0x8220AD) with nine outputs
    fn crt_sscanf9(s: GPtr<u8>, fmt: u32, a0: GPtr<u8>, a1: GPtr<u8>, a2: GPtr<u8>, a3: GPtr<u8>, a4: GPtr<u8>, a5: GPtr<u8>, a6: GPtr<u8>, a7: GPtr<u8>, a8: GPtr<u8>) -> i32 = cdecl 0x8220AD => unported;
    /// `FUN_005bd360(const char*)` (0x5BD360): hit level of a melee data token
    fn melee_hit_level_of(s: GPtr<u8>) -> u8 = cdecl 0x5BD360 => unported;
    /// `FUN_005bd3b0(int32)` (0x5BD3B0): sound id of a melee data number (int16 in AX)
    fn melee_sound_of(a: i32) -> u32 = cdecl 0x5BD3B0 => unported;
}

/// `x87 fld [a]; fcomp [0.0]` helper: true when the `test ah, mask` branch is taken.
fn cmp_zero(v: f32, mask: u8) -> bool {
    x(v).fcom(x(rdata::ZERO.get())).test_any(mask)
}

// ======================================================================================================
// CTaskSimpleDuck
// ======================================================================================================

/// `CTaskSimpleDuck::CTaskSimpleDuck(eDuckControlType, uint16 lengthOfDuck, int16 shotWhizzingCounter)`
/// (0x691FC0, `ret 0xC`; continues through the island 0x40A43C that writes the vtable). `CTaskSimple` base;
/// bytes +0x1A = +0x1B = 1, +0x18 = +0x19 = 0; vtable 0x870BC4; +0x1C = +0x20 = 0; +0x24 = control type;
/// +0x25 = 0xFF; +8 = `CTimer::m_snTimeInMilliseconds`; +0x10 = +0x14 = 0; word +0xC / +0xE = the two
/// 16-bit arguments.
#[hook(addr = 0x691FC0, conv = thiscall, name = "CTaskSimpleDuck::Constructor", expect = "56 8B F1 E8 C8 83 F8 FF")]
pub fn duck_ctor(this: GPtr<u8>, control: u32, length: u32, whizz: u32) -> GPtr<u8> {
    let task_simple_duck = TaskSimpleDuck::from(this);
    task_simple_ctor(this);
    task_simple_duck.need_to_set_duck_flag().write_raw(1);
    task_simple_duck.is_in_control().write(1);
    task_simple_duck.is_finished().write(0);
    task_simple_duck.is_aborting().write(0);
    task_simple_duck.vtable().write(0x870BC4);
    task_simple_duck.move_cmd().x().write(0.0);
    task_simple_duck.move_cmd().y().write(0.0);
    task_simple_duck.duck_control_type().write(control as u8);
    task_simple_duck.count_down_frames().write(-1);
    task_simple_duck.start_time().write(sa_core::timer::TIME_MS.get());
    task_simple_duck.duck_anim().clear();
    task_simple_duck.move_anim().clear();
    task_simple_duck.length_of_duck().write(length as u16);
    task_simple_duck.shot_whizzing_counter().write((whizz as u16) as i16);
    this
}

#[hook]
impl TaskSimpleDuck {
    /// `CTaskSimpleDuck::GetTaskType` (0x692020): `mov eax, 0x19F; ret` -> 415.
    #[hook(addr = 0x692020, conv = thiscall, name = "CTaskSimpleDuck::GetTaskType", expect = "B8 9F 01 00 00")]
    pub fn task_type(self) -> u32 {
        0x19F
    }
}

/// Shared tail of the two anim blocks of the duck destructor: when the association's blendAmount (+0x18)
/// is above 0 and its blendDelta (+0x1C) not below 0 (and, for the first one, flag bit 4 of +0x2E is
/// set) the blendDelta becomes -8.
fn duck_dtor_blend_out(a: GPtr<u8>, need_flag: bool) {
    if cmp_zero(rd::<f32>(a, 0x18), 0x41) || cmp_zero(rd::<f32>(a, 0x1C), 0x01) {
        return;
    }
    if need_flag && (rd::<u8>(a, 0x2E) >> 4) & 1 == 0 {
        return;
    }
    wr::<u32>(a, 0x1C, 0xC100_0000);
}

#[hook]
impl TaskSimpleDuck {
    /// `CTaskSimpleDuck::Destructor` (0x692030). vtable 0x870BC4; for the down/up anim (+0x10) then the move
    /// anim (+0x14): resets its finish callback to the default one and, while it is blending in (amount > 0,
    /// delta >= 0; for +0x10 only with flag bit 4 of +0x2E), sets its blendDelta to -8; then `~CTaskSimple`.
    #[hook(addr = 0x692030, conv = thiscall, name = "CTaskSimpleDuck::Destructor", expect = "6A FF 68 38 73 84 00")]
    pub fn destructor(self) {
        self.vtable().write(0x870BC4);
        if !self.duck_anim().get().ptr().is_null() {
            anim_set_finish_callback(self.duck_anim().get().ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
            duck_dtor_blend_out(self.duck_anim().get().ptr(), true);
        }
        if !self.move_anim().get().ptr().is_null() {
            anim_set_finish_callback(self.move_anim().get().ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
            duck_dtor_blend_out(self.move_anim().get().ptr(), false);
        }
        task_simple_dtor(self.ptr());
    }
}

/// `CTaskSimpleDuck` scalar deleting destructor (0x6939D0, catalogued as `CTaskSimple::~CTaskSimple`):
/// `CTaskSimpleDuck::Destructor` (0x692030), then `CTask::operator delete` when bit 0 of `flags` is set;
/// returns `this`.
#[hook(addr = 0x6939D0, conv = thiscall, name = "CTaskSimple::~CTaskSimple", expect = "56 8B F1 E8 58 E6 FF FF")]
pub fn duck_deleting_dtor(this: GPtr<u8>, flags: u32) -> GPtr<u8> {
    duck_dtor_orig(this);
    if flags & 1 != 0 {
        task_delete(this);
    }
    this
}

impl TaskSimpleDuck {
    /// Common exit of `MakeAbortable` when the task finishes: clears the ped's "ducking" flag (bit 26 of
    /// +0x46C), sets +0x1A and returns true.
    fn abort_done(self, ped: Ped) -> u8 {
        ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() & 0xFBFF_FFFF));
        self.need_to_set_duck_flag().write(true);
        1
    }
}

#[hook]
impl TaskSimpleDuck {
    /// `CTaskSimpleDuck::MakeAbortable(CPed*, int32 priority, const CEvent*)` (0x692100).
    /// Immediate (2): the down/up anim (+0x10) gets blendDelta -1000 when flag bit 4 of +0x2E is set, else a
    /// `BlendAnimation(clump, ped+0x4D4, 3, 1000)` is started (its result unused); its finish callback is reset
    /// and +0x10 cleared; the move anim (+0x14) gets blendDelta -1000, finish callback reset, cleared; done.
    /// Urgent (1) with a whizz counter (+0xE, int16) > -1 and an event of type 0x31 whose word +0xE is 0x137
    /// and which has a source entity: done. Otherwise: false when the move anim's id (+0x2C) is 0x39/0x3B;
    /// delta = -8 (urgent) / -4; a down anim that is blending in (amount > 0, delta >= 0) gets the delta when
    /// flag bit 4 is set and `BlendAnimation(clump, ped+0x4D4, 3, -delta)` with ped+0x538 = 1; urgent clears
    /// it (finish callback reset). A move anim that is blending in gets the delta and loses flag bit 0 of +0x2E
    /// when urgent or its id is 0x38/0x3A; urgent clears it. The use-gun task's anim is cleared
    /// (`GetTaskUseGun` twice). Urgent: +0x18 = 1, done; else +0x19 = 1, false.
    #[hook(addr = 0x692100, conv = thiscall, name = "CTaskSimpleDuck::MakeAbortable", expect = "55 8B 6C 24 0C")]
    pub fn make_abortable(self, ped: Ped, priority: i32, event: GPtr<u8>) -> u8 {
        if priority == 2 {
            let a = self.duck_anim().get().ptr();
            if !a.is_null() {
                if AnimBlendAssociation::from(a).flags().byte_intersects(AnimFlags::IS_PARTIAL) {
                    AnimBlendAssociation::from(a).blend_delta().write(-1000.0);
                } else {
                    anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), ped.anim_group().read(), 3, f32::from_bits(0x447A_0000));
                }
                anim_set_finish_callback(self.duck_anim().get().ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                self.duck_anim().write(None);
            }
            let m = self.move_anim().get().ptr();
            if !m.is_null() {
                AnimBlendAssociation::from(m).blend_delta().write(-1000.0);
                anim_set_finish_callback(self.move_anim().get().ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                self.move_anim().write(None);
            }
            return self.abort_done(ped);
        }
        if priority == 1
            && self.shot_whizzing_counter().read() > -1
            && !event.is_null()
            && v_event_get_type(event) == 0x31
            && rd::<u16>(event, 0xE) == 0x137
            && v_event_get_source_entity(event) != 0
        {
            return self.abort_done(ped);
        }
        let m = self.move_anim().get().ptr();
        if !m.is_null() {
            let id = AnimBlendAssociation::from(m).anim_id().read() as u16;
            if id == 0x39 || id == 0x3B {
                return 0;
            }
        }
        let delta: u32 = if priority == 1 { 0xC100_0000 } else { 0xC080_0000 };
        let a = self.duck_anim().get().ptr();
        if !a.is_null() {
            if !cmp_zero(AnimBlendAssociation::from(a).blend_amount().read(), 0x41) && !cmp_zero(AnimBlendAssociation::from(a).blend_delta().read(), 0x01) {
                if AnimBlendAssociation::from(a).flags().byte_intersects(AnimFlags::IS_PARTIAL) {
                    AnimBlendAssociation::from(a).blend_delta().bits().write(delta);
                }
                // fld delta; fchs; fstp: an exact sign flip.
                let neg = f32_of(x(f32::from_bits(delta)).fchs()).to_bits();
                anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), ped.anim_group().read(), 3, f32::from_bits(neg));
                ped.swimming_move_state().write(1);
            }
            if priority == 1 {
                anim_set_finish_callback(self.duck_anim().get().ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                self.duck_anim().write(None);
            }
        }
        let m = self.move_anim().get().ptr();
        if !m.is_null() {
            if !cmp_zero(AnimBlendAssociation::from(m).blend_amount().read(), 0x41) && !cmp_zero(AnimBlendAssociation::from(m).blend_delta().read(), 0x01) {
                let id = AnimBlendAssociation::from(m).anim_id().read() as u16;
                if priority == 1 || id == 0x38 || id == 0x3A {
                    AnimBlendAssociation::from(m).blend_delta().bits().write(delta);
                    let m2 = self.move_anim().get();
                    m2.flags().byte_remove(AnimFlags::IS_PLAYING);
                }
            }
            if priority == 1 {
                anim_set_finish_callback(self.move_anim().get().ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                self.move_anim().write(None);
            }
        }
        if !ped_intelligence_get_task_use_gun(ped.intelligence().read()).is_null() {
            let t = ped_intelligence_get_task_use_gun(ped.intelligence().read());
            use_gun_clear_anim(t, ped.ptr());
        }
        if priority == 1 {
            self.is_finished().write(1);
            return self.abort_done(ped);
        }
        self.is_aborting().write(1);
        0
    }

    /// `CTaskSimpleDuck::ControlDuckMove(float moveX, float moveY)` (0x6923F0, `ret 8`; the floats are passed
    /// as their bits). Sets +0x1B; nothing more while the move direction (+0x1C) is +-1. Otherwise moves the
    /// move speed (+0x20) towards `moveY` by at most `timeStep * [0x858CA8]` (`diff > step`: += step;
    /// `diff < -step`: -= step; else = moveY). When `|moveY| < [0x858B1C]` and `|moveX| > [0x858C20]`, +0x20 = 0
    /// and +0x1C = 1 (moveX > 0) or -1. Returns true.
    #[hook(addr = 0x6923F0, conv = thiscall, name = "CTaskSimpleDuck::ControlDuckMove", expect = "8B 41 1C 3D 00 00 80 3F")]
    pub fn control_duck_move(self, move_x: u32, move_y: u32) -> u8 {
        let dir = self.move_cmd().x().bits().read();
        self.is_in_control().write(1);
        if dir == 0x3F80_0000 || dir == 0xBF80_0000 {
            return 1;
        }
        let mx = f32::from_bits(move_x);
        let my = f32::from_bits(move_y);
        let step = x(sa_core::timer::TIME_STEP.get()).fmul_m(rdata::SEVEN_HUNDREDTHS.get());
        let diff = x(my).fsub_m(self.move_cmd().y().read());
        if !diff.fcom(step).test_any(0x41) {
            self.move_cmd().y().write(f32_of(step.fadd_m(self.move_cmd().y().read())));
        } else if !diff.fcom(step.fchs()).test_parity(0x05) {
            self.move_cmd().y().write(f32_of(x(self.move_cmd().y().read()).fsub(step)));
        } else {
            self.move_cmd().y().bits().write(move_y);
        }
        // fld; fabs: the absolute value of a loaded f32 is exact.
        if x(my.abs()).fcom(x(rdata::ONE_TENTH.get())).test_parity(0x05) {
            return 1;
        }
        if x(mx.abs()).fcom(x(rdata::NINE_TENTHS.get())).test_any(0x41) {
            return 1;
        }
        self.move_cmd().y().write(0.0);
        if !cmp_zero(mx, 0x41) {
            self.move_cmd().x().write(1.0);
        } else {
            self.move_cmd().x().write(-1.0);
        }
        1
    }
}

/// `CTaskSimpleDuck::DeleteDuckAnimCB(CAnimBlendAssociation*, void* task)` (0x692550, cdecl). Nothing
/// without an association or a task. By the anim id (+0x2C): 0x37 / 0x8D (down): +0x10 = 0 and
/// +0x18 = 1 when the move anim (+0x14) is null or +0x19 is clear; 0x39 / 0x3B: +0x1C = 0, then as
/// 0x38 / 0x3A: +0x14 = 0 and +0x18 = 1 when +0x19 is set.
#[hook(addr = 0x692550, conv = cdecl, name = "CTaskSimpleDuck::DeleteDuckAnimCB", expect = "8B 44 24 08 33 D2")]
pub fn duck_delete_duck_anim_cb(assoc: GPtr<u8>, data: GPtr<u8>) {
    let anim_blend_association = AnimBlendAssociation::from(assoc);
    if data.is_null() || assoc.is_null() {
        return;
    }
    // Jump table 0x6925A0 indexed through the byte table 0x6925B0 (id - 0x37, 0..=0x56).
    match i32::from(anim_blend_association.anim_id().read()).wrapping_sub(0x37) {
        0 | 0x56 => {
            let move_null = rd::<u32>(data, 0x14) == 0;
            wr::<u32>(data, 0x10, 0);
            if move_null || rd::<u8>(data, 0x19) == 0 {
                wr::<u8>(data, 0x18, 1);
            }
        }
        1 | 3 => {
            wr::<u32>(data, 0x14, 0);
            if rd::<u8>(data, 0x19) != 0 {
                wr::<u8>(data, 0x18, 1);
            }
        }
        2 | 4 => {
            wr::<u32>(data, 0x1C, 0);
            wr::<u32>(data, 0x14, 0);
            if rd::<u8>(data, 0x19) != 0 {
                wr::<u8>(data, 0x18, 1);
            }
        }
        _ => {}
    }
}

/// `CTaskSimpleDuck::CanPedDuck(CPed*)` (0x692610, static). False for a player whose state (+0x534) is
/// >= 6. Otherwise reads the current weapon's info (`GetWeaponInfo(type, GetWeaponSkill())`, the weapon
/// type read before the skill call): true for fire type (+0) 0 (melee) or 5, weapon type 0x29, or flag
/// bit 13 of +0x18; else false.
#[hook(addr = 0x692610, conv = cdecl, name = "CTaskSimpleDuck::CanPedDuck", expect = "56 8B 74 24 08")]
pub fn duck_can_ped_duck(ped: Ped) -> u8 {
    if ped_is_player(ped.ptr()) != 0 && ped.move_state().read() >= 6 {
        return 0;
    }
    let slot = |p: GPtr<u8>| (i32::from(rd::<i8>(p, 0x718)) * 0x1C) as isize;
    let ty = rd::<u32>(ped.ptr(), 0x5A0 + slot(ped.ptr()));
    let skill = ped_get_weapon_skill(ped.ptr()) as u32;
    let info = weapon_info_get(ty as i32, (skill as i32) as u8);
    let fire = rd::<u32>(info, 0);
    if fire == 0
        || fire == 5
        || rd::<u32>(ped.ptr(), 0x5A0 + slot(ped.ptr())) == 0x29
        || (rd::<u32>(info, 0x18) >> 13) & 1 != 0
    {
        return 1;
    }
    0
}

#[hook]
impl TaskSimpleDuck {
    /// `CTaskSimpleDuck::SetMoveAnim(CPed*)` (0x6939F0, `ret 4`).
    /// Turning (+0x1C != 0, NaN included): a move anim (+0x14) other than 0x38/0x3A keeps playing (return);
    /// a 0x38/0x3A one gets the default finish callback; then blends anim 0x3B (+0x1C > 0) or 0x39 (group 0,
    /// delta 8) into +0x14 with `DeleteDuckAnimCB` as its *finish* callback.
    /// Not turning: speed (+0x20) > 0: unless a move anim other than 0x38 plays, (default finish callback on a
    /// 0x38 one and) blend 0x3A into +0x14 with `DeleteDuckAnimCB` as delete callback; speed < 0: the same with
    /// 0x3A / 0x38. Then the move anim's speed (+0x24) = min(|speed| as above, [0x870A90]).
    /// Speed 0 (or NaN): a 0x38/0x3A move anim loses flag bit 0 of +0x2E and gets blendDelta -4.
    #[hook(addr = 0x6939F0, conv = thiscall, name = "CTaskSimpleDuck::SetMoveAnim", expect = "56 8B F1 D9 46 1C")]
    pub fn set_move_anim(self, ped: Ped) {
        // fcomp; test ah, 0x44; jnp: taken only for Equal.
        if x(self.move_cmd().x().read())
            .fcom(x(rdata::ZERO.get()))
            .test_parity(0x44)
        {
            let m = self.move_anim().get().ptr();
            if !m.is_null() {
                let id = AnimBlendAssociation::from(m).anim_id().read() as u16;
                if id != 0x38 && id != 0x3A {
                    return;
                }
                anim_set_finish_callback(m, DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
            }
            let anim = if cmp_zero(self.move_cmd().x().read(), 0x41) {
                0x39
            } else {
                0x3B
            };
            let r = anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0, anim, f32::from_bits(0x4100_0000));
            self.move_anim().write(r.into());
            anim_set_finish_callback(r, DELETE_DUCK_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
            return;
        }
        let speed = if !cmp_zero(self.move_cmd().y().read(), 0x41) {
            let m = self.move_anim().get().ptr();
            let blend = if m.is_null() {
                true
            } else if AnimBlendAssociation::from(m).anim_id().read() as u16 != 0x38 {
                false
            } else {
                anim_set_finish_callback(m, DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                true
            };
            if blend {
                let r = anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0, 0x3A, f32::from_bits(0x4100_0000));
                self.move_anim().write(r.into());
                anim_set_delete_callback(r, DELETE_DUCK_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
            }
            x(self.move_cmd().y().read())
        } else if !x(self.move_cmd().y().read())
            .fcom(x(rdata::ZERO.get()))
            .test_parity(0x05)
        {
            let m = self.move_anim().get().ptr();
            let blend = if m.is_null() {
                true
            } else if AnimBlendAssociation::from(m).anim_id().read() as u16 != 0x3A {
                false
            } else {
                anim_set_finish_callback(m, DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                true
            };
            if blend {
                let r = anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0, 0x38, f32::from_bits(0x4100_0000));
                self.move_anim().write(r.into());
                anim_set_delete_callback(r, DELETE_DUCK_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
            }
            x(self.move_cmd().y().read()).fchs()
        } else {
            let m = self.move_anim().get().ptr();
            if !m.is_null() {
                let id = AnimBlendAssociation::from(m).anim_id().read() as u16;
                if id == 0x38 || id == 0x3A {
                    AnimBlendAssociation::from(m).flags().byte_remove(AnimFlags::IS_PLAYING);
                    self.move_anim().get().blend_delta().write(-4.0);
                }
            }
            return;
        };
        // fld [0x870A90]; fcomp st(1); test ah, 0x41; jne keep: the limit replaces the speed when greater.
        let lim = x(g::<f32>(0x870A90).read());
        let v = if !lim.fcom(speed).test_any(0x41) {
            x(g::<f32>(0x870A90).read())
        } else {
            speed
        };
        self.move_anim().get().speed().write(f32_of(v));
    }

    /// `CTaskSimpleDuck::ProcessPed(CPed*)` (0x694390). See the inline comments; returns true when the task
    /// finished.
    #[hook(addr = 0x694390, conv = thiscall, name = "CTaskSimpleDuck::ProcessPed", expect = "53 55 56 8B F1")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        // Finished (+0x18) or health (+0x540) below [0x858624] (jnp after `test ah, 5`: Less only).
        if self.is_finished().read() as u8 != 0
            || !x(ped.health().read())
                .fcom(x(rdata::ONE.get()))
                .test_parity(0x05)
        {
            if self.is_aborting().read() as u8 == 0 {
                v_make_abortable(self.ptr(), ped.ptr(), 1, GPtr::NULL);
            }
            if !self.need_to_set_duck_flag().read() {
                ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() & 0xFBFF_FFFF));
            }
            return 1;
        }
        if self.need_to_set_duck_flag().read() {
            // First run: resolve a primary and a secondary duck task.
            let mut primary = task_manager_get_simplest_active_task(ped.intelligence().read().byte_add(4));
            if !primary.is_null() && v_get_task_type(primary) != 0x19F {
                primary = GPtr::NULL;
            }
            let mut secondary = GPtr::<u8>::from(TaskManager::from(ped.intelligence().read().byte_add(4)).get_task_secondary(1));
            if !secondary.is_null() && v_get_task_type(secondary) != 0x19F {
                secondary = GPtr::NULL;
            }
            if secondary == self.ptr() && !primary.is_null() {
                duck_abort_because_of_other_duck(primary, ped.ptr());
            } else if primary == self.ptr() && !secondary.is_null() {
                v_make_abortable(self.ptr(), ped.ptr(), 1, GPtr::NULL);
                return 0;
            }
            if !ped_intelligence_get_task_use_gun(ped.intelligence().read()).is_null() {
                let t = ped_intelligence_get_task_use_gun(ped.intelligence().read());
                use_gun_clear_anim(t, ped.ptr());
            }
            ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() | 0x0400_0000));
            self.need_to_set_duck_flag().write(false);
        } else if ped.ped_flags().read().bits() & 0x0400_0000 == 0 {
            self.is_finished().write(1);
        }
        if self.is_aborting().read() as u8 != 0 {
            return 0;
        }
        if self.is_in_control().read() as u8 == 0 {
            // No control this frame: count down +0x25; when it was 0, ask to abort (urgent).
            let c = self.count_down_frames().read() as u8;
            self.count_down_frames().write((c.wrapping_sub(1)) as i8);
            if c == 0 && v_make_abortable(self.ptr(), ped.ptr(), 1, GPtr::NULL) != 0 {
                ped.ped_flags().write(PedFlags::from_bits_retain(ped.ped_flags().read().bits() & 0xFBFF_FFFF));
                return 1;
            }
            return 0;
        }
        let len = self.length_of_duck().read();
        self.count_down_frames().write(4);
        if len != 0 && sa_core::timer::TIME_MS.get() > u32::from(len).wrapping_add(self.start_time().read()) {
            v_make_abortable(self.ptr(), ped.ptr(), 0, GPtr::NULL);
        }
        if self.shot_whizzing_counter().read() > 0 {
            let v = x(sa_core::timer::TIME_STEP.get())
                .fmul_m(rdata::ONE_FIFTIETH.get())
                .fmul_m(rdata::THOUSAND.get());
            let n = ftol32(v) as u16;
            self.shot_whizzing_counter().write((self.length_of_duck().read().wrapping_sub(n)) as i16);
        }
        let a = self.duck_anim().get().ptr();
        if a.is_null() {
            let w = clump_get_association_id(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0xA);
            if !w.is_null() {
                wr::<u32>(w, 0x1C, 0xC000_0000);
            }
            let (anim, other) = if self.duck_control_type().read() != 0 {
                (0x37, 0x8D)
            } else {
                (0x8D, 0x37)
            };
            let r = anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0, anim, f32::from_bits(0x4080_0000));
            self.duck_anim().write(r.into());
            anim_set_delete_callback(r, DELETE_DUCK_ANIM_CB, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
            let o = clump_get_association_id(GPtr::from_addr(ped.rw_object().bits().read() as usize), other);
            if !o.is_null() && !cmp_zero(rd::<f32>(o, 0x18), 0x41) && !cmp_zero(rd::<f32>(o, 0x1C), 0x01) {
                if (rd::<u8>(o, 0x2E) >> 4) & 1 != 0 {
                    wr::<u32>(o, 0x1C, 0xC080_0000);
                } else {
                    anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), 0, 3, f32::from_bits(0x4080_0000));
                }
            }
        } else if !x(AnimBlendAssociation::from(a).blend_amount().read())
            .fcom(x(g::<f32>(0x862CD0).read()))
            .test_any(0x41)
        {
            let ct = self.duck_control_type().read();
            if ct == 2 || ct == 4 {
                duck_set_move_anim_orig(self.ptr(), ped.ptr());
            }
        }
        if self.duck_control_type().read() == 2 {
            self.is_in_control().write(0);
        }
        0
    }
}

// ======================================================================================================
// CTaskSimpleFight
// ======================================================================================================

#[hook]
impl TaskSimpleFight {
    /// `CTaskSimpleFight::CTaskSimpleFight(CEntity* target, int32 command, uint32 idleTime)` (0x61C470,
    /// `ret 0xC`). `CTaskSimple` base; +0x24 = +0x25 = 0xFF; vtable 0x86D684; bytes +8 = 0, +9 = 1, +0xA = 0;
    /// +0xC = 0x21 (no anim group); word +0x12 = 0; +0x14 = +0x15 = 0; +0x18 = target; +0x1C = +0x20 = 0;
    /// +0x26 = command (low byte); +0x27 = 0; registers the target reference; word +0x10 = min(idleTime, 60000).
    #[hook(addr = 0x61C470, conv = thiscall, name = "CTaskSimpleFight::CTaskSimpleFight", expect = "6A FF 68 18 F3 83 00")]
    pub fn constructor(self, target: GPtr<u8>, command: u32, idle_time: u32) -> GPtr<u8> {
        task_simple_ctor(self.ptr());
        self.combo_set().write(-1);
        self.current_move().write(-1);
        self.vtable().write(0x86D684);
        self.is_finished().write(false);
        self.is_in_control().write(true);
        self.anims_referenced().write(false);
        self.required_anim_group().write(0x21);
        self.idle_counter().write(0);
        self.continue_strike().write(0);
        self.chain_counter().write(0);
        self.target_entity().write(target.into());
        self.anim().write(None);
        self.idle_anim().write(None);
        self.next_command().write(command as u8);
        self.last_command().write(0);
        if !target.is_null() {
            entity_register_reference(target.into(), self.target_entity().ptr());
        }
        self.idle_period().write(idle_time.min(0xEA60) as u16);
        self.ptr()
    }

    /// `CTaskSimpleFight::GetTaskType` (0x61C520): `mov eax, 0x3F8; ret` -> 1016.
    #[hook(addr = 0x61C520, conv = thiscall, name = "CTaskSimpleFight::GetTaskType", expect = "B8 F8 03 00 00")]
    pub fn task_type(self) -> u32 {
        0x3F8
    }
}

/// `CTaskSimpleFight::~CTaskSimpleFight` (0x61C530). vtable 0x86D684; cleans up the target reference
/// (+0x18); resets the delete callbacks of the anims at +0x1C and +0x20 to the default one; when an anim
/// block reference is held (+0xA) for a group (+0xC) other than 0x21, releases it
/// (`RemoveAnimBlockRef((group[+0xC].block - ms_aAnimBlocks) >> 5)`, groups at [0xB4EA34], 0x14 bytes each)
/// and clears +0xA; then `~CTaskSimple`.
#[hook(addr = 0x61C530, conv = thiscall, name = "CTaskSimpleFight::~CTaskSimpleFight", expect = "6A FF 68 38 F3 83 00")]
pub fn fight_dtor(this: GPtr<u8>) {
    let task_simple_fight = TaskSimpleFight::from(this);
    task_simple_fight.vtable().write(0x86D684);
    let t = GPtr::<u8>::from(task_simple_fight.target_entity().read());
    if !t.is_null() {
        entity_clean_up_old_reference(t.into(), this.byte_add(0x18));
    }
    if !GPtr::<u8>::from(task_simple_fight.anim().read()).is_null() {
        anim_set_delete_callback(GPtr::<u8>::from(task_simple_fight.anim().read()), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
    }
    if !GPtr::<u8>::from(task_simple_fight.idle_anim().read()).is_null() {
        anim_set_delete_callback(GPtr::<u8>::from(task_simple_fight.idle_anim().read()), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
    }
    if task_simple_fight.anims_referenced().read_raw() != 0 {
        let grp = task_simple_fight.required_anim_group().read();
        if grp != 0x21 {
            let groups = ANIM_ASSOC_GROUPS.get();
            let block = rd::<u32>(groups, grp.wrapping_mul(0x14) as i32 as isize);
            anim_remove_block_ref(((block.wrapping_sub(0xB5D4A0) as i32) >> 5) as u32);
            task_simple_fight.anims_referenced().write_raw(0);
        }
    }
    task_simple_dtor(this);
}

/// `CTaskSimpleFight::~CTaskSimpleFight` (0x6239D0): scalar deleting destructor: the destructor (0x61C530),
/// then `CTask::operator delete` when bit 0 of `flags` is set; returns `this`.
#[hook(addr = 0x6239D0, conv = thiscall, name = "CTaskSimpleFight::~CTaskSimpleFight", expect = "56 8B F1 E8 58 8B FF FF")]
pub fn fight_deleting_dtor(this: GPtr<u8>, flags: u32) -> GPtr<u8> {
    fight_dtor_orig(this);
    if flags & 1 != 0 {
        task_delete(this);
    }
    this
}

#[hook]
impl TaskSimpleFight {
    /// `CTaskSimpleFight::ControlFight(CEntity* target, int8 command)` (0x61C5E0, `ret 8`). Sets +9; a new
    /// target replaces +0x18 (old reference cleaned up, new one registered when non-null); the command
    /// (+0x26) is raised to `command` (signed byte compare). Returns true.
    #[hook(addr = 0x61C5E0, conv = thiscall, name = "CTaskSimpleFight::ControlFight", expect = "53 8B 5C 24 08")]
    pub fn control_fight(self, target: GPtr<u8>, command: u32) -> u8 {
        let old = self.target_entity().get().ptr();
        self.is_in_control().write(true);
        if target != old {
            if !old.is_null() {
                entity_clean_up_old_reference(old.into(), self.target_entity().ptr());
            }
            self.target_entity().write(target.into());
            if !target.is_null() {
                entity_register_reference(target.into(), self.target_entity().ptr());
            }
        }
        let c = command as u8 as i8;
        if c > self.next_command().read() as i8 {
            self.next_command().write(c as u8);
        }
        1
    }
}

/// The melee info of a (signed byte) combo id.
fn melee_info(combo: u8) -> GPtr<u8> {
    melee_combos().at(i32::from(combo as i8).wrapping_sub(4) as usize).ptr()
}

/// The address of the melee combo table, which `LoadMeleeData` fills by offset.
fn melee_table() -> u32 {
    melee_combos().ptr().addr() as u32
}

/// The ped's current weapon type (`m_aWeapons[m_nActiveWeaponSlot].m_eWeaponType`).
fn ped_weapon_type(ped: Ped) -> u32 {
    rd::<u32>(ped.ptr(), 0x5A0 + (i32::from(ped.active_weapon_slot().read()) * 0x1C) as isize)
}

#[hook]
impl TaskSimpleFight {
    /// `CTaskSimpleFight::ProcessPed(CPed*)` (0x629920). Returns true only from the "finished" branch (+8).
    #[hook(addr = 0x629920, conv = thiscall, name = "CTaskSimpleFight::ProcessPed", expect = "83 EC 18 55 56")]
    pub fn process_ped(self, ped: Ped) -> u8 {
        // ---- finished: blend the idle anim (+0x20) out, back to the ped's move anims ----
        if self.is_finished().read() {
            if !self.idle_anim().get().ptr().is_null() {
                anim_set_delete_callback(self.idle_anim().get().ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                let a = self.idle_anim().get();
                if !cmp_zero(a.blend_amount().read(), 0x41) && !cmp_zero(a.blend_delta().read(), 0x01) {
                    anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), ped.anim_group().read(), 3, f32::from_bits(0x4100_0000));
                }
                self.idle_anim().write(None);
            }
            return 1;
        }
        // ---- idle timer (+0x12, ms) ----
        if self.combo_set().read() as u8 != 0 && self.is_in_control().read() {
            self.idle_counter().write(0);
        } else {
            let v = x(sa_core::timer::TIME_STEP.get())
                .fmul_m(rdata::ONE_FIFTIETH.get())
                .fmul_m(rdata::THOUSAND.get());
            let n = ftol32(v) as u16;
            self.idle_counter().write(self.idle_counter().read().wrapping_add(n));
        }
        // Not controlled this frame: nothing to do without a command (signed < 1), or while the anim with id
        // 0x2F plays as the attack anim. These exits leave +9 untouched.
        if !self.is_in_control().read() {
            if (self.next_command().read() as i8) < 1 {
                return 0;
            }
            let a = self.anim().get().ptr();
            if !a.is_null() && AnimBlendAssociation::from(a).anim_id().read() as u16 == 0x2F {
                return 0;
            }
        }
        // ---- no idle anim: finish on an end command, else start the fight idle of the combo set ----
        if !self.idle_anim().is_some() {
            let c = self.last_command().read();
            if c == 1 || c == 0xF || c == 0x10 || c == 0x11 {
                self.is_finished().write(true);
            } else if !self.anim().is_some() && (ped.move_state().read() <= 4 || ped_is_player(ped.ptr()) == 0) {
                self.start_idle(ped);
            }
        }
        // 0x629B9B: keep the combo set's anim block referenced.
        if self.required_anim_group().read() != 0x21 && !self.anims_referenced().read() {
            fight_61c7f0(self.ptr(), ped.ptr(), 0xFFFF_FFFF);
        }
        if !self.anim().is_some() {
            // ---- no attack anim: maybe start one ----
            if ped_is_player(ped.ptr()) != 0
                && self.idle_counter().read() > self.idle_period().read()
                && self.next_command().read() == 0
                && (self.combo_set().read() as u8) == 0
            {
                self.next_command().write(1);
            }
            let c = self.next_command().read();
            if (c != 0 || self.combo_set().read() as u8 != 0) && self.last_command().read() != 0x10 {
                // The original pushes EAX with AL = +0x26 (upper bytes left over from `CPed::IsPlayer`); the
                // callee reads only the low byte.
                let r = fight_61c7f0(self.ptr(), ped.ptr(), u32::from(c));
                self.combo_set().write(r as i8);
                if ped_is_player(ped.ptr()) != 0 {
                    let c = self.next_command().read() as i8;
                    if (3..=6).contains(&c) {
                        fight_61c9b0(self.ptr(), ped.ptr());
                    } else {
                        let v = i32::from(fight_624710(self.ptr(), ped.ptr()) as u16 as i16);
                        fight_623b10(self.ptr(), ped.ptr(), v);
                    }
                } else {
                    let v = i32::from(fight_624a40(self.ptr(), ped.ptr()) as u16 as i16);
                    fight_623b10(self.ptr(), ped.ptr(), v);
                }
            }
        } else {
            self.attack(ped.ptr());
        }
        // ---- 0x629FF7: face the target, else the camera front while a player aims ----
        let t = self.target_entity().get().ptr();
        if !t.is_null() {
            let pm = ped.matrix().get().ptr();
            let pp = if pm.is_null() {
                ped.placement().ptr()
            } else {
                pm.byte_add(0x30)
            };
            let tm = GPtr::<u8>::from(Entity::from(t).matrix().read());
            let tp = if tm.is_null() {
                t.byte_add(4)
            } else {
                tm.byte_add(0x30)
            };
            let dx = x(rd::<f32>(tp, 0)).fsub_m(rd::<f32>(pp, 0));
            let dy = x(rd::<f32>(tp, 4)).fsub_m(rd::<f32>(pp, 4));
            // fxch; fchs; fxch; fpatan: atan2(-dx, dy).
            ped.aiming_rotation().write(f32_of(dx.fchs().fpatan(dy)));
        } else if ped_is_player(ped.ptr()) != 0
            && USE_MOUSE_3RD_PERSON.get() != 0
            && pad_get_target(player_get_pad_from_player(ped.ptr())) != 0
        {
            let cx = g::<f32>(0xB6F32C).read();
            let cy = g::<f32>(0xB6F330).read();
            ped.aiming_rotation().write(f32_of(x(cx).fchs().fpatan(x(cy))));
        }
        self.is_in_control().write(false);
        0
    }
}

impl TaskSimpleFight {
    /// 0x629A3C..0x629B9B of `CTaskSimpleFight::ProcessPed`: picks the combo set of the current weapon
    /// (`GetWeaponInfo(type, 1)` +0x6E; 4 = the ped's own fighting style +0x72D), references or requests its
    /// anim block (falling back to combo 4 while it streams, and clamping a pending command 0xB..0xE to 0xB),
    /// then blends the idle anim 0xDF of that set (delta 4, delete callback 0x61DAE0), sets move state 1 and
    /// +0x538 = 1; +0x24 (written with the combo first) and +0x27 end as 0.
    fn start_idle(self, ped: Ped) {
        let info = weapon_info_get(ped_weapon_type(ped) as i32, 1);
        let mut set = rd::<u8>(info, 0x6E);
        if set == 4 {
            set = ped.fighting_style().read();
        }
        let m = melee_info(set);
        let combo = if rd::<u8>(m, 0x85) & 4 == 0 {
            4
        } else if rd::<u32>(m, 0) == 0x21 {
            set
        } else {
            let load = if rd::<u32>(m, 0) != self.required_anim_group().read() {
                if self.anims_referenced().read() {
                    let grp = self.required_anim_group().read();
                    let block = assoc_group(grp as i32).anim_block().get();
                    anim_remove_block_ref(block.index() as u32);
                    self.anims_referenced().write(false);
                }
                self.required_anim_group().write(rd::<u32>(m, 0));
                true
            } else {
                !self.anims_referenced().read()
            };
            if !load {
                set
            } else {
                let grp = self.required_anim_group().read();
                let block = assoc_group(grp as i32).anim_block().read();
                let block = block.unwrap_or_else(|| anim_get_animation_block(anim_get_anim_block_name(grp)).into());
                let idx = block.index();
                if block.is_loaded().read_raw() != 0 {
                    anim_add_block_ref(idx);
                    self.anims_referenced().write(true);
                    set
                } else {
                    streaming_request_model(idx.wrapping_add(0x63E7), 8);
                    let c = self.next_command().read() as i8;
                    if (0xB..=0xE).contains(&c) {
                        self.next_command().write(0xB);
                    }
                    4
                }
            }
        };
        let m = melee_info(combo);
        self.combo_set().write(combo as i8);
        let r = anim_blend_animation(GPtr::from_addr(ped.rw_object().bits().read() as usize), rd::<u32>(m, 0), 0xDF, f32::from_bits(0x4080_0000));
        self.idle_anim().write(r.into());
        anim_set_delete_callback(r, 0x61DAE0, GPtr::<u8>::addr(GPtr::from_addr((self.ptr().addr() as u32) as usize)) as u32);
        ped_set_move_state(ped.ptr(), 1);
        ped.swimming_move_state().write(1);
        self.combo_set().write(0);
        self.last_command().write(0);
    }

    /// 0x629C4E..0x629FF7 of `CTaskSimpleFight::ProcessPed`: an attack anim (+0x1C) is playing.
    fn attack(self, ped: GPtr<u8>) {
        let m = melee_info(self.combo_set().read() as u8);
        if ped_weapon_type(ped.into()) == 9 {
            ped_weapon_audio_add_audio_event(ped.byte_add(0x394), 0x9A);
        }
        if self.combo_set().read() < 4 {
            // Generic (non-combo) moves.
            let st = self.last_command().read();
            if st == 8 || st == 0xA {
                let a = self.anim().get();
                let ratio = x(a.current_time().read()).fdiv_m(rd::<f32>(GPtr::<u8>::from(a.hierarchy().read()), 0x10));
                if !ratio.fcom(x(g::<f32>(0x8D2E94).read())).test_any(0x41)
                    && !x(a.blend_delta().read())
                        .fcom(x(rdata::MINUS_FOUR.get()))
                        .test_any(0x41)
                {
                    a.blend_delta().write(-4.0);
                    return;
                }
            }
            if st == 3 {
                if self.next_command().read() == 3 {
                    self.next_command().write(0);
                } else {
                    let a = self.anim().get();
                    if !x(a.blend_delta().read())
                        .fcom(x(rdata::MINUS_FOUR.get()))
                        .test_any(0x41)
                    {
                        a.blend_delta().write(-4.0);
                    }
                }
            }
            return;
        }
        if self.last_command().read() == 2 {
            if self.next_command().read() == 2 {
                let a = self.anim().get();
                if a.flags().byte_intersects(AnimFlags::IS_PLAYING) {
                    // Loops the anim back to +0x48 when it crosses +0x48 or +0x4C this frame
                    // (time < lim && time + delta >= lim).
                    let cross = |lim: f32| {
                        !x(a.current_time().read()).fcom(x(lim)).test_parity(0x05)
                            && !x(a.time_step().read())
                                .fadd_m(a.current_time().read())
                                .fcom(x(lim))
                                .test_any(0x01)
                    };
                    if cross(rd::<f32>(m, 0x48)) || cross(rd::<f32>(m, 0x4C)) {
                        a.flags().byte_remove(AnimFlags::IS_PLAYING);
                        anim_set_current_time(self.anim().get().ptr(), f32::from_bits(rd::<u32>(m, 0x48)));
                    }
                }
            } else {
                let a = self.anim().get();
                if !a.flags().byte_intersects(AnimFlags::IS_PLAYING)
                    && !cmp_zero(a.blend_amount().read(), 0x41)
                    && !cmp_zero(a.blend_delta().read(), 0x01)
                {
                    a.blend_delta().write(-4.0);
                }
                if self.next_command().read() as i8 >= 0xB {
                    anim_set_delete_callback(self.anim().get().ptr(), DEFAULT_ANIM_CB, GPtr::<u8>::addr(GPtr::NULL) as u32);
                    self.anim().write(None);
                }
            }
            if self.next_command().read() == 2 {
                self.next_command().write(0);
            }
            return;
        }
        let a = self.anim().get().ptr();
        if x(AnimBlendAssociation::from(a).blend_amount().read())
            .fcom(x(rdata::NINE_TENTHS.get()))
            .test_any(0x41)
            || cmp_zero(AnimBlendAssociation::from(a).blend_delta().read(), 0x01)
        {
            return;
        }
        let i = isize::from(self.current_move().read());
        let hit_time = rd::<f32>(m, 8 + i * 4);
        // The strike frame: current time (+0x20) past the strike time, previous time (+0x20 - +0x28) before it.
        if !x(AnimBlendAssociation::from(a).current_time().read()).fcom(x(hit_time)).test_any(0x41)
            && !x(AnimBlendAssociation::from(a).time_step().read())
                .fsubr_m(AnimBlendAssociation::from(a).current_time().read())
                .fcom(x(hit_time))
                .test_parity(0x05)
        {
            let audio = ped.byte_add(0x138);
            ped_audio_add_audio_event(audio, 0x3C, f32::from_bits(0), f32::from_bits(0x3F80_0000), GPtr::NULL, 0, rd::<u32>(m, 0x5C + i * 4), 0);
            if self.combo_set().read() as u8 == 5 {
                let j = self.current_move().read();
                if (0..=2).contains(&j) {
                    let j = isize::from(j);
                    let p = g::<u32>((0x8D2E3C + j * 4) as usize).read();
                    ped_audio_add_audio_event(audio, 0x3C, f32::from_bits(0), f32::from_bits(0x3F80_0000), GPtr::NULL, 0, rd::<u32>(m, 0x5C + j * 4), p);
                }
            }
            let c = self.next_command().read() as i8;
            if (0xB..=0xE).contains(&c) {
                self.next_command().write(0);
            }
            let lvl = rd::<u8>(m, 0x50 + isize::from(self.current_move().read()));
            if lvl == 7 {
                return;
            }
            // Stack CVectors of the original: the hit position (esp+0x10) and the speed term (esp+0x1C).
            let mut pos = [0u32; 3];
            let pp: GPtr<u8> = GPtr::from_raw(&mut pos as *mut [u32; 3]).cast();
            let off = melee_hit_offsets().at(usize::from(lvl)).ptr();
            matrix_mul_vec(pp.cast::<u8>(), rd::<GPtr<u8>>(ped, 0x14), off);
            if self.current_move().read() as u8 == 4 {
                let mut tmp = [0u32; 3];
                let tp: GPtr<u8> = GPtr::from_raw(&mut tmp as *mut [u32; 3]).cast();
                let r = vector_mul_float(tp, ped.byte_add(0x44), f32::from_bits(g::<u32>(TIME_STEP).read()));
                vector_add_assign(pp, r);
            }
            fight_6240b0(self.ptr(), ped, pp);
            return;
        }
        // 0x629EF7: past the chain time (+0x1C[i]) with a pending combo command 0xB..0xE: chain the next move.
        if x(AnimBlendAssociation::from(a).current_time().read())
            .fcom(x(rd::<f32>(m, 0x1C + i * 4)))
            .test_any(0x01)
        {
            return;
        }
        let c = self.next_command().read() as i8;
        if !(0xB..=0xE).contains(&c) {
            return;
        }
        let k = self.current_move().read() as u8;
        if k == 0 || k == 1 {
            // The original pushes EAX with AL = +0x26 (upper bytes left over); the callee reads only the low byte.
            let r = fight_61c7f0(self.ptr(), ped, u32::from(c as u8));
            self.chain(ped, r);
        } else if k == 3 {
            if ped_is_player(ped) != 0 && fight_624710(self.ptr(), ped) as u16 == 3 {
                fight_623b10(self.ptr(), ped, 3);
            }
        } else if k == 4 {
            if self.combo_set().read() as u8 == 0xC && ped_is_player(ped) != 0 {
                let j = isize::from(self.current_move().read());
                let t = x(rd::<f32>(m, 8 + j * 4)).fsub_m(rdata::ONE_HUNDREDTH.get());
                anim_set_current_time(self.anim().get().ptr(), f32::from_bits(f32_of(t).to_bits()));
            } else {
                let r = fight_61c7f0(self.ptr(), ped, u32::from(self.next_command().read()));
                self.chain(ped, r);
            }
        }
    }

    /// Common tail after `FUN_0061c7f0` chose the next move: +0x24 = its result; a player continues with
    /// `FUN_00623b10(ped, (int16) FUN_00624710(ped))`, other peds with `FUN_00623b10(ped, +0x25 + 1)`.
    fn chain(self, ped: GPtr<u8>, r: u8) {
        self.combo_set().write(r as i8);
        if ped_is_player(ped) != 0 {
            let v = i32::from(fight_624710(self.ptr(), ped) as u16 as i16);
            fight_623b10(self.ptr(), ped, v);
        } else {
            fight_623b10(self.ptr(), ped, i32::from(self.current_move().read()).wrapping_add(1));
        }
    }
}

/// `CTaskSimpleFight::LoadMeleeData()` (0x5BEDC0, static; exits through the island 0x40204B).
///
/// Defaults: 13 `CMeleeInfo` entries from 0xC170D0 (0x88 bytes): +0 = 0x21, +4 = 1.5, and for i in 0..5
/// +8[i] = +0x1C[i] = 100, +0x30[i] = 1, byte +0x50[i] = 7, byte +0x55[i] = 0, +0x5C[i] = +0x70[i] = 0;
/// +0x44 = 0, +0x48 = +0x4C = 100, word +0x84 = 0. Hit offsets 0xC177D0: 7 CVectors (0, 0.75, 0).
/// Then parses `DATA\melee.dat` line by line (`#`/empty lines skipped, `END_MELEE_DATA` stops) with blocks
/// `START_COMBO` / `START_LEVELS` closed by `END_COMBO` (which also advances the combo after a combo
/// block). Level lines: `%s %f %f %f` -> hit offset[n] (no bound). Combo line n: 1 `%s %s` anim group by
/// name -> +0; 2 `%s %f` -> +4; 3..7 `%s %f %f %f %s %d %d %d %f` -> attack i = n - 3: +8[i] = f1/30,
/// +0x1C[i] = f2/30 (x87 `fmul [0x858F10]`), +0x30[i] = f3 (raw), byte +0x50[i] = `FUN_005bd360(s)`,
/// byte +0x55[i] = d1, +0x5C[i] = (int16) `FUN_005bd3b0(d2)`, +0x70[i] = (int16) `FUN_005bd3b0(d3)`,
/// +0x44 = f4/30 when f4 > 0; 8 `%s %f %f` -> +0x48 / +0x4C (/30); 9 `%s %x` -> word +0x84.
///
/// Stack object: the original's 0x90-byte frame (locals at esp+0x10..0x90) is a Rust buffer with the same
/// offsets, so `sscanf` targets, stale values kept between lines and `%s` overflows land as in the
/// original. Slots the original leaves uninitialised start as zero here (they are read only after a
/// `sscanf` that failed to fill them, i.e. for malformed lines); the hit-offset scratch slots
/// esp+0x44/0x48/0x4C start as 0 / 0.75 / 0 exactly as the original's dead CVector temporaries leave them.
#[hook(addr = 0x5BEDC0, conv = cdecl, name = "CTaskSimpleFight::LoadMeleeData", expect = "81 EC 80 00 00 00")]
pub fn fight_load_melee_data() {
    // ---- defaults ----
    let mut m = melee_table() + 4;
    while m < 0xC177BC {
        let p = |o: u32| GPtr::<u8>::from_addr(m.wrapping_add(o) as usize);
        wr::<u32>(p(0), (-4i32) as isize, 0x21);
        wr::<u32>(p(0), 0, 0x3FC0_0000);
        for i in 0..5u32 {
            let e = p(0x18 + i * 4);
            wr::<u32>(e, -0x14, 0x42C8_0000);
            wr::<u32>(e, 0, 0x42C8_0000);
            wr::<u32>(e, 0x14, 0x3F80_0000);
            wr::<u8>(p(i), 0x4C, 7);
            wr::<u8>(p(i), 0x51, 0);
            wr::<u32>(e, 0x40, 0);
            wr::<u32>(e, 0x54, 0);
        }
        wr::<u32>(p(0), 0x40, 0);
        wr::<u32>(p(0), 0x44, 0x42C8_0000);
        wr::<u32>(p(0), 0x48, 0x42C8_0000);
        wr::<u16>(p(0), 0x80, 0);
        m += 0x88;
    }
    for a in [0xC177D4, 0xC177E0, 0xC177EC, 0xC177F8, 0xC17804, 0xC17810] {
        g::<u32>(a).write(0x3F40_0000);
    }
    for a in [
        0xC177D0, 0xC177D8, 0xC177DC, 0xC177E4, 0xC177E8, 0xC177F0, 0xC177F4, 0xC177FC, 0xC17800, 0xC17808,
        0xC1780C, 0xC17814, 0xC17818,
    ] {
        g::<u32>(a).write(0);
    }
    g::<u32>(0xC1781C).write(0x3F40_0000);
    g::<u32>(0xC17820).write(0);

    // ---- the original's stack frame (offsets relative to esp after the prologue) ----
    let mut frame = [0u32; 0x24];
    let fr: GPtr<u8> = GPtr::from_raw(&mut frame as *mut [u32; 0x24]).cast();
    let slot = |o: isize| fr.byte_add(o);
    wr::<u32>(fr, 0x44, 0);
    wr::<u32>(fr, 0x48, 0x3F40_0000);
    wr::<u32>(fr, 0x4C, 0);

    let file = GPtr::<u8>::addr(file_mgr_open_file(GPtr::from_addr(0x86AAB4), STR_RB.ptr().cast())) as u32;
    let mut level_or_line: u32 = 0; // EBX
    let mut ofs: u32 = 0; // EBP: byte offset of the current combo
    wr::<u32>(fr, 0x40, file);
    wr::<u32>(fr, 0x14, 0);
    wr::<u8>(fr, 0x12, 0);
    wr::<u8>(fr, 0x13, 0);
    let mut line = file_loader_load_line(GPtr::from_addr(file as usize));
    if !line.is_null() {
        wr::<u32>(fr, 0x18, 0);
        while !line.is_null() {
            let c0 = rd::<u8>(line, 0);
            if c0 != b'#' && c0 != 0 {
                if crt_strncmp(line, GPtr::from_addr(0x86AAA4), 0xE) == 0 {
                    break;
                }
                load_melee_line(line, fr, &mut level_or_line, &mut ofs, slot);
            }
            line = file_loader_load_line(GPtr::from_addr(rd::<u32>(fr, 0x40) as usize));
        }
    }
    file_mgr_close_file(GPtr::from_addr(rd::<u32>(fr, 0x40) as usize));
}

/// One non-comment line of `LoadMeleeData` (0x5BEFAA..0x5BF2C3).
fn load_melee_line(
    line: GPtr<u8>,
    fr: GPtr<u8>,
    n: &mut u32,
    ofs: &mut u32,
    slot: impl Fn(isize) -> GPtr<u8>,
) {
    if rd::<u8>(fr, 0x12) == 0 && rd::<u8>(fr, 0x13) == 0 {
        if crt_strncmp(line, GPtr::from_addr(0x86AA98), 0xB) == 0 {
            wr::<u8>(fr, 0x12, 1);
        } else if crt_strncmp(line, GPtr::from_addr(0x86AA88), 0xC) == 0 {
            wr::<u8>(fr, 0x13, 1);
        }
        return;
    }
    if crt_strncmp(line, GPtr::from_addr(0x86AA7C), 9) == 0 {
        if rd::<u8>(fr, 0x12) != 0 {
            wr::<u32>(fr, 0x18, rd::<u32>(fr, 0x18).wrapping_add(0x22));
            *ofs = ofs.wrapping_add(0x88);
        }
        *n = 0;
        wr::<u8>(fr, 0x12, 0);
        wr::<u8>(fr, 0x13, 0);
        return;
    }
    let base = *ofs;
    let melee = |o: u32| GPtr::<u8>::from_addr(melee_table().wrapping_add(base).wrapping_add(o) as usize);
    if rd::<u8>(fr, 0x13) != 0 {
        crt_sscanf4(line, 0x86AA70, slot(0x50), slot(0x44), slot(0x48), slot(0x4C));
        let v = melee_hit_offsets().at(*n as usize).ptr();
        wr::<u32>(v, 0, rd::<u32>(fr, 0x44));
        wr::<u32>(v, 4, rd::<u32>(fr, 0x48));
        wr::<u32>(v, 8, rd::<u32>(fr, 0x4C));
        *n = n.wrapping_add(1);
        return;
    }
    *n = n.wrapping_add(1);
    let k = || rdata::ONE_THIRTIETH.get();
    match n.wrapping_sub(1) {
        0 => {
            crt_sscanf2(line, 0x869860, slot(0x50), slot(0x70));
            let mut grp: i32 = 0;
            while grp < NUM_ANIM_ASSOC_DEFINITIONS.get() {
                let name = anim_get_anim_group_name(grp as u32);
                // Inlined strcmp(esp+0x70, name) == 0.
                let mut i = 0isize;
                let equal = loop {
                    let a = rd::<u8>(fr, 0x70 + i);
                    if a != rd::<u8>(name, i) {
                        break false;
                    }
                    if a == 0 {
                        break true;
                    }
                    i += 1;
                };
                if equal {
                    wr::<i32>(melee(0), 0, grp);
                    break;
                }
                grp += 1;
            }
        }
        1 => {
            crt_sscanf2(line, 0x86AA68, slot(0x50), slot(0x28));
            wr::<u32>(melee(4), 0, rd::<u32>(fr, 0x28));
        }
        2..=6 => {
            wr::<u32>(fr, 0x1C, 0);
            crt_sscanf9(
                line,
                0x86AA4C,
                slot(0x50),
                slot(0x20),
                slot(0x24),
                slot(0x2C),
                slot(0x70),
                slot(0x30),
                slot(0x34),
                slot(0x38),
                slot(0x1C),
            );
            let idx = n.wrapping_sub(3);
            wr::<u32>(fr, 0x14, idx);
            // ECX = (esp+0x18 + idx) * 4: the dword offset of the attack inside the table.
            let e = |o: u32| {
                GPtr::<u8>::from_addr(
                    rd::<u32>(fr, 0x18)
                        .wrapping_add(idx)
                        .wrapping_mul(4)
                        .wrapping_add(melee_table() + o) as usize,
                )
            };
            wr::<f32>(e(8), 0, f32_of(x(rd::<f32>(fr, 0x20)).fmul_m(k())));
            wr::<u32>(e(0x30), 0, rd::<u32>(fr, 0x2C));
            wr::<f32>(e(0x1C), 0, f32_of(x(rd::<f32>(fr, 0x24)).fmul_m(k())));
            let lvl = melee_hit_level_of(slot(0x70));
            wr::<u8>(melee(0x50 + idx), 0, lvl);
            wr::<u8>(melee(0x55 + idx), 0, rd::<u8>(fr, 0x30));
            let s1 = melee_sound_of(rd::<i32>(fr, 0x34));
            wr::<i32>(e(0x5C), 0, i32::from(s1 as u16 as i16));
            let s2 = melee_sound_of(rd::<i32>(fr, 0x38));
            wr::<i32>(e(0x70), 0, i32::from(s2 as u16 as i16));
            if !cmp_zero(rd::<f32>(fr, 0x1C), 0x41) {
                wr::<f32>(melee(0x44), 0, f32_of(x(rd::<f32>(fr, 0x1C)).fmul_m(k())));
            }
        }
        7 => {
            crt_sscanf3(line, 0x86AA40, slot(0x50), slot(0x20), slot(0x24));
            wr::<f32>(melee(0x48), 0, f32_of(x(rd::<f32>(fr, 0x20)).fmul_m(k())));
            wr::<f32>(melee(0x4C), 0, f32_of(x(rd::<f32>(fr, 0x24)).fmul_m(k())));
        }
        8 => {
            crt_sscanf2(line, 0x86AA38, slot(0x50), slot(0x3C));
            wr::<u16>(melee(0x84), 0, rd::<u16>(fr, 0x3C));
        }
        _ => {}
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_DUCK_CTOR,
    HOOK_TASK_SIMPLE_DUCK_TASK_TYPE,
    HOOK_TASK_SIMPLE_DUCK_DESTRUCTOR,
    HOOK_DUCK_DELETING_DTOR,
    HOOK_TASK_SIMPLE_DUCK_MAKE_ABORTABLE,
    HOOK_TASK_SIMPLE_DUCK_CONTROL_DUCK_MOVE,
    HOOK_DUCK_DELETE_DUCK_ANIM_CB,
    HOOK_DUCK_CAN_PED_DUCK,
    HOOK_TASK_SIMPLE_DUCK_SET_MOVE_ANIM,
    HOOK_TASK_SIMPLE_DUCK_PROCESS_PED,
    HOOK_TASK_SIMPLE_FIGHT_CONSTRUCTOR,
    HOOK_TASK_SIMPLE_FIGHT_TASK_TYPE,
    HOOK_FIGHT_DTOR,
    HOOK_FIGHT_DELETING_DTOR,
    HOOK_TASK_SIMPLE_FIGHT_CONTROL_FIGHT,
    HOOK_TASK_SIMPLE_FIGHT_PROCESS_PED,
    HOOK_FIGHT_LOAD_MELEE_DATA,
];

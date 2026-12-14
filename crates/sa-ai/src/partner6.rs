//! Partner, couple, paired-attractor, leave-car-and-wander and wander tasks (PORT-AI-6). Ported from the 1.0 US bytes; gta-reversed and `docs/re/specs/AI` only as reading aids.
//!
//! `CTaskComplexPartner` (0x70 bytes, vtable 0x870664): +0x14 command name, +0x34 task id, +0x38 partner, +0x3C
//! distance, +0x40 point, +0x4C target point, +0x58 lead, +0x59 state (i8), +0x5A first-to-target flag (i8), +0x5B
//! update-direction count (i8), +0x5C completed, +0x5D always face partner, +0x5E anim block name, +0x6E anims
//! referenced, +0x70 go-to frame counter (i16). Subclasses: Deal (0x870754, 0x74), Greet (0x87078C, 0x78, +0x74 greet
//! type), Chat (0x8707C4, 0x78, +0x74..+0x76), Shove (0x870800, 0x74). Every call into another catalogued function
//! goes through `orig!` at its original address; tasks come from the original pool and keep the original vtables.
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::orig::at_site;
use sa_core::{hook, orig};

use crate::common::*;
use crate::views::TaskComplexWanderFlee;
use crate::views::TaskComplexWanderCriminal;
use crate::views::TaskComplexUsePairedAttractor;
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::ONE_OVER_32767;
use sa_core::rdata::ONE_FIFTH;
use sa_core::rdata::ONE;
use sa_core::rdata::ONE_OVER_32768;
use sa_core::rdata::ONE_FIFTIETH;
use sa_core::rdata::FIFTY;
use sa_core::rdata::ONE_OVER_128;
use sa_core::rdata::FOUR;
use sa_core::rdata::THREE_THOUSAND;
use sa_core::rdata::ZERO_POINT_99;
use sa_core::rdata::TWO_POINT_25;
use sa_core::rdata::FOUR_AT_86F848;
use crate::globals::STR_GANGS;
use crate::globals::HEADING_A;
use crate::globals::HEADING_B;
use sa_core::rdata::NINE_HUNDRED_NINETY_NINE_THOUSAND_NINE_HUNDRED_NINETY_NINE;
use sa_core::rdata::ONE_POINT_01;
use sa_core::rdata::THREE_THOUSAND_FIVE_HUNDRED;
use crate::globals::CONVERSATION_LENGTH;
use crate::views::TaskComplexWanderProstitute;
use sa_world::views::Vehicle;

/// `CTimer::m_snTimeInMilliseconds`
const TIME_MS: usize = 0xB7CB84;
/// `8.0f` (stand-still blend delta, pushed as an immediate)
const F8: u32 = 0x4100_0000;
/// `4.0f` (run-anim blend delta, pushed as an immediate)
const F4: u32 = 0x4080_0000;

use crate::bindings::acquaintance_ped_ctor as event_acquaintance_ped_ctor;
use crate::bindings::be_in_couple_abort_arm_ik;
use crate::bindings::car_enter_exit_is_vehicle_stealable;
use crate::bindings::event_vehicle_to_steal_ctor;
use crate::bindings::event_vehicle_to_steal_dtor;
use crate::bindings::intel_get_ped_entities;
use crate::bindings::partner_ctor_orig;
use crate::bindings::ped_stop_playing_hand_signal;
use crate::bindings::run_timed_anim_ctor2;
use crate::bindings::should_load_gang_anims;
use crate::bindings::simple_chat_ctor;
use sa_world::bindings::entity_clean_up_old_reference;
use sa_world::bindings::entity_register_reference as wfp_register_reference;
use sa_world::bindings::entity_register_reference;
use sa_core::bindings::general_get_node_heading_from_vector;
use sa_core::bindings::general_random_int_in_range;
use sa_core::bindings::ped_is_alive;
use sa_stream::bindings::streaming_request_model;
use sa_core::bindings::vector2d_normalise;
use sa_anim::bindings::anim_add_block_ref;
use sa_stream::bindings::anim_remove_block_ref;
use sa_core::bindings::get_animation_block_index as anim_get_block_index;
use sa_world::bindings::attractor_manager_get_ped_using_effect;
use sa_world::bindings::event_acquaintance_ped_dtor;
use sa_world::bindings::get_ped_attractor_manager;
use sa_world::bindings::go_to_point_and_stand_still_ctor;
use sa_world::bindings::ik_is_looking;
use sa_world::bindings::ik_look_at;
use sa_world::bindings::intel_find_task_by_type;
use sa_world::bindings::placeable_get_top_direction;
use sa_world::bindings::run_anim_ctor;
use sa_world::bindings::sequence_add_task;
use sa_world::bindings::sequence_ctor;
use crate::bindings::task_complex_ctor;
use sa_world::bindings::turn_to_face_entity_ctor;
use sa_world::bindings::vector_add;
use sa_world::bindings::wander_standard_ctor;
use crate::bindings::avoid_other_ped_ctor as avoid_other_ped_while_wandering_ctor;
use crate::bindings::chat_ctor as complex_chat_ctor;
use crate::bindings::is_task_valid as prostitute_solicit_is_task_valid;
use crate::bindings::partner_shove_ctor as partner_shove_ctor_orig;
use sa_pop::bindings::get_position as path_node_get_position;
use sa_world::bindings::partner_chat_ctor as partner_chat_ctor_orig;
use sa_world::bindings::partner_greet_ctor as partner_greet_ctor_orig;
use sa_world::bindings::stand_still_ctor;
use crate::bindings::ik_point_arm;
orig! {
    // ---- virtual slots ----
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `CTaskComplexWander::GetWanderType` (vtable +0x2C)
    fn v_wander_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x2C => unported;
    /// `CTaskComplexPartner::GetPartnerSequence()` (vtable +0x34)
    fn v_get_partner_sequence(t: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x34 => unported;

    // ---- this module's own functions (called through the original address) ----
    /// `CTaskComplexPartner::GetPartnerState()` (0x6822B0): the partner's task +0x59 (sign-extended) or 0.
    fn partner_get_partner_state(t: GPtr<u8>) -> i32 = thiscall 0x6822B0 => unported;
    /// `CTaskComplexPartner::ComputeMeetingPositions(CPed*, CVector*, CVector*)` (0x681FE0, `ret 0xC`)
    fn partner_compute_meeting_positions(t: GPtr<u8>, ped: Ped, a: GPtr<u8>, b: GPtr<u8>) = thiscall 0x681FE0 => unported;
    /// `CTaskComplexBeInCouple::GetSideOfPartner(CPed*)` (0x683840, `ret 4`; catalogue `FUN_00683840`): 1 or 2.
    fn be_in_couple_get_side(t: GPtr<u8>, ped: Ped) -> i32 = thiscall 0x683840 => unported;
    /// `CTaskComplexUsePairedAttractor::SetPartnership(CPed*, bool, pair*)` (0x6331F0, `ret 0xC`)
    fn paired_set_partnership(t: GPtr<u8>, partner: GPtr<u8>, lead: u32, pair: GPtr<u8>) = thiscall 0x6331F0 => unported;
    /// `CTaskComplexWanderCriminal::LookForCarsToSteal(CPed*)` (0x66B4F0, `ret 4`)
    fn wander_criminal_look_for_cars_to_steal(t: GPtr<u8>, ped: Ped) = thiscall 0x66B4F0 => unported;
    /// `CTaskSimpleDoHandSignal::Constructor()` (0x660880)
    fn do_hand_signal_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x660880 => unported;
    /// `CTaskComplexWander` next-scan-time setter (0x66B150, `ret 4`): `+0x34 = a0`.
    fn wander_set_next_scan_time(t: GPtr<u8>, time: u32) = thiscall 0x66B150 => unported;
    /// `FUN_00683340` (0x683340, `ret 0x10`): the `CTaskComplexWaitForPed` constructor `(CPed*, float, int32, bool)`
    fn wait_for_ped_ctor(t: GPtr<u8>, ped: Ped, f: u32, time: u32, b: u32) -> GPtr<u8> = thiscall 0x683340 => wait_for_ped_ctor_port;

    // ---- other catalogued functions ----
    /// `CAEPedSpeechAudioEntity::RequestPedConversation(CPed*, CPed*)` (0x4E50E0, cdecl)
    fn request_ped_conversation(a: GPtr<u8>, b: GPtr<u8>) -> u8 = cdecl 0x4E50E0 => unported;
    /// `CScripted2dEffects::GetEffectPairs(const C2dEffect*)` (0x6FA840, cdecl)
    fn scripted_2d_effects_get_effect_pairs(effect: GPtr<u8>) -> GPtr<u8> = cdecl 0x6FA840 => unported;
}

use sa_core::field::gf as c;

use sa_core::field::gr32 as d;

fn now() -> u32 {
    d(TIME_MS)
}

use sa_anim::ik::ik_chain_man as ik_man;

use sa_core::field::ptr_of as slot;

use sa_world::world::common::entity_pos as ent_pos;
use crate::views::{EventGroup, TaskManager};
use crate::views::{PedIntelligence, TaskComplexAttractorPartnerWait, TaskComplexAvoidOtherPedWhileWandering, TaskComplexBeInCouple, TaskComplexPartner, TaskComplexPartnerChat, TaskComplexPartnerDeal, TaskComplexPartnerGreet, TaskComplexPartnerShove, TaskComplexWander, TaskComplexWanderStandard};
use sa_world::views::Ped;
use sa_core::view::View;

use sa_world::world::common::task_manager as task_mgr;

/// `(float)(rand() & 0xFFFF) * 3.0517578e-05f [0x858B14] * k` (fild, fmul, fmul) then `_ftol`.
fn rand_scaled(site: u32, k_addr: usize) -> i32 {
    let r = at_site(site, rand) & 0xFFFF;
    ftol32(xi(r).fmul_m(ONE_OVER_32768.get()).fmul_m(c(k_addr)))
}

/// Copies the CVector at `src` to `dst` (three dwords).
fn copy_vec(dst: GPtr<u8>, src: GPtr<u8>) {
    for k in 0..3isize {
        wr::<u32>(dst, k * 4, rd::<u32>(src, k * 4));
    }
}

/// The shared tail 0x683C4E (and 0x681F7D): a new `CTaskSimpleStandStill(50, false, false, 8.0f)` or null.
fn stand_still_50() -> GPtr<u8> {
    let p = task_new(0x20);
    if p.is_null() {
        return GPtr::NULL;
    }
    stand_still_ctor(p, 0x32, 0, 0, f32::from_bits(F8))
}

/// `p ? CTaskSimpleStandStill(p, time, false, false, 8.0f) : null` for an already allocated slot.
fn stand_still_in(p: GPtr<u8>, time: i32) -> GPtr<u8> {
    if p.is_null() {
        GPtr::NULL
    } else {
        stand_still_ctor(p, time, 0, 0, f32::from_bits(F8))
    }
}

/// A new `CTaskSimpleStandStill(time, false, false, 8.0f)` or null.
fn new_stand_still(time: i32) -> GPtr<u8> {
    stand_still_in(task_new(0x20), time)
}

/// A new `CTaskSimpleRunAnim(group, anim, 4.0f, false)` or null.
fn new_run_anim(group: u32, anim: u32) -> GPtr<u8> {
    let p = task_new(0x20);
    if p.is_null() {
        return GPtr::NULL;
    }
    run_anim_ctor(p, group, anim, f32::from_bits(F4), 0)
}

/// A new `CTaskComplexTurnToFaceEntityOrCoord(partner (+0x38), [0x86FC7C], k)` or null.
fn new_turn_to_face(this: GPtr<u8>, k: u32) -> GPtr<u8> {
    let p = task_new(0x28);
    if p.is_null() {
        return GPtr::NULL;
    }
    turn_to_face_entity_ctor(p, rd::<GPtr<u8>>(this, 0x38), HEADING_A.get(), k)
}

/// A new `CTaskSimpleDoHandSignal` or null.
fn new_hand_signal() -> GPtr<u8> {
    let p = task_new(0xC);
    if p.is_null() {
        return GPtr::NULL;
    }
    do_hand_signal_ctor(p)
}

/// A new `CTaskSimpleChat(time)` or null.
fn new_simple_chat(time: u32) -> GPtr<u8> {
    let p = task_new(0x34);
    if p.is_null() {
        return GPtr::NULL;
    }
    simple_chat_ctor(p, time)
}

/// A new `CTaskSimpleRunTimedAnim(0, 0xC, 4.0f, -4.0f, time, 0x1A0, 0x86C7B4, false)` with vtable 0x86C78C, or null.
fn new_timed_anim(time: u32) -> GPtr<u8> {
    let p = task_new(0x34);
    if p.is_null() {
        return GPtr::NULL;
    }
    run_timed_anim_ctor2(p, 0, 0xC, F4, 0xC080_0000, time, 0x1A0, 0x86C7B4, 0);
    wr::<u32>(p, 0, 0x86C78C);
    p
}

/// `p = new(0x40); p ? CTaskComplexSequence(p) : null` (the partner sequences add to a null sequence when the pool
/// is full: original behaviour, kept).
fn new_sequence() -> GPtr<u8> {
    let p = task_new(0x40);
    if p.is_null() {
        return GPtr::NULL;
    }
    sequence_ctor(p)
}

// ======================================================================================================
// CTaskComplexPartner
// ======================================================================================================

#[hook]
impl TaskComplexPartner {
    /// `CTaskComplexPartner::CreateFirstSubTask(CPed*)` (0x681F20, `ret 4`; Deal's slot 0x6825A0 jumps here). A lead
    /// chat (task id 0x4B4, +0x74 set) requests the conversation (`RequestPedConversation(ped, partner)`): granted sets
    /// +0x76; refused returns null unless +0x75, which clears +0x74. Then `StopPlayingHandSignal` and a new
    /// `CTaskSimpleStandStill(50, false, false, 8.0f)`.
    #[hook(addr = 0x681F20, conv = thiscall, name = "CTaskComplexPartner::CreateFirstSubTask", expect = "64 A1 00 00 00 00")]
    pub fn create_first_sub_task(self, ped: Ped) -> GPtr<u8> {
        if self.lead_speaker().read_raw() != 0 && self.task_id().read() == 0x4B4 && rd::<u8>(self.ptr(), 0x74) != 0 {
            if request_ped_conversation(ped.into(), self.partner().read().into()) != 0 {
                wr::<u8>(self.ptr(), 0x76, 1);
            } else if rd::<u8>(self.ptr(), 0x75) == 0 {
                return GPtr::NULL;
            } else {
                wr::<u8>(self.ptr(), 0x74, 0);
            }
        }
        ped_stop_playing_hand_signal(ped.into());
        stand_still_50()
    }

    /// State 5 with `m_makePedAlwaysFacePartner` and no first-to-target decision (0x683CB0-0x683E34): the 2D offset
    /// from the partner to the ped; within (0.99, 1.01) the state becomes 6, else the ped's anim shift (+0x4D8 / +0x4DC)
    /// steers it towards distance 1 (at most 0.02 per step, in the ped's right/forward frame; matrix not null-checked).
    fn partner_face_partner_step(self, ped: Ped) -> GPtr<u8> {
        let pp = ent_pos(ped.into());
        let px = rd::<f32>(pp, 0);
        let py = rd::<f32>(pp, 4);
        let qp = ent_pos(self.partner().read().into());
        let qx = rd::<f32>(qp, 0);
        let qy = rd::<f32>(qp, 4);
        let dy = x(py).fsub_m(qy);
        let dx = x(px).fsub_m(qx);
        // the 2D vector at [esp+0x10] (CVector2D)
        let mut v = [f32_of(dx), f32_of(dy)];
        let len = x(v[0]).fmul_m(v[0]).fadd(dy.fmul(dy)).fsqrt();
        if !len.fcom(x(ZERO_POINT_99.get())).test_any(0x41) && !len.fcom(x(ONE_POINT_01.get())).test_parity(0x5) {
            self.partner_state().write(6);
            return stand_still_50();
        }
        vector2d_normalise(slot(&mut v));
        let my = f32_of(x(v[1]).fadd_m(qy).fsub_m(py));
        let mx = x(v[0]).fadd_m(qx).fsub_m(px);
        v = [f32_of(mx), my];
        let m_len = mx.fmul(mx).fadd(x(my).fmul_m(my)).fsqrt();
        let (sx, sy) = if !m_len.fcom(x(ONE_FIFTIETH.get())).test_any(0x41) {
            vector2d_normalise(slot(&mut v));
            (x(v[0]).fmul_m(ONE_FIFTIETH.get()), x(v[1]).fmul_m(ONE_FIFTIETH.get()))
        } else {
            (x(v[0]), x(v[1]))
        };
        let m = ped.matrix().get();
        let r0 = x(m.right().x().read()).fmul(sx);
        let r1 = x(m.right().y().read()).fmul(sy);
        ped.anim_moving_shift_local().x().write(f32_of(r0.fadd(r1)));
        let f0 = x(m.forward().x().read()).fmul(sx);
        let f1 = x(m.forward().y().read()).fmul(sy);
        ped.anim_moving_shift_local().y().write(f32_of(f0.fadd(f1)));
        stand_still_50()
    }

    /// `CTaskComplexPartner::CreateNextSubTask(CPed*)` (0x683AD0, `ret 4`; the epilogue continues through the straight
    /// island 0x401A58). Null unless the partner runs a task of type +0x34 whose partner is `ped`. By state +0x59:
    /// 6: with the anims referenced and a direction update left (+0x5B, decremented), `GetPartnerSequence()` (vtable
    /// +0x34); 5: without always-face, once the partner's state is >= 5 a non-scared wander task in primary slot 4 is
    /// replaced by a `CTaskComplexWanderStandard(4, GetNodeHeadingFromVector(-top.x, -top.y), true)` scanning after
    /// now + [0x86FCDC] (the setter 0x66B150 runs on a null task when the pool is full: original behaviour) and the state
    /// becomes 6; with always-face see `partner_face_partner_step`, or state 6 when the first-to-target flag is 1 and
    /// the partner is in state 6; 4: first-to-target bookkeeping on both tasks (state 5 when the partner is in 4/5, else
    /// the partner's point = this target point); 3: a turn-to-face after a 0x387 sub-task, state 4 after a 0x398;
    /// 2 (after a 0xCB sub-task): a go-to-point-and-stand-still towards +0x40 (state 3, +0x70 = 0) unless the point's
    /// x and y are 0; 1 (after 0xCB): the lead computes the meeting positions and gives the partner its target, state 2.
    /// The other paths return a `CTaskSimpleStandStill(50)`.
    #[hook(addr = 0x683AD0, conv = thiscall, name = "CTaskComplexPartner::CreateNextSubTask", expect = "6A FF 64 A1 00 00 00 00")]
    pub fn create_next_sub_task(self, ped: Ped) -> GPtr<u8> {
        let partner = self.partner().get();
        if partner.is_null() {
            return GPtr::NULL;
        }
        let t = GPtr::<u8>::from(TaskManager::from(task_mgr(partner)).find_active_task_by_type((self.task_id().read() as u32) as i32));
        if t.is_null() || rd::<GPtr<u8>>(t, 0x38) != ped.ptr() {
            return GPtr::NULL;
        }
        let find_partner_task =
            || GPtr::<u8>::from(TaskManager::from(task_mgr(self.partner().get())).find_active_task_by_type((self.task_id().read() as u32) as i32));
        match self.partner_state().read() {
            6 => {
                if self.required_anims_streamed_in().read_raw() == 0 {
                    return GPtr::NULL;
                }
                let n = self.update_direction_count().read() as u8;
                if n == 0 {
                    return GPtr::NULL;
                }
                self.update_direction_count().write(n.wrapping_sub(1) as i8);
                v_get_partner_sequence(self.into())
            }
            5 => {
                if self.make_ped_always_face_partner().read_raw() == 0 {
                    if partner_get_partner_state(self.into()) >= 5 {
                        let w = PedIntelligence::from(ped.intelligence().read()).task_manager().primary_tasks().at(4).get();
                        if !w.is_null() && v_task_type(w.into()) == 0x390 && v_wander_type(w.into()) == 0 {
                            let mut a = [0u32; 3];
                            let mut b = [0u32; 3];
                            let pa = GPtr::<f32>::cast::<u8>(placeable_get_top_direction(ped.into(), GPtr::<u8>::cast::<f32>(slot(&mut a))));
                            let pb = GPtr::<f32>::cast::<u8>(placeable_get_top_direction(ped.into(), GPtr::<u8>::cast::<f32>(slot(&mut b))));
                            let hy = f32_of(x(rd::<f32>(pb, 4)).fchs());
                            let hx = f32_of(x(rd::<f32>(pa, 0)).fchs());
                            let dir = general_get_node_heading_from_vector(f32::from_bits(hx.to_bits()), f32::from_bits(hy.to_bits())) as u32 & 0xFFFF;
                            let p = task_new(0x38);
                            let wt = if p.is_null() { GPtr::NULL } else { wander_standard_ctor(p, 4, dir, 1) };
                            wander_set_next_scan_time(wt, now().wrapping_add(d(0x86FCDC)));
                            TaskManager::from(task_mgr(ped)).set_task(wt.into(), 4, 0);
                        }
                        self.partner_state().write(6);
                    }
                    stand_still_50()
                } else if (self.first_to_target_flag().read() as u8) == 1 {
                    if partner_get_partner_state(self.into()) == 6 {
                        self.partner_state().write(6);
                    }
                    stand_still_50()
                } else {
                    self.partner_face_partner_step(ped)
                }
            }
            4 => {
                let s = partner_get_partner_state(self.into());
                if s == 4 || s == 5 {
                    if (self.first_to_target_flag().read() as u8) == 0xFF {
                        self.first_to_target_flag().write(0);
                    }
                    let t = find_partner_task();
                    if rd::<u8>(t, 0x5A) == 0xFF {
                        wr::<u8>(t, 0x5A, 1);
                    }
                    self.partner_state().write(5);
                } else {
                    if (self.first_to_target_flag().read() as u8) == 0xFF {
                        self.first_to_target_flag().write(1);
                    }
                    let t = find_partner_task();
                    if rd::<u8>(t, 0x5A) == 0xFF {
                        wr::<u8>(t, 0x5A, 0);
                    }
                    copy_vec(t.byte_add(0x40), self.ptr().byte_add(0x4C));
                }
                stand_still_50()
            }
            3 => {
                if v_task_type(self.sub_task().read().into()) == 0x387 {
                    let p = task_new(0x28);
                    if p.is_null() {
                        return GPtr::NULL;
                    }
                    return turn_to_face_entity_ctor(p, self.partner().read().into(), HEADING_A.get(), HEADING_B.get());
                }
                if v_task_type(self.sub_task().read().into()) != 0x398 {
                    return GPtr::NULL;
                }
                self.partner_state().write(4);
                stand_still_50()
            }
            2 => {
                if v_task_type(self.sub_task().read().into()) != 0xCB {
                    return GPtr::NULL;
                }
                let zero = x(ZERO.get());
                let x_is_zero = !x(self.point().x().read()).fcom(zero).test_parity(0x44);
                if x_is_zero && !x(self.point().y().read()).fcom(zero).test_parity(0x44) {
                    return stand_still_50();
                }
                self.partner_state().write(3);
                wr::<u16>(self.ptr(), 0x70, 0);
                let p = task_new(0x28);
                if p.is_null() {
                    return GPtr::NULL;
                }
                go_to_point_and_stand_still_ctor(p, 4, GPtr::<u8>::cast::<u32>(self.ptr().byte_add(0x40)), f32::from_bits(0x3DCC_CCCD), f32::from_bits(0), 0, 1)
            }
            1 => {
                if v_task_type(self.sub_task().read().into()) != 0xCB {
                    return GPtr::NULL;
                }
                if self.lead_speaker().read_raw() != 0 {
                    partner_compute_meeting_positions(self.into(), ped, self.ptr().byte_add(0x40), self.ptr().byte_add(0x4C));
                    let t = find_partner_task();
                    copy_vec(t.byte_add(0x40), self.ptr().byte_add(0x4C));
                }
                self.partner_state().write(2);
                stand_still_50()
            }
            _ => GPtr::NULL,
        }
    }

    /// `CTaskComplexPartner::RemoveStreamedAnims()` (0x682370): with the anims referenced (+0x6E) and a block name whose
    /// first byte differs from the string at 0x858B54 (one-byte `repe cmpsb`), `RemoveAnimBlockRef(GetAnimationBlockIndex
    /// (name))`; then +0x6E = 0.
    #[hook(addr = 0x682370, conv = thiscall, name = "CTaskComplexPartner::RemoveStreamedAnims", expect = "55 8B E9 8A 45 6E")]
    pub fn remove_streamed_anims(self) {
        if self.required_anims_streamed_in().read_raw() == 0 {
            return;
        }
        if rd::<u8>(self.ptr(), 0x5E) != g::<u8>(0x858B54).read() {
            let i = anim_get_block_index(self.ptr().byte_add(0x5E));
            anim_remove_block_ref(i as u32);
        }
        self.required_anims_streamed_in().write_raw(0);
    }
}

// ======================================================================================================
// CTaskComplexBeInCouple
// ======================================================================================================

impl TaskComplexBeInCouple {
    /// `AbortArmIK(ped)` then null (0x684CE6 / 0x684CEB).
    fn couple_fail(self, ped: Ped) -> GPtr<u8> {
        be_in_couple_abort_arm_ik(self.into(), ped.into());
        GPtr::NULL
    }
}

#[hook]
impl TaskComplexBeInCouple {
    /// `CTaskComplexBeInCouple::ControlSubTask(CPed*)` (0x684930, `ret 4`). Fails (`AbortArmIK`, null) unless the
    /// partner (+0x10) is alive and runs a couple task (0x4BF) of the opposite role whose partner is `ped`. A follower
    /// sets its walk-alongside (0x4B8) side offset (+0x14 = (side == 2 ? -1.05 : 1.05, 0, 0)). Fails when the squared
    /// 2D distance exceeds `m_giveUpDist`^2 or either active couple task is missing. A leader further than 2 m
    /// (dist^2 > 4.0) aborts the arm IK and, unless it already has a wait-for-ped task (0x4BD), returns a new
    /// `CTaskComplexWaitForPed(partner, 0.75f, 20000, false)` (null without aborting when the pool is full). Hand holding
    /// (+0x15) points the arm of the partner's side at the midpoint (dist^2 < 2.25, else abort); looking at each other
    /// (+0x16) starts a 2000..4000 ms look-at for each of the two peds that is not looking already, with a 20% roll
    /// (`GetRandomNumberInRange(0, 100) > 80`, then the time draw). Returns the sub-task.
    #[hook(addr = 0x684930, conv = thiscall, name = "CTaskComplexBeInCouple::ControlSubTask", expect = "6A FF 64 A1 00 00 00 00")]
    pub fn control_sub_task(self, ped: Ped) -> GPtr<u8> {
        let partner = || self.partner().get();
        if partner().is_null() || ped_is_alive(partner().into()) as u8 == 0 {
            return self.couple_fail(ped);
        }
        let t = intel_find_task_by_type(rd::<GPtr<u8>>(partner().into(), 0x47C), 0x4BF);
        let role_ok = if self.is_leader().read_raw() != 0 {
            !t.is_null() && rd::<u8>(t, 0x14) == 0
        } else {
            !t.is_null() && rd::<u8>(t, 0x14) != 0
        };
        if !role_ok || rd::<GPtr<u8>>(t, 0x10) != ped.ptr() {
            return self.couple_fail(ped);
        }
        let mine = GPtr::<u8>::from(TaskManager::from(task_mgr(ped)).find_active_task_by_type(0x4BF));
        let theirs = GPtr::<u8>::from(TaskManager::from(task_mgr(partner())).find_active_task_by_type(0x4BF));
        let side = be_in_couple_get_side(self.into(), ped);
        if self.is_leader().read_raw() == 0 {
            let w = intel_find_task_by_type(ped.intelligence().read(), 0x4B8);
            if !w.is_null() {
                wr::<u32>(w, 0x14, if side == 2 { 0xBF86_6666 } else { 0x3F86_6666 });
                wr::<u32>(w, 0x18, 0);
                wr::<u32>(w, 0x1C, 0);
            }
        }
        let q = ent_pos(ped.into());
        let p = ent_pos(partner().into());
        let dy = x(rd::<f32>(p, 4)).fsub_m(rd::<f32>(q, 4));
        let dx = x(rd::<f32>(p, 0)).fsub_m(rd::<f32>(q, 0));
        let dx_f = f32_of(dx);
        let dy_f = f32_of(dy);
        let dist_sq = f32_of(dy.fmul_m(dy_f).fadd(x(dx_f).fmul_m(dx_f)));
        let give_up = x(self.give_up_dist().read());
        if !x(dist_sq).fcom(give_up.fmul(give_up)).test_any(0x41) {
            return self.couple_fail(ped);
        }
        if mine.is_null() || theirs.is_null() {
            return self.couple_fail(ped);
        }
        if !x(dist_sq).fcom(x(FOUR.get())).test_any(0x41) && self.is_leader().read_raw() != 0 {
            be_in_couple_abort_arm_ik(self.into(), ped.into());
            if intel_find_task_by_type(ped.intelligence().read(), 0x4BD).is_null() {
                let w = task_new(0x2C);
                if w.is_null() {
                    return GPtr::NULL;
                }
                return wait_for_ped_ctor(w, partner(), 0x3F40_0000, 20000, 0);
            }
        }
        if self.hold_hands().read_raw() != 0 {
            let mut mid = [
                f32_of(x(dx_f).fmul_m(HALF.get())),
                f32_of(x(dy_f).fmul_m(HALF.get())),
                0.0f32,
            ];
            let mut hand = [0u32; 3];
            vector_add(slot(&mut hand), ent_pos(ped.into()), slot(&mut mid));
            if x(dist_sq).fcom(x(TWO_POINT_25.get())).test_parity(0x5) {
                be_in_couple_abort_arm_ik(self.into(), ped.into());
            } else {
                if side != i32::from(self.prev_side().read() as u8) {
                    be_in_couple_abort_arm_ik(self.into(), ped.into());
                }
                let arm = match side {
                    2 => Some(0),
                    1 => Some(1),
                    _ => None,
                };
                if let Some(arm) = arm {
                    ik_point_arm(
                        ik_man(),
                        0x870848,
                        arm,
                        ped.into(),
                        GPtr::NULL,
                        -1,
                        slot(&mut hand),
                        0x3F00_0000,
                        0xFA,
                        0x41F0_0000,
                    );
                    self.prev_side().write((side as u8) as i8);
                }
            }
        }
        if self.look_at_each_other().read_raw() != 0 {
            if ik_is_looking(ik_man(), ped.into()) == 0 && general_random_int_in_range(0, 100) > 0x50 {
                let time = general_random_int_in_range(2000, 4000);
                ik_look_at(ik_man(), GPtr::from_addr(0x870838), ped.into(), partner().into(), (time as u32) as i32, 5, GPtr::NULL, 0, f32::from_bits(0x3E80_0000), 0x1F4, 3, 0);
            }
            if ik_is_looking(ik_man(), partner().into()) == 0 && general_random_int_in_range(0, 100) > 0x50 {
                let time = general_random_int_in_range(2000, 4000);
                ik_look_at(ik_man(), GPtr::from_addr(0x870838), partner().into(), ped.into(), (time as u32) as i32, 5, GPtr::NULL, 0, f32::from_bits(0x3E80_0000), 0x1F4, 3, 0);
            }
        }
        self.sub_task().read().into()
    }
}

// ======================================================================================================
// CTaskComplexPartnerDeal / Greet / Chat / Shove
// ======================================================================================================

/// The anim block name "gangs" (6 bytes from 0x86F92C: a dword and a word) into +0x5E.
fn copy_gangs_block_name(this: GPtr<u8>) {
    wr::<u32>(this, 0x5E, STR_GANGS.get());
    wr::<u16>(this, 0x62, g::<u16>(0x86F930).read());
}

#[hook]
impl TaskComplexPartnerDeal {
    /// `CTaskComplexPartnerDeal::Constructor(const char* name, CPed* partner, bool lead, float distance, CVector point (by
    /// value))` (0x684190, `ret 0x1C`): `CTaskComplexPartner(name, partner, lead, distance, true, 1, point)` through
    /// 0x681E70, vtable 0x870754, task id 0x4B2, anim block "gangs".
    #[hook(addr = 0x684190, conv = thiscall, name = "CTaskComplexPartnerDeal::Constructor", expect = "8B 54 24 18 56")]
    #[allow(clippy::too_many_arguments)]
    pub fn constructor(self, name: GPtr<u8>, partner: GPtr<u8>, lead: u32, dist: u32, vx: u32, vy: u32, vz: u32) -> GPtr<u8> {
        partner_ctor_orig(self.into(), name, partner, lead, dist, 1, 1, vx, vy, vz);
        self.vtable().write(0x870754);
        self.task_id().write(0x4B2);
        copy_gangs_block_name(self.into());
        self.into()
    }
}

#[hook]
impl TaskComplexPartnerGreet {
    /// `CTaskComplexPartnerGreet::Constructor(const char* name, CPed* partner, bool lead, float distance, int32 greetType,
    /// CVector point (by value))` (0x684210, `ret 0x20`): `CTaskComplexPartner(name, partner, lead, distance, true, 1,
    /// point)`, +0x74 = greetType, vtable 0x87078C, task id 0x4B3, anim block "gangs".
    #[hook(addr = 0x684210, conv = thiscall, name = "CTaskComplexPartnerGreet::Constructor", expect = "8B 54 24 1C 56")]
    #[allow(clippy::too_many_arguments)]
    pub fn constructor(self, name: GPtr<u8>, partner: GPtr<u8>, lead: u32, dist: u32, kind: u32, vx: u32, vy: u32, vz: u32) -> GPtr<u8> {
        partner_ctor_orig(self.into(), name, partner, lead, dist, 1, 1, vx, vy, vz);
        self.hand_shake_type().write(kind as i32);
        self.vtable().write(0x87078C);
        self.task_id().write(0x4B3);
        copy_gangs_block_name(self.into());
        self.into()
    }
}

#[hook]
impl TaskComplexPartnerShove {
    /// `CTaskComplexPartnerShove::Constructor(const char* name, CPed* partner, bool lead, float distance, int8
    /// updateDirection, CVector point (by value))` (0x6846F0, `ret 0x20`): `CTaskComplexPartner(name, partner, lead,
    /// distance, false, updateDirection, point)`, +0x5B = updateDirection (byte), vtable 0x870800, task id 0x4B9.
    #[hook(addr = 0x6846F0, conv = thiscall, name = "CTaskComplexPartnerShove::Constructor", expect = "8B 54 24 1C 53")]
    #[allow(clippy::too_many_arguments)]
    pub fn constructor(self, name: GPtr<u8>, partner: GPtr<u8>, lead: u32, dist: u32, upd: u32, vx: u32, vy: u32, vz: u32) -> GPtr<u8> {
        partner_ctor_orig(self.into(), name, partner, lead, dist, 0, upd, vx, vy, vz);
        self.update_direction_count().write((upd as u8) as i8);
        self.vtable().write(0x870800);
        self.task_id().write(0x4B9);
        self.into()
    }
}

#[hook]
impl TaskComplexPartnerGreet {
    /// `CTaskComplexPartnerGreet::Clone()` (0x684DA0): `new(0x78)`, `CTaskComplexPartnerGreet(+0x14, partner, lead
    /// (zero-extended byte), distance, +0x74, point)` through 0x684210, or null.
    #[hook(addr = 0x684DA0, conv = thiscall, name = "CTaskComplexPartnerGreet::Clone", expect = "6A FF 68 8B 6A 84 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let p = task_new(0x78);
        if p.is_null() {
            return GPtr::NULL;
        }
        partner_greet_ctor_orig(
            p,
            self.ptr().byte_add(0x14),
            self.partner().read().into(),
            u32::from(self.lead_speaker().read_raw()),
            self.distance_multiplier().read().to_bits(),
            self.hand_shake_type().read() as u32,
            self.point().x().read().to_bits(),
            self.point().y().read().to_bits(),
            self.point().z().read().to_bits(),
        )
    }
}

#[hook]
impl TaskComplexPartnerChat {
    /// `CTaskComplexPartnerChat::Clone()` (0x684E30): `new(0x78)`, `CTaskComplexPartnerChat(+0x14, partner, lead
    /// (zero-extended), distance, +0x5B (sign-extended), +0x74, +0x75 (zero-extended), point)` through 0x684290, or null.
    #[hook(addr = 0x684E30, conv = thiscall, name = "CTaskComplexPartnerChat::Clone", expect = "6A FF 68 AB 6A 84 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let p = task_new(0x78);
        if p.is_null() {
            return GPtr::NULL;
        }
        partner_chat_ctor_orig(
            p,
            self.ptr().byte_add(0x14),
            self.partner().read().into(),
            u32::from(self.lead_speaker().read_raw()),
            self.distance_multiplier().read().to_bits(),
            (i32::from(self.update_direction_count().read()) as u32) as i32,
            u32::from(self.conversation_enabled().read_raw()),
            u32::from(self.field_75().read() as u8),
            self.point().x().read().to_bits(),
            self.point().y().read().to_bits(),
            self.point().z().read().to_bits(),
        )
    }
}

#[hook]
impl TaskComplexPartnerShove {
    /// `CTaskComplexPartnerShove::Clone()` (0x684ED0): `new(0x74)`, `CTaskComplexPartnerShove(+0x14, partner, lead
    /// (zero-extended), distance, +0x5B (sign-extended), point)` through 0x6846F0, or null.
    #[hook(addr = 0x684ED0, conv = thiscall, name = "CTaskComplexPartnerShove::Clone", expect = "6A FF 68 CB 6A 84 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let p = task_new(0x74);
        if p.is_null() {
            return GPtr::NULL;
        }
        partner_shove_ctor_orig(
            p,
            self.ptr().byte_add(0x14),
            self.partner().read().into(),
            u32::from(self.lead_speaker().read_raw()),
            self.distance_multiplier().read().to_bits(),
            i32::from(self.update_direction_count().read()) as u32,
            self.point().x().read().to_bits(),
            self.point().y().read().to_bits(),
            self.point().z().read().to_bits(),
        )
    }
}

#[hook]
impl TaskComplexPartnerGreet {
    /// `CTaskComplexPartnerGreet::StreamRequiredAnims()` (0x6825B0). Not yet referenced (+0x6E clear): when
    /// `ShouldLoadGangAnims()`, a loaded block (`ms_aAnimBlocks[i].bLoaded`, byte 0xB5D4B0 + 0x20 i, == 1) is referenced
    /// (+0x6E = 1), else `RequestModel(i + 0x63E7, 8)`. Referenced: when the gang anims are no longer wanted the block
    /// is released and +0x6E cleared.
    #[hook(addr = 0x6825B0, conv = thiscall, name = "CTaskComplexPartnerGreet::StreamRequiredAnims", expect = "56 8B F1 8A 46 6E")]
    pub fn stream_required_anims(self) {
        if self.required_anims_streamed_in().read_raw() == 0 {
            if should_load_gang_anims() == 0 {
                return;
            }
            let i = anim_get_block_index(self.ptr().byte_add(0x5E));
            let loaded = g::<u8>(((i as u32) << 5).wrapping_add(0xB5D4B0) as usize).read();
            if loaded != 1 {
                streaming_request_model(i.wrapping_add(0x63E7), 8);
                return;
            }
            anim_add_block_ref(i);
            self.required_anims_streamed_in().write_raw(1);
        } else {
            if should_load_gang_anims() != 0 {
                return;
            }
            let i = anim_get_block_index(self.ptr().byte_add(0x5E));
            anim_remove_block_ref(i as u32);
            self.required_anims_streamed_in().write_raw(0);
        }
    }
}

#[hook]
impl TaskComplexPartnerDeal {
    /// `CTaskComplexPartnerDeal::GetPartnerSequence()` (0x682440). A new sequence of a turn-to-face (partner,
    /// [0x86FC7C], 0.02f) and a `CTaskSimpleRunAnim(0x34, lead ? 0x11F : 0x120, 4.0f, false)`; failed allocations add
    /// null tasks.
    #[hook(addr = 0x682440, conv = thiscall, name = "CTaskComplexPartnerDeal::GetPartnerSequence", expect = "6A FF 68 47 65 84 00")]
    pub fn get_partner_sequence(self) -> GPtr<u8> {
        let seq = new_sequence();
        let anim = if self.lead_speaker().read_raw() != 0 { 0x11F } else { 0x120 };
        sequence_add_task(seq, new_turn_to_face(self.into(), 0x3CA3_D70A));
        sequence_add_task(seq, new_run_anim(0x34, anim));
        seq
    }
}

#[hook]
impl TaskComplexPartnerGreet {
    /// `CTaskComplexPartnerGreet::GetPartnerSequence()` (0x682630). A new sequence: turn-to-face (partner, [0x86FC7C],
    /// 0.001f); the greeting anim of type +0x74 (0..5: `CTaskSimpleRunAnim(0x34, 0x121 / 0x122 / lead ? 0x123 : 0x124 /
    /// 0x125 / 0x126 / 0x127)`, other types add nothing). Four times `3000 - _ftol(rand16 / 32768 * [0x87069C])`
    /// (r1..r4, rand at 0x682870, 0x68289A, 0x6828C4, 0x6828F2) and `rand() < 0x3FFF` (0x682920). Lead: hand signal,
    /// stand-still 1000, stand-still r1, timed anim r2; follower: stand-still 1000, hand signal, timed anim r1,
    /// stand-still r2; then, on the last roll, stand-still r3 and `CTaskSimpleChat(r4)`.
    #[hook(addr = 0x682630, conv = thiscall, name = "CTaskComplexPartnerGreet::GetPartnerSequence", expect = "6A FF 68 47 66 84 00")]
    pub fn get_partner_sequence(self) -> GPtr<u8> {
        let seq = new_sequence();
        sequence_add_task(seq, new_turn_to_face(self.into(), 0x3A83_126F));
        let anim = match self.hand_shake_type().read() {
            0 => Some(0x121),
            1 => Some(0x122),
            2 => Some(if self.lead_speaker().read_raw() != 0 { 0x123 } else { 0x124 }),
            3 => Some(0x125),
            4 => Some(0x126),
            5 => Some(0x127),
            _ => None,
        };
        if let Some(anim) = anim {
            sequence_add_task(seq, new_run_anim(0x34, anim));
        }
        let r1 = 3000i32.wrapping_sub(rand_scaled(0x682870, 0x87069C));
        let r2 = 3000i32.wrapping_sub(rand_scaled(0x68289A, 0x87069C));
        let r3 = 3000i32.wrapping_sub(rand_scaled(0x6828C4, 0x87069C));
        let r4 = 3000i32.wrapping_sub(rand_scaled(0x6828F2, 0x87069C));
        let chat = at_site(0x682920, rand) < 0x3FFF;
        if self.lead_speaker().read_raw() != 0 {
            sequence_add_task(seq, new_hand_signal());
            sequence_add_task(seq, new_stand_still(1000));
            sequence_add_task(seq, new_stand_still(r1));
            sequence_add_task(seq, new_timed_anim(r2 as u32));
        } else {
            sequence_add_task(seq, new_stand_still(1000));
            sequence_add_task(seq, new_hand_signal());
            sequence_add_task(seq, new_timed_anim(r1 as u32));
            sequence_add_task(seq, new_stand_still(r2));
        }
        if chat {
            sequence_add_task(seq, new_stand_still(r3));
            sequence_add_task(seq, new_simple_chat(r4 as u32));
        }
        seq
    }
}

#[hook]
impl TaskComplexPartnerChat {
    /// `CTaskComplexPartnerChat::GetPartnerSequence()` (0x684380). A new sequence: turn-to-face (partner, [0x86FC7C],
    /// 0.001f); `h = _ftol(((int)+0x5B << 4) + p.z + p.y + p.x) & 0x7F` (point +0x40), `f = h * [0x858B88]`,
    /// `t1 = _ftol(f * [0x859A94] + [0x8707FC])`, `t2 = _ftol((float)([0x858624] - f) * [0x859A94] + [0x8707FC])`. A
    /// follower copies the partner chat task's +0x74 (no null check). With +0x74: the low words of t2 (lead) / t1
    /// (follower) are replaced by the conversation words at 0xB613F8 / 0xB613FA - 4 * +0x5B, +0x5B is reset when
    /// `3 - +0x5B == [0xB613E8]` (i16), and two `CTaskComplexChat(1 / 0, partner, +0x5B, t2)` (lead) or `(0 / 1, ...,
    /// t1)` (follower) are added. Without: lead `CTaskSimpleChat(t1)`, stand-still t2; follower stand-still t1,
    /// `CTaskSimpleChat(t2)`.
    #[hook(addr = 0x684380, conv = thiscall, name = "CTaskComplexPartnerChat::GetPartnerSequence", expect = "6A FF 68 0E 6A 84 00")]
    pub fn get_partner_sequence(self) -> GPtr<u8> {
        let seq = new_sequence();
        sequence_add_task(seq, new_turn_to_face(self.into(), 0x3A83_126F));
        let upd = i32::from(self.update_direction_count().read()) << 4;
        let h = ftol32(
            xi(upd)
                .fadd_m(self.point().z().read())
                .fadd_m(self.point().y().read())
                .fadd_m(self.point().x().read()),
        ) & 0x7F;
        let f = xi(h).fmul_m(ONE_OVER_128.get());
        let a = f32_of(x(ONE.get()).fsub(f));
        let mut t1 = ftol32(f.fmul_m(THREE_THOUSAND.get()).fadd_m(THREE_THOUSAND_FIVE_HUNDRED.get())) as u32;
        let mut t2 = ftol32(x(a).fmul_m(THREE_THOUSAND.get()).fadd_m(THREE_THOUSAND_FIVE_HUNDRED.get())) as u32;
        if self.lead_speaker().read_raw() == 0 {
            let pt = intel_find_task_by_type(self.partner().get().intelligence().read(), 0x4B4);
            self.conversation_enabled().write_raw(rd::<u8>(pt, 0x74));
        }
        if self.conversation_enabled().read_raw() != 0 {
            let idx = i32::from(self.update_direction_count().read());
            let off = idx.wrapping_mul(4) as u32;
            let w2 = g::<u16>(0xB613F8u32.wrapping_sub(off) as usize).read();
            let w1 = g::<u16>(0xB613FAu32.wrapping_sub(off) as usize).read();
            t2 = (t2 & 0xFFFF_0000) | u32::from(w2);
            t1 = (t1 & 0xFFFF_0000) | u32::from(w1);
            if 3i32.wrapping_sub(idx) == i32::from(CONVERSATION_LENGTH.ptr().cast::<i16>().read()) {
                self.update_direction_count().write(0);
            }
            let new_chat = |a: u32, time: u32| {
                let p = task_new(0x20);
                if p.is_null() {
                    return GPtr::NULL;
                }
                complex_chat_ctor(p, a as u8, self.partner().read().into(), i32::from(self.update_direction_count().read()), time as i16)
            };
            if self.lead_speaker().read_raw() != 0 {
                sequence_add_task(seq, new_chat(1, t2));
                sequence_add_task(seq, new_chat(0, t2));
            } else {
                sequence_add_task(seq, new_chat(0, t1));
                sequence_add_task(seq, new_chat(1, t1));
            }
        } else if self.lead_speaker().read_raw() != 0 {
            sequence_add_task(seq, new_simple_chat(t1));
            sequence_add_task(seq, new_stand_still(t2 as i32));
        } else {
            sequence_add_task(seq, new_stand_still(t1 as i32));
            sequence_add_task(seq, new_simple_chat(t2));
        }
        seq
    }
}

#[hook]
impl TaskComplexPartnerShove {
    /// `CTaskComplexPartnerShove::GetPartnerSequence()` (0x683120). A new sequence of a turn-to-face (partner,
    /// [0x86FC7C], 0.001f) and a `CTaskSimpleRunAnim(0, lead ? 0xA4 : 0x8E, 4.0f, false)`.
    #[hook(addr = 0x683120, conv = thiscall, name = "CTaskComplexPartnerShove::GetPartnerSequence", expect = "6A FF 68 3C 67 84 00")]
    pub fn get_partner_sequence(self) -> GPtr<u8> {
        let seq = new_sequence();
        sequence_add_task(seq, new_turn_to_face(self.into(), 0x3A83_126F));
        let anim = if self.lead_speaker().read_raw() != 0 { 0xA4 } else { 0x8E };
        sequence_add_task(seq, new_run_anim(0, anim));
        seq
    }
}

// ======================================================================================================
// CTaskComplexUsePairedAttractor / CTaskComplexAttractorPartnerWait / CTaskComplexUseAttractorPartner
// ======================================================================================================

/// `CTaskComplexUsePairedAttractor::SetPartnership(CPed* partner, bool lead, pair*)` (0x6331F0, `ret 0xC`): +0x10 =
/// partner (registered without a null check), +0x14 = lead (byte), +0x18 = pair.
#[hook(addr = 0x6331F0, conv = thiscall, name = "CTaskComplexUsePairedAttractor::SetPartnership", expect = "56 8B F1 8B 4C 24 08")]
pub fn paired_attractor_set_partnership(this: GPtr<u8>, partner: GPtr<u8>, lead: u32, pair: u32) {
    let task_complex_use_paired_attractor = TaskComplexUsePairedAttractor::from(this);
    task_complex_use_paired_attractor.partner().set_raw(partner);
    entity_register_reference(partner.into(), this.byte_add(0x10));
    task_complex_use_paired_attractor.is_leader().write_raw(lead as u8);
    task_complex_use_paired_attractor.current_fx_pair().bits().write(pair);
}

/// `CTaskComplexUsePairedAttractor::ClearPartnership()` (0x633220): the partner reference is cleaned up and cleared
/// when set; +0x14 = 0, +0x18 = 0.
#[hook(addr = 0x633220, conv = thiscall, name = "CTaskComplexUsePairedAttractor::ClearPartnership", expect = "53 56 8B F1 8B 4E 10")]
pub fn paired_attractor_clear_partnership(this: GPtr<u8>) {
    let task_complex_use_paired_attractor = TaskComplexUsePairedAttractor::from(this);
    let partner = GPtr::<u8>::from(task_complex_use_paired_attractor.partner().read());
    if !partner.is_null() {
        entity_clean_up_old_reference(partner.into(), this.byte_add(0x10));
        task_complex_use_paired_attractor.partner().clear();
    }
    task_complex_use_paired_attractor.is_leader().write_raw(0);
    task_complex_use_paired_attractor.current_fx_pair().clear();
}

/// `CTaskComplexUsePairedAttractor::SeekPartnership(CPed*)` (0x638AE0, `ret 4`). The effect pairs of the attractor's
/// effect (+0xC, its +4); with a positive count, for i = 0..3 the pair `(+0x1C + i + 4) % 4` (signed) whose two
/// effect ids are not -1: the ped using the second effect (`0xC3AB00 + 0x40 * id`) that runs a paired-attractor task
/// (0xF6) without a partner, while this one has none either, becomes the partner (+0x1C = index; this task leads,
/// the other one follows with `ped`).
#[hook(addr = 0x638AE0, conv = thiscall, name = "CTaskComplexUsePairedAttractor::SeekPartnership", expect = "83 EC 0C 56 8B F1")]
pub fn paired_attractor_seek_partnership(this: GPtr<u8>, ped: Ped) {
    let task_complex_use_paired_attractor = TaskComplexUsePairedAttractor::from(this);
    let pairs = scripted_2d_effects_get_effect_pairs(task_complex_use_paired_attractor.attractor().get().fx().read());
    if rd::<i32>(pairs, 0) <= 0 {
        return;
    }
    for i in 0..4i32 {
        let idx = task_complex_use_paired_attractor.partner_progress().read().wrapping_add(i).wrapping_add(4).wrapping_rem(4);
        let pair = pairs.byte_add(idx as isize * 0x24 + 4);
        if rd::<i32>(pair, 0) == -1 {
            continue;
        }
        let id = rd::<i32>(pair, 0x10);
        if id == -1 {
            continue;
        }
        let effect = ((id as u32) << 6).wrapping_add(0xC3AB00);
        let other = attractor_manager_get_ped_using_effect(get_ped_attractor_manager(), GPtr::from_addr(effect as usize), 0);
        if other.is_null() {
            continue;
        }
        let t = GPtr::<u8>::from(TaskManager::from(task_mgr(Ped::from(other))).find_active_task_by_type(0xF6));
        if t.is_null() || !rd::<GPtr<u8>>(t, 0x10).is_null() || !GPtr::<u8>::from(task_complex_use_paired_attractor.partner().read()).is_null() {
            continue;
        }
        task_complex_use_paired_attractor.partner_progress().write(idx);
        paired_set_partnership(this, other, 1, pair);
        paired_set_partnership(t, ped.into(), 0, pair);
    }
}

/// The shared `Clone` body of 0x636CF0 / 0x636D60: `new(0x14)`, `CTaskComplex`, +0x10 and +0xC (byte) copied (read
/// before the base constructor), the vtable, or null.
fn attractor_partner_clone(this: GPtr<u8>, vtbl: u32) -> GPtr<u8> {
    let p = task_new(0x14);
    if p.is_null() {
        return GPtr::NULL;
    }
    let lead = rd::<u8>(this, 0xC);
    let pair = rd::<u32>(this, 0x10);
    task_complex_ctor(p.addr() as u32);
    wr::<u32>(p, 0x10, pair);
    wr::<u8>(p, 0xC, lead);
    wr::<u32>(p, 0, vtbl);
    p
}

#[hook]
impl TaskComplexAttractorPartnerWait {
    /// `CTaskComplexAttractorPartnerWait::Clone()` (0x636CF0): vtable 0x86E284.
    #[hook(addr = 0x636CF0, conv = thiscall, name = "CTaskComplexAttractorPartnerWait::Clone", expect = "6A FF 68 BB 0E 84 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        attractor_partner_clone(self.into(), 0x86E284)
    }
}

/// `CTaskComplexUseAttractorPartner::Clone()` (0x636D60): vtable 0x86E2B0.
#[hook(addr = 0x636D60, conv = thiscall, name = "CTaskComplexUseAttractorPartner::Clone", expect = "6A FF 68 DB 0E 84 00")]
pub fn use_attractor_partner_clone(this: GPtr<u8>) -> GPtr<u8> {
    attractor_partner_clone(this, 0x86E2B0)
}

/// The shared `CreateFirstSubTask` body of 0x638F20 / 0x638FF0: the sequence index of the pair (+0x10) at `lead_off`
/// (lead, +0xC) or `follow_off`; a new inlined `CTaskComplexUseSequence(index)` (0x1C bytes, vtable 0x86E518, +0x10 =
/// 0, +0x14 = -1, +0x18 = 0) that increments the sequence's reference count (0xC178F0 + 0x40 * index, +0x3C), or
/// null.
fn attractor_partner_use_sequence(this: GPtr<u8>, lead_off: isize, follow_off: isize) -> GPtr<u8> {
    let pair = rd::<GPtr<u8>>(this, 0x10);
    let idx = if rd::<u8>(this, 0xC) != 0 { rd::<u32>(pair, lead_off) } else { rd::<u32>(pair, follow_off) };
    let p = task_new(0x1C);
    if p.is_null() {
        return GPtr::NULL;
    }
    task_complex_ctor(p.addr() as u32);
    wr::<u32>(p, 0xC, idx);
    let s = GPtr::<u8>::from_addr((idx << 6).wrapping_add(0xC178F0) as usize);
    wr::<u32>(p, 0, 0x86E518);
    wr::<u32>(p, 0x10, 0);
    wr::<u32>(p, 0x14, 0xFFFF_FFFF);
    wr::<u32>(p, 0x18, 0);
    wr::<u32>(s, 0x3C, rd::<u32>(s, 0x3C).wrapping_add(1));
    p
}

#[hook]
impl TaskComplexAttractorPartnerWait {
    /// `CTaskComplexAttractorPartnerWait::CreateFirstSubTask(CPed*)` (0x638F20, `ret 4`): sequence index pair +4 (lead)
    /// or +0x14.
    #[hook(addr = 0x638F20, conv = thiscall, name = "CTaskComplexAttractorPartnerWait::CreateFirstSubTask", expect = "6A FF 68 4B 12 84 00")]
    pub fn create_first_sub_task(self, _ped: GPtr<u8>) -> GPtr<u8> {
        attractor_partner_use_sequence(self.into(), 4, 0x14)
    }
}

/// `CTaskComplexUseAttractorPartner::CreateFirstSubTask(CPed*)` (0x638FF0, `ret 4`): sequence index pair +8 (lead)
/// or +0x18.
#[hook(addr = 0x638FF0, conv = thiscall, name = "CTaskComplexUseAttractorPartner::CreateFirstSubTask", expect = "6A FF 68 6B 12 84 00")]
pub fn use_attractor_partner_create_first_sub_task(this: GPtr<u8>, _ped: GPtr<u8>) -> GPtr<u8> {
    attractor_partner_use_sequence(this, 8, 0x18)
}

// ======================================================================================================
// Wander tasks
// ======================================================================================================

/// `CTaskComplexWanderFlee::Destructor` (0x65B370): `vtbl = 0x86F690`, then the `CTaskComplexWander` destructor
/// 0x669D20 (tail jump).
#[hook(addr = 0x65B370, conv = thiscall, name = "CTaskComplexWanderFlee::Destructor", expect = "C7 01 90 F6 86 00")]
pub fn wander_flee_dtor(this: GPtr<u8>) {
    let task_complex_wander_flee = TaskComplexWanderFlee::from(this);
    task_complex_wander_flee.vtable().write(0x86F690);
    crate::dtors::dtor_669d20(this);
}

impl TaskComplexWander {
    /// `(dz*dz + dy*dy) + dx*dx` from the position of path node (`area` word at `this+off`, node word at `this+off+2`)
    /// to the ped, or None when the area is 0xFFFF or not loaded (`ThePaths.m_pPathNodes`, 0x96F854).
    fn node_dist_sq(self, off: isize, ped: Ped) -> Option<X87> {
        let area = rd::<u16>(self.ptr(), off);
        if area == 0xFFFF {
            return None;
        }
        let nodes = g::<u32>(0x96F854 + usize::from(area) * 4).read();
        if nodes == 0 {
            return None;
        }
        let pp = ent_pos(ped.into());
        let node = u32::from(rd::<u16>(self.ptr(), off + 2)).wrapping_mul(0x1C).wrapping_add(nodes);
        let mut out = [0u32; 3];
        let np = GPtr::<f32>::cast::<u8>(path_node_get_position(GPtr::from_addr(node as usize), GPtr::<u8>::cast::<f32>(slot(&mut out))));
        let dx = x(rd::<f32>(np, 0)).fsub_m(rd::<f32>(pp, 0));
        let dy = x(rd::<f32>(np, 4)).fsub_m(rd::<f32>(pp, 4));
        let dz = x(rd::<f32>(np, 8)).fsub_m(rd::<f32>(pp, 8));
        Some(dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)))
    }
}

#[hook]
impl TaskComplexWander {
    /// `CTaskComplexWander::GetDistSqOfClosestPathNodeToPed(CPed*)` (0x669FF0, `ret 4`, ST0). `dNext` (node +0x1C/+0x1E,
    /// stored f32, 999999.0f without a node), `dLast` (node +0x18/+0x1A, kept on the x87 stack, [0x86FEC0] without a
    /// node); returns dLast only when strictly smaller (`test ah,5; jnp`), else dNext.
    #[hook(addr = 0x669FF0, conv = thiscall, name = "CTaskComplexWander::GetDistSqOfClosestPathNodeToPed", expect = "83 EC 0C 53 8B 5C 24 14")]
    pub fn get_dist_sq_of_closest_path_node_to_ped(self, ped: Ped) -> X87 {
        let next = self.node_dist_sq(0x1C, ped).map_or(f32::from_bits(0x4974_23F0), f32_of);
        let last = self.node_dist_sq(0x18, ped).unwrap_or_else(|| x(NINE_HUNDRED_NINETY_NINE_THOUSAND_NINE_HUNDRED_NINETY_NINE.get()));
        if !last.fcom(x(next)).test_parity(0x5) {
            last
        } else {
            x(next)
        }
    }
}

#[hook]
impl TaskComplexAvoidOtherPedWhileWandering {
    /// `CTaskComplexAvoidOtherPedWhileWandering::Clone()` (0x66D050): `new(0x60)`, `Constructor(+0xC, &+0x1C, +0x58)`
    /// through 0x66A100; flag bit 2 of +0x5C is copied by OR (also into a null result when the pool is full: original
    /// behaviour, kept).
    #[hook(addr = 0x66D050, conv = thiscall, name = "CTaskComplexAvoidOtherPedWhileWandering::Clone", expect = "6A FF 68 0B 54 84 00")]
    pub fn clone_task(self) -> GPtr<u8> {
        let p = task_new(0x60);
        let r = if p.is_null() {
            GPtr::NULL
        } else {
            avoid_other_ped_while_wandering_ctor(p, GPtr::<u8>::from(self.ped_to_avoid().read()), self.ptr().byte_add(0x1C), self.move_state().read() as u32)
        };
        if self.flags_5c().byte(0).read() & 4 != 0 {
            wr::<u8>(r, 0x5C, rd::<u8>(r, 0x5C) | 4);
        }
        r
    }
}

/// `CTaskComplexWanderCriminal::LookForCarsToSteal(CPed*)` (0x66B4F0, `ret 4`). The closest (strictly, `(dz*dz +
/// dy*dy) + dx*dx` against the stored f32 minimum from FLT_MAX) stealable vehicle (`IsVehicleStealable(v, ped)`) of
/// the ped's vehicle scanner (intel +0xE0, 16 slots). With one: +0x34 = now + 30000; `rand()` (0x66B5C7, unmasked)
/// * [0x858C7C] < [0x858CC4] adds a `CEventVehicleToSteal(vehicle)` (Rust local) to the ped's event group.
#[hook(addr = 0x66B4F0, conv = thiscall, name = "CTaskComplexWanderCriminal::LookForCarsToSteal", expect = "6A FF 68 F8 50 84 00")]
pub fn wander_criminal_look_for_cars_to_steal_port(this: GPtr<u8>, ped: Ped) {
    let task_complex_wander_criminal = TaskComplexWanderCriminal::from(this);
    let intel = PedIntelligence::from(ped.intelligence().read());
    let mut best = GPtr::<u8>::NULL;
    let mut min_d = f32::MAX;
    for i in 0..16isize {
        let v = GPtr::<u8>::from(intel.vehicle_scanner().entities().at(i as usize).read());
        if v.is_null() || car_enter_exit_is_vehicle_stealable(v, ped.into()) == 0 {
            continue;
        }
        let vp = ent_pos(v);
        let pp = ent_pos(ped.into());
        let dx = x(rd::<f32>(pp, 0)).fsub_m(rd::<f32>(vp, 0));
        let dy = x(rd::<f32>(pp, 4)).fsub_m(rd::<f32>(vp, 4));
        let dz = x(rd::<f32>(pp, 8)).fsub_m(rd::<f32>(vp, 8));
        let dist = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
        if !dist.fcom(x(min_d)).test_parity(0x5) {
            min_d = f32_of(dist);
            best = v;
        }
    }
    if best.is_null() {
        return;
    }
    task_complex_wander_criminal.min_next_scan_time().write(now().wrapping_add(30000));
    let r = at_site(0x66B5C7, rand);
    if xi(r).fmul_m(ONE_OVER_32767.get()).fcom(x(ONE_FIFTH.get())).test_parity(0x5) {
        return;
    }
    let mut ev = [0u32; 8];
    let ep = slot(&mut ev);
    event_vehicle_to_steal_ctor(ep, best);
    EventGroup::from(ped.intelligence().read().byte_add(0x68)).add(ep.into(), 0);
    event_vehicle_to_steal_dtor(ep);
}

/// `CTaskComplexWanderCriminal::ScanForStuff(CPed*)` (0x670350, `ret 4`). An unstarted timer (+0x28 start, +0x2C
/// interval, +0x30 started, +0x31 stopped) starts with 50 ms and +0x34 = now - `_ftol(rand16 / 32768 * [0x870110])`
/// (rand at 0x67037A); a stopped one restarts at now. When the interval has passed (unsigned) the timer restarts
/// (50 ms) and, once now >= +0x34 (unsigned), `LookForCarsToSteal(ped)` runs.
#[hook(addr = 0x670350, conv = thiscall, name = "CTaskComplexWanderCriminal::ScanForStuff", expect = "51 56 8B F1 8A 46 30")]
pub fn wander_criminal_scan_for_stuff(this: GPtr<u8>, ped: Ped) {
    let task_complex_wander_criminal = TaskComplexWanderCriminal::from(this);
    if task_complex_wander_criminal.task_timer().started().read_raw() == 0 {
        task_complex_wander_criminal.task_timer().start_time().write(now());
        task_complex_wander_criminal.task_timer().interval().write(0x32);
        task_complex_wander_criminal.task_timer().started().write_raw(1);
        let t0 = now();
        let k = rand_scaled(0x67037A, 0x870110);
        task_complex_wander_criminal.min_next_scan_time().write(t0.wrapping_sub(k as u32));
        if task_complex_wander_criminal.task_timer().started().read_raw() == 0 {
            return;
        }
    }
    if task_complex_wander_criminal.task_timer().stopped().read_raw() != 0 {
        task_complex_wander_criminal.task_timer().start_time().write(now());
        task_complex_wander_criminal.task_timer().stopped().write_raw(0);
    }
    let end = (task_complex_wander_criminal.task_timer().interval().read() as u32).wrapping_add(task_complex_wander_criminal.task_timer().start_time().read());
    let t = now();
    if t < end {
        return;
    }
    task_complex_wander_criminal.task_timer().start_time().write(t);
    task_complex_wander_criminal.task_timer().interval().write(0x32);
    task_complex_wander_criminal.task_timer().started().write_raw(1);
    if now() < task_complex_wander_criminal.min_next_scan_time().read() {
        return;
    }
    wander_criminal_look_for_cars_to_steal(this, ped);
}

/// `CTaskComplexWanderProstitute::ScanForStuff(CPed*)` (0x672700, `ret 4`). `CTaskComplexWanderStandard::ScanForStuff`,
/// then every 2000 ms (now > +0x38, unsigned): no cop (ped type 6) among the ped scanner's 16 entities; for each
/// player ped (+0x480) in a vehicle (+0x58C) whose last prostitute (player data +0xA8) is not `ped`: `r =
/// _ftol(rand16 / 32768 * [0x870184])` (rand at 0x6727AD), and when the vehicle's monetary value (handling +0xD8)
/// > r (unsigned), its speed^2 * 50^2 (`(sx*sx + sy*sy) + sz*sz`) < [0x86F848] and `IsTaskValid(ped, client)`, a
/// `CEventAcquaintancePed(client)` (Rust local) with vtable 0x86CA38 and task id 0x51D (+0xE) is added to the
/// ped's event group (the loop continues).
#[hook(addr = 0x672700, conv = thiscall, name = "CTaskComplexWanderProstitute::ScanForStuff", expect = "64 A1 00 00 00 00")]
pub fn wander_prostitute_scan_for_stuff(this: GPtr<u8>, ped: Ped) {
    let task_complex_wander_prostitute = TaskComplexWanderProstitute::from(this);
    TaskComplexWanderStandard::from(this).scan_for_stuff(ped);
    let t = now();
    if t <= task_complex_wander_prostitute.start_time_in_ms().read() {
        return;
    }
    task_complex_wander_prostitute.start_time_in_ms().write(t.wrapping_add(2000));
    let intel = PedIntelligence::from(ped.intelligence().read());
    let ents = intel_get_ped_entities(intel.into());
    for i in 0..16isize {
        let e = rd::<GPtr<u8>>(ents, i * 4);
        if !e.is_null() && rd::<i32>(e, 0x598) == 6 {
            return;
        }
    }
    for j in 0..16isize {
        let e = rd::<GPtr<u8>>(ents, j * 4);
        if e.is_null() {
            continue;
        }
        let pd = rd::<GPtr<u8>>(e, 0x480);
        if pd.is_null() || rd::<GPtr<u8>>(e, 0x58C).is_null() || rd::<GPtr<u8>>(pd, 0xA8) == ped.ptr() {
            continue;
        }
        let r = rand_scaled(0x6727AD, 0x870184) as u32;
        let veh = rd::<GPtr<u8>>(e, 0x58C);
        if rd::<u32>(Vehicle::from(veh).handling_data().read(), 0xD8) <= r {
            continue;
        }
        let k = FIFTY.get();
        let sz = x(Vehicle::from(veh).move_speed().z().read()).fmul_m(k);
        let sy = x(Vehicle::from(veh).move_speed().y().read()).fmul_m(k);
        let sx = x(Vehicle::from(veh).move_speed().x().read()).fmul_m(k);
        let s = sx.fmul(sx).fadd(sy.fmul(sy)).fadd(sz.fmul(sz));
        if s.fcom(x(FOUR_AT_86F848.get())).test_parity(0x5) {
            continue;
        }
        if prostitute_solicit_is_task_valid(ped.into(), e) == 0 {
            continue;
        }
        let mut ev = [0u32; 8];
        let ep = slot(&mut ev);
        event_acquaintance_ped_ctor(ep.addr() as u32, e.addr() as u32);
        wr::<u32>(ep, 0, 0x86CA38);
        wr::<u16>(ep, 0xE, 0x51D);
        EventGroup::from(intel.ptr().byte_add(0x68)).add(ep.into(), 0);
        wr::<u32>(ep, 0, 0x86CA38);
        event_acquaintance_ped_dtor(ep.cast::<u32>());
    }
}

/// `CTaskComplexWaitForPed::CTaskComplexWaitForPed(CPed* ped, float f, int32 time, bool b)` (`FUN_00683340`, thiscall,
/// `ret 0x10`): `CTaskComplex` base, vtable 0x8706F8, +0x1C / +0x20 = 0, bytes +0x24 / +0x25 = 0, +0x10 = `f`, +0x14 =
/// `time`, +0xC = `ped`, byte +0x18 = `b` (the bytes' store order), then `ped->RegisterReference(&+0xC)` (no null check,
/// as the original). Returns `this`. The SEH frame of the original is not needed.
#[hook(addr = 0x683340, conv = thiscall, name = "FUN_00683340", expect = "6A FF 68 98 67 84 00",
       route = "L2", hazards = "heap-writes", recs = "pause-restart",
       note = "reached after New Game from the pause menu (--start-in-world run, frame 483)")]
pub fn wait_for_ped_ctor_port(this: GPtr<u8>, ped: Ped, f: u32, time: u32, b: u32) -> GPtr<u8> {
    task_complex_ctor(this.addr() as u32);
    wr::<u32>(this, 0, 0x8706F8);
    wr::<u32>(this, 0x1C, 0);
    wr::<u32>(this, 0x20, 0);
    wr::<u8>(this, 0x24, 0);
    wr::<u8>(this, 0x25, 0);
    wr::<u32>(this, 0x10, f);
    wr::<u32>(this, 0x14, time);
    wr::<u32>(this, 0xC, ped.ptr().addr() as u32);
    wr::<u8>(this, 0x18, b as u8);
    wfp_register_reference(ped.into(), this.byte_add(0xC));
    this
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_WAIT_FOR_PED_CTOR_PORT,
    HOOK_TASK_COMPLEX_PARTNER_CREATE_FIRST_SUB_TASK,
    HOOK_TASK_COMPLEX_PARTNER_CREATE_NEXT_SUB_TASK,
    HOOK_TASK_COMPLEX_PARTNER_REMOVE_STREAMED_ANIMS,
    HOOK_TASK_COMPLEX_BE_IN_COUPLE_CONTROL_SUB_TASK,
    HOOK_TASK_COMPLEX_PARTNER_DEAL_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_PARTNER_GREET_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_PARTNER_SHOVE_CONSTRUCTOR,
    HOOK_TASK_COMPLEX_PARTNER_GREET_CLONE_TASK,
    HOOK_TASK_COMPLEX_PARTNER_CHAT_CLONE_TASK,
    HOOK_TASK_COMPLEX_PARTNER_SHOVE_CLONE_TASK,
    HOOK_TASK_COMPLEX_PARTNER_GREET_STREAM_REQUIRED_ANIMS,
    HOOK_TASK_COMPLEX_PARTNER_DEAL_GET_PARTNER_SEQUENCE,
    HOOK_TASK_COMPLEX_PARTNER_GREET_GET_PARTNER_SEQUENCE,
    HOOK_TASK_COMPLEX_PARTNER_CHAT_GET_PARTNER_SEQUENCE,
    HOOK_TASK_COMPLEX_PARTNER_SHOVE_GET_PARTNER_SEQUENCE,
    HOOK_PAIRED_ATTRACTOR_SET_PARTNERSHIP,
    HOOK_PAIRED_ATTRACTOR_CLEAR_PARTNERSHIP,
    HOOK_PAIRED_ATTRACTOR_SEEK_PARTNERSHIP,
    HOOK_TASK_COMPLEX_ATTRACTOR_PARTNER_WAIT_CLONE_TASK,
    HOOK_USE_ATTRACTOR_PARTNER_CLONE,
    HOOK_TASK_COMPLEX_ATTRACTOR_PARTNER_WAIT_CREATE_FIRST_SUB_TASK,
    HOOK_USE_ATTRACTOR_PARTNER_CREATE_FIRST_SUB_TASK,
    HOOK_WANDER_FLEE_DTOR,
    HOOK_TASK_COMPLEX_WANDER_GET_DIST_SQ_OF_CLOSEST_PATH_NODE_TO_PED,
    HOOK_TASK_COMPLEX_AVOID_OTHER_PED_WHILE_WANDERING_CLONE_TASK,
    HOOK_WANDER_CRIMINAL_LOOK_FOR_CARS_TO_STEAL_PORT,
    HOOK_WANDER_CRIMINAL_SCAN_FOR_STUFF,
    HOOK_WANDER_PROSTITUTE_SCAN_FOR_STUFF,
];

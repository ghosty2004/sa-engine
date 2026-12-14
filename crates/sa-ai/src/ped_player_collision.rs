//! `CEventHandler::ComputePedCollisionWithPlayerResponse` (batch `intro-ai-4`): a ped bumped into by the player.
//! Not reversed in gta-reversed; ported from the 1.0 US bytes. Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::mem::GPtr;
use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::*;

use crate::bindings::evasive_step_ctor;
use sa_world::bindings::follow_point_route_ctor;
use crate::bindings::geometry_compute_route_round_entity_bbox;
use crate::bindings::membership_count_members;
use sa_world::bindings::say_ctor;
use crate::bindings::seek_set_move_state_radius;
use crate::bindings::task_is_go_to_task;
use sa_core::bindings::random_float_in_range as general_random_float_in_range;
use sa_core::bindings::tm_get_active_task;
use sa_core::bindings::vector_magnitude;
use sa_core::bindings::vector_normalise;
use sa_stream::bindings::ped_is_player;
use sa_world::bindings::ik_look_at;
use sa_world::bindings::intel_find_task_by_type;
use sa_world::bindings::ped_say;
use sa_world::bindings::vector_sub;
use crate::views::EventHandler;
use sa_core::rdata::ZERO;
use sa_core::rdata::ZERO_POINT_33;
use sa_core::rdata::EIGHT_AT_86F828;
use crate::globals::K_ROUTE_RADIUS;
use crate::globals::K_ROUTE_SLOW;
use sa_core::shared_globals::G_IK_CHAIN_MAN;
use sa_world::views::Ped;
orig! {
    /// `CTask::GetTaskType` (vtable +0x10)
    fn v_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
}

/// "CompPedCollPlayerResp"
const S_COMP_PED_COLL_PLAYER_RESP: u32 = 0x85BA70;
/// The player group's membership (`CPedGroups::ms_groups[0]` + 8)
const PLAYER_GROUP_MEMBERSHIP: usize = 0xC09928;
/// 0.25 / 0.33 (f32) and 0.66 (a double, compared as `fcomp qword`)
const K_LOOK_CHANCE: usize = 0x858C84;
const K_SAY_F64: usize = 0x85BA68;
const K_RADIUS_PAD: usize = 0x858B1C;

use sa_core::field::gf;

fn ped(this: GPtr<u8>) -> GPtr<u8> {
    let event_handler = EventHandler::from(this);
    GPtr::<u8>::from(event_handler.ped().read())
}

fn intel(p: GPtr<u8>) -> GPtr<u8> {
    rd::<GPtr<u8>>(p, 0x47C)
}

use sa_world::world::common::entity_pos as pos_ptr;
use crate::views::TaskManager;

fn new_task(size: u32, ctor: impl FnOnce(GPtr<u8>) -> GPtr<u8>) -> GPtr<u8> {
    let t = task_new(size);
    if t.is_null() { t } else { ctor(t) }
}

fn say(this: GPtr<u8>) {
    let event_handler = EventHandler::from(this);
    event_handler.say_task().set_raw(new_task(0x1C, |t| say_ctor(t, 0x1C, -1i32 as u32)));
}

fn look_at(this: GPtr<u8>, player: GPtr<u8>) {
    ik_look_at(G_IK_CHAIN_MAN.ptr().cast(), GPtr::from_addr(S_COMP_PED_COLL_PLAYER_RESP as usize), ped(this), player, 2000, 5, GPtr::NULL, 1, f32::from_bits(0x3E80_0000), 500, 3, 0);
}

/// `CTaskComplexEvasiveStep(player, &dir)` with `dir = (-forward.y, forward.x, 0)` of the player's matrix, normalised.
fn evasive_step(player: GPtr<u8>) -> GPtr<u8> {
    let f = rd::<GPtr<u8>>(player, 0x14).byte_add(0x10);
    let mut v = [f32_of(x(rd::<f32>(f, 4)).fchs()).to_bits(), f32_of(x(rd::<f32>(f, 0))).to_bits(), 0u32];
    let vp: GPtr<u8> = GPtr::from_raw(v.as_mut_ptr()).cast();
    vector_normalise(vp.cast::<[f32;3]>());
    new_task(0x1C, |t| evasive_step_ctor(t, player, vp))
}

/// The tasks `ComputePedCollisionWithPlayerResponse` looks up once.
struct Tasks {
    follower: GPtr<u8>,
    avoid: GPtr<u8>,
    t384: GPtr<u8>,
    seek: GPtr<u8>,
    group_no_target: bool,
    player_moving: bool,
}

/// The outcome of the gang follower update (0x4BEBAA / 0x4BEF2E / 0x4BF12E): it ran, it was skipped (a follower
/// without a target in an idle player group: nothing), or the caller's fallback applies.
enum Follow {
    Updated,
    Skip,
    Fallback,
}

fn follow(this: GPtr<u8>, t: &Tasks) -> Follow {
    if t.follower.is_null() {
        return Follow::Fallback;
    }
    let complete = !t.seek.is_null() && (!t.avoid.is_null() || !t.t384.is_null());
    if !complete || !t.group_no_target || t.player_moving {
        if t.group_no_target && !t.player_moving {
            return Follow::Skip;
        }
        return Follow::Fallback;
    }
    let lead = rd::<GPtr<u8>>(t.follower, 0x10);
    let mut v = [0u32; 3];
    let vp: GPtr<u8> = GPtr::from_raw(v.as_mut_ptr()).cast();
    vector_sub(vp, pos_ptr(ped(this)), pos_ptr(lead));
    wr::<u32>(vp, 8, 0);
    let dist = f32_of(X87::from_f64_exact(vector_magnitude(vp.cast::<u32>())));
    if !t.avoid.is_null() {
        wr::<u8>(t.avoid, 0x5C, rd::<u8>(t.avoid, 0x5C) | 2);
    } else if !t.t384.is_null() {
        wr::<f32>(t.t384, 0x18, f32_of(x(dist).fadd_m(gf(K_RADIUS_PAD))));
    }
    seek_set_move_state_radius(t.seek, f32_of(x(dist).fadd_m(gf(K_RADIUS_PAD))));
    if !x(dist).fcom(x(EIGHT_AT_86F828.get())).test_parity(0x05) {
        for (i, c) in v.iter().enumerate() {
            wr::<u32>(t.follower, 0x20 + 4 * i as isize, *c);
        }
    }
    Follow::Updated
}

/// `CEventHandler::ComputePedCollisionWithPlayerResponse(CEvent*, CTask* active, CTask* simplest)` (0x4BE7D0,
/// thiscall, `ret 0xC`; not reversed in gta-reversed). Event +0x14 the player (nothing without it), +0x30 the ped's
/// move state (i16). `inFront = d·myForward >= 0`, `facing = d·playerForward <= 0` (d = player − ped, x87); the
/// player moving = its move state (+0x534) 4 / 6 / 7. Tasks: gang follower (0x4B7), active avoid-ped (0x395), 0x384,
/// seek (0x38B). A task 0xF3 without a target (+0xC) marks `groupNoTarget`; then a player group with at most 2
/// members ends the function (no +0x24 write), else `bigGroup`. `Say(0x1C, 0, 1.0, 0, 0, 0)`. "say" = +0x2C =
/// `CTaskSimpleSay(0x1C, -1)`, "look" = `LookAt("CompPedCollPlayerResp", ped, player, 2000, 5, NULL, true, 0.25, 500,
/// 3, false)`, "evade" = `CTaskComplexEvasiveStep(player, (-pf.y, pf.x, 0) normalised)`.
/// - `active` of type 0x391: a player → say; else (the player's active task 0x391) `rand < 0.25` → a second rand:
///   below 0.33 look, else below 0.66 (double) say. Then `facing` and `active +0x10` the player → the follower update
///   (B); else the tail (C).
/// - Else `inFront` (with or without `facing`; not `inFront` and not `facing`: the tail (C)): a move state other than
///   4 / 6 / 7 → say, look, then `bigGroup` → (B), else +0x24 = evade. Move state 4 / 6 / 7: the follower update (A):
///   done or skipped, else with a go-to `simplest` a route round the player (`CTaskComplexFollowPointRoute`, the
///   response; `bigGroup` cleared); then say, look and the tail (C). Not `inFront` but `facing` → say, look, `bigGroup`
///   → (B), else evade.
/// - The follower update: a follower with a seek task and an avoid or 0x384 task, `groupNoTarget` and the player not
///   moving → `dist` = 2D ped − leader; avoid +0x5C |= 2, else 0x384 +0x18 = dist + 0.1; the seek radius = dist +
///   0.1; `dist < 8` → follower +0x20 = the vector. `groupNoTarget` with the player still → nothing.
/// - (C): `bigGroup` → (B); else +0x24 = the response. (B): the follower update, or nothing as above, else evade.
#[hook(addr = 0x4be7d0, conv = thiscall, name = "CEventHandler::ComputePedCollisionWithPlayerResponse", expect = "6A FF 68 56 B4 83 00",
       this = "CEventHandler", route = "L2", hazards = "none", recs = "grove-walk")]
#[allow(clippy::too_many_lines)]
pub fn handler_compute_ped_collision_with_player_response(this: GPtr<u8>, e: GPtr<u8>, active: GPtr<u8>, simplest: GPtr<u8>) {
    let event_handler = EventHandler::from(this);
    let player = rd::<GPtr<u8>>(e, 0x14);
    if player.is_null() {
        return;
    }
    let p = ped(this);
    let mp = pos_ptr(p);
    let op = pos_ptr(player);
    let dx = x(rd::<f32>(op, 0)).fsub_m(rd::<f32>(mp, 0));
    let dy = x(rd::<f32>(op, 4)).fsub_m(rd::<f32>(mp, 4));
    let dz = x(rd::<f32>(op, 8)).fsub_m(rd::<f32>(mp, 8));
    let dot = |m: GPtr<u8>| {
        let s = dz.fmul_m(rd::<f32>(m, 0x18));
        let s = s.fadd(dy.fmul_m(rd::<f32>(m, 0x14)));
        s.fadd(dx.fmul_m(rd::<f32>(m, 0x10)))
    };
    let in_front = !dot(rd::<GPtr<u8>>(p, 0x14)).fcom(x(ZERO.get())).c0();
    let facing = !dot(GPtr::<u8>::from(Ped::from(player).matrix().read())).fcom(x(ZERO.get())).test_parity(0x41);
    let pms = Ped::from(player).move_state().read();
    let my_ms = i32::from(rd::<i16>(e, 0x30));
    let mut tasks = Tasks {
        follower: intel_find_task_by_type(intel(ped(this)), 0x4B7),
        avoid: GPtr::NULL,
        t384: GPtr::NULL,
        seek: GPtr::NULL,
        group_no_target: false,
        player_moving: pms == 4 || pms == 6 || pms == 7,
    };
    tasks.avoid = GPtr::<u8>::from(TaskManager::from(intel(ped(this)).byte_add(4)).find_active_task_by_type(0x395));
    tasks.t384 = intel_find_task_by_type(intel(ped(this)), 0x384);
    tasks.seek = intel_find_task_by_type(intel(ped(this)), 0x38B);
    let mut big_group = false;
    let f3 = intel_find_task_by_type(intel(ped(this)), 0xF3);
    if !f3.is_null() && rd::<u32>(f3, 0xC) == 0 {
        tasks.group_no_target = true;
        if membership_count_members(GPtr::from_addr(PLAYER_GROUP_MEMBERSHIP)) <= 2 {
            return;
        }
        big_group = true;
    }
    ped_say(ped(this), 0x1C, 0, f32::from_bits(0x3F80_0000), 0, 0, 0);
    let mut result = GPtr::<u8>::NULL;
    // `true` = continue with (B), `false` = the tail (C); evade / direct writes return.
    let to_b: bool = 'body: {
        if !active.is_null() && v_task_type(active) == 0x391 {
            if ped_is_player(player) != 0 {
                say(this);
            } else {
                let tm = intel(player).byte_add(4);
                if !tm_get_active_task(tm).is_null()
                    && v_task_type(tm_get_active_task(tm)) == 0x391
                    && !X87::from_f64_exact(general_random_float_in_range(0.0, 1.0).to_f64()).fcom(x(gf(K_LOOK_CHANCE))).test_parity(0x05)
                {
                    let r = X87::from_f64_exact(general_random_float_in_range(0.0, 1.0).to_f64());
                    if !r.fcom(x(ZERO_POINT_33.get())).test_parity(0x05) {
                        look_at(this, player);
                    } else if !r.fcom(X87::from_f64_exact(g::<f64>(K_SAY_F64).read())).test_parity(0x05) {
                        say(this);
                    }
                }
            }
            break 'body facing && rd::<GPtr<u8>>(active, 0x10) == player;
        }
        if !in_front {
            if !facing {
                break 'body false;
            }
            say(this);
            look_at(this, player);
            if big_group {
                break 'body true;
            }
            event_handler.event_response_task().set_raw(evasive_step(player));
            return;
        }
        if !(my_ms == 4 || my_ms == 6 || my_ms == 7) {
            say(this);
            look_at(this, player);
            if big_group {
                break 'body true;
            }
            event_handler.event_response_task().set_raw(evasive_step(player));
            return;
        }
        if let Follow::Fallback = follow(this, &tasks)
            && !simplest.is_null()
            && task_is_go_to_task(simplest) != 0
        {
            {
                let mut route = [0u32; 25];
                let rp: GPtr<u8> = GPtr::from_raw(route.as_mut_ptr()).cast();
                geometry_compute_route_round_entity_bbox(ped(this), player, simplest.byte_add(0xC), rp, 0);
                result = new_task(0x3C, |t| {
                    follow_point_route_ctor(t, 4, rp, 0, K_ROUTE_RADIUS.get(), K_ROUTE_SLOW.get(), 0, 1, 1)
                });
                big_group = false;
            }
        }
        say(this);
        look_at(this, player);
        false
    };
    if !to_b && !big_group {
        event_handler.event_response_task().set_raw(result);
        return;
    }
    match follow(this, &tasks) {
        Follow::Updated | Follow::Skip => event_handler.event_response_task().set_raw(result),
        Follow::Fallback => event_handler.event_response_task().set_raw(evasive_step(player)),
    }
}

/// Every registration of this module.
pub const HOOKS: &[HookReg] = &[HOOK_HANDLER_COMPUTE_PED_COLLISION_WITH_PLAYER_RESPONSE];

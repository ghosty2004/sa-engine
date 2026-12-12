//! The climb task's camera hooks, `CTaskSimpleClimb::GetCameraTargetPos` and `GetCameraStickModifier`. Ported
//! from the 1.0 US bytes; gta-reversed (`TaskSimpleClimb.cpp`) as a reading aid (its stick modifier reads the
//! climb entity where the original reads the entity argument). x87 values stay in registers where the original
//! keeps them there.

use sa_anim::views::anim_id;
use sa_core::abi::HookReg;
use sa_core::bindings::matrix_mul_vec;
use sa_core::hook;
use sa_core::mem::{GPtr, Global};
use sa_core::rdata;
use sa_core::view::View;
use sa_core::views::{Entity, Vector};
use sa_stream::bindings::simple_transform_update_matrix;
use sa_world::bindings::{placeable_allocate_matrix, placeable_get_matrix, world_process_vertical_line};
use sa_world::views::Ped;

use crate::climb_test::{
    AT_EDGE_OFFSET_HORZ, AT_EDGE_OFFSET_VERT, HANGING_OFFSET_HORZ, HANGING_OFFSET_VERT, STAND_UP_OFFSET_HORZ,
    STAND_UP_OFFSET_VERT, VAULT_OFFSET_HORZ, VAULT_OFFSET_VERT,
};
use crate::common::*;
use crate::views::TaskSimpleClimb;

sa_core::globals! {
    list GLOBALS;
    pub static STICK_ALPHA_HIGH_FALL_LIMIT @ 0x8703C8: f32 = -0.6;
    pub static STICK_ALPHA_LOW_FALL_LIMIT @ 0x8703C4: f32 = -0.1;
    pub static STICK_ALPHA_SCALE @ 0x8703CC: f32 = -0.05;
    pub static STICK_ALPHA_MIN @ 0x8703D0: f32 = -0.05;
    pub static STICK_BETA_STEP @ 0x8703D4: f32 = 0.02;
    /// pi/2 + 0.2, the far edge of the idle's free look.
    pub static STICK_BETA_OUTER @ 0x8705C0: f32 = f32::from_bits(0x3FE2_A975);
}

const VAULT_PROBE_DEPTH: Global<f32> = rdata::THREE;
const VAULT_LANDING_CLEARANCE: Global<f32> = rdata::ONE;
const FALL_HEIGHT_UNITS_PER_METRE: Global<f32> = rdata::TEN;
const STICK_BETA_INNER_MARGIN: Global<f32> = rdata::ONE_FIFTH;

const ENTITY_TYPE_VEHICLE: u8 = 2;
const ENTITY_TYPE_OBJECT: u8 = 4;
/// The vault drop measured when the vertical line finds nothing.
const FALL_HEIGHT_UNKNOWN: u8 = 20;
const FALL_HEIGHT_HIGH: i8 = 8;

type Offset = (Global<f32>, Global<f32>);
const HANGING: Offset = (HANGING_OFFSET_HORZ, HANGING_OFFSET_VERT);
const AT_EDGE: Offset = (AT_EDGE_OFFSET_HORZ, AT_EDGE_OFFSET_VERT);
const STAND_UP: Offset = (STAND_UP_OFFSET_HORZ, STAND_UP_OFFSET_VERT);
const VAULT: Offset = (VAULT_OFFSET_HORZ, VAULT_OFFSET_VERT);

fn buf<T>(v: &mut [T]) -> GPtr<u8> {
    GPtr::from_raw(v.as_mut_ptr()).cast()
}

/// `from * (1 - p) + to * p` per axis, as the original's register order (`to * p` loaded first).
fn lerp(from: Offset, to: Offset, p: f32) -> (f32, f32) {
    let to_horz = x(to.0.get()).fmul_m(p);
    let to_vert = x(to.1.get()).fmul_m(p);
    let q = x(rdata::ONE.get()).fsub_m(p);
    (x(from.0.get()).fmul(q).fadd(to_horz).to_f32(), q.fmul_m(from.1.get()).fadd(to_vert).to_f32())
}

/// `atan2(-forward.x, forward.y)` of a matrix, else the placement's heading.
fn heading_of(entity: Entity) -> X87 {
    match entity.matrix().read() {
        Some(m) => x(m.forward().x().read()).fchs().fpatan(x(m.forward().y().read())),
        None => x(entity.placement().heading().read()),
    }
}

fn is_physical(entity: Entity) -> bool {
    let kind = entity.info().kind().get();
    (ENTITY_TYPE_VEHICLE..=ENTITY_TYPE_OBJECT).contains(&kind)
}

impl TaskSimpleClimb {
    /// The handhold in world space with its heading kept in ST0: a physical entity's matrix (allocated when
    /// missing) moves the position and adds its heading (else nothing changes).
    fn handhold(self) -> ([f32; 3], X87) {
        let hold = self.handhold_pos();
        let mut pos = [hold.x().read(), hold.y().read(), hold.z().read()];
        let stored = self.handhold_heading().read();
        let entity = self.climb_entity().get();
        if !is_physical(entity) {
            return (pos, x(stored));
        }
        if entity.matrix().read().is_none() {
            placeable_allocate_matrix(entity.ptr().into());
            simple_transform_update_matrix(entity.placement().ptr(), entity.matrix().read().into());
        }
        let mut out = [0f32; 3];
        let moved = Vector::from(matrix_mul_vec(buf(&mut out), entity.matrix().read().into(), buf(&mut pos)));
        pos = [moved.x().read(), moved.y().read(), moved.z().read()];
        (pos, heading_of(self.climb_entity().get()).fadd_m(stored))
    }

    /// The stick modifier's handhold: like `handhold` but through `GetMatrix()` (no explicit allocation), the
    /// heading added to the stored one rounded to f32 (the original stores it in an argument slot first).
    fn handhold_for_vault(self) -> ([f32; 3], X87) {
        let hold = self.handhold_pos();
        let mut pos = [hold.x().read(), hold.y().read(), hold.z().read()];
        let stored = self.handhold_heading().read();
        let entity = self.climb_entity().get();
        if !is_physical(entity) {
            return (pos, x(stored));
        }
        let matrix = placeable_get_matrix(entity.ptr());
        let mut out = [0f32; 3];
        let moved = Vector::from(matrix_mul_vec(buf(&mut out), matrix, buf(&mut pos)));
        pos = [moved.x().read(), moved.y().read(), moved.z().read()];
        (pos, heading_of(self.climb_entity().get()).fadd_m(stored))
    }
}

#[hook]
impl TaskSimpleClimb {
    /// The ped's position, or, during the climb's anims, the point the camera follows: the handhold plus the
    /// stage's offset along the heading and up, blended by the anim's progress between stages.
    #[hook(addr = 0x67A390, conv = thiscall, name = "CTaskSimpleClimb::GetCameraTargetPos",
           expect = "83 EC 24 53 56 8B F1 8B",
           route = "L2", hazards = "x87-transcendental,heap-writes", recs = "grove-walk",
           note = "fsin / fcos / fpatan on an unrounded heading")]
    pub fn get_camera_target_pos(self, ped: Ped, out: Vector) {
        out.copy_from(ped.position());
        let Some(anim) = self.anim().read() else {
            return;
        };
        let progress =
            x(anim.current_time().read()).fdiv_m(anim.hierarchy().get().total_time().read()).to_f32();
        let (horz, vert) = match anim.anim_id().read() as u32 {
            anim_id::FALL_GLIDE | anim_id::CLIMB_JUMP2FALL => (VAULT.0.get(), VAULT.1.get()),
            anim_id::CLIMB_PULL => lerp(HANGING, AT_EDGE, progress),
            anim_id::CLIMB_STAND => lerp(AT_EDGE, STAND_UP, progress),
            anim_id::CLIMB_STAND_FINISH => (STAND_UP.0.get(), STAND_UP.1.get()),
            anim_id::CLIMB_JUMP_B => lerp(AT_EDGE, VAULT, progress),
            _ => return,
        };
        let (pos, heading) = self.handhold();
        out.x().write(pos[0]);
        out.y().write(pos[1]);
        out.z().write(pos[2]);
        out.x().write(x(out.x().read()).fsub(heading.fsin().fmul_m(horz)).to_f32());
        out.y().write(heading.fcos().fmul_m(horz).fadd_m(out.y().read()).to_f32());
        out.z().write(x(vert).fadd_m(out.z().read()).to_f32());
    }

    /// During the vault, the drop behind the wall is measured once (a vertical line from the vault point
    /// 3 down; nothing found counts as 20) and a camera looking down too far is pulled up, more for a high
    /// drop. Hanging idle, the stick's beta is steered to keep the camera within a quarter turn of the wall,
    /// the wall's heading taken from the entity argument (not the climb entity).
    #[hook(addr = 0x67A5D0, conv = thiscall, name = "CTaskSimpleClimb::GetCameraStickModifier",
           expect = "83 EC 44 56 8B F1 8B 46",
           route = "L2", hazards = "x87-transcendental,heap-writes", recs = "grove-walk",
           note = "fsin / fcos / fpatan; the idle branch reads the entity argument")]
    pub fn get_camera_stick_modifier(
        self,
        entity: Entity,
        alpha: GPtr<f32>,
        beta: GPtr<f32>,
        stick_alpha: GPtr<f32>,
        stick_beta: GPtr<f32>,
    ) {
        let Some(anim) = self.anim().read() else {
            return;
        };
        let id = anim.anim_id().read() as u16 as u32;
        if id == anim_id::CLIMB_JUMP_B {
            if self.fall_after_vault().read() < 0 {
                let (mut pos, heading) = self.handhold_for_vault();
                let horz = VAULT.0.get();
                pos[0] = x(pos[0]).fsub(heading.fsin().fmul_m(horz)).to_f32();
                pos[1] = heading.fcos().fmul_m(horz).fadd_m(pos[1]).to_f32();
                pos[2] = x(VAULT.1.get()).fadd_m(pos[2]).to_f32();
                let z_min = x(pos[2]).fsub_m(VAULT_PROBE_DEPTH.get()).to_f32();
                let mut col_point = [0f32; 11];
                let mut hit_entity = [0u32; 1];
                let hit = world_process_vertical_line(
                    buf(&mut pos), z_min, buf(&mut col_point), buf(&mut hit_entity), 1, 1, 0, 1, 0, 0, GPtr::NULL,
                );
                if hit != 0 {
                    let mut drop = x(pos[2]).fsub_m(col_point[2]).fsub_m(VAULT_LANDING_CLEARANCE.get());
                    let zero = x(rdata::ZERO.get());
                    if !zero.fcom(drop).test_any(0x41) {
                        drop = zero;
                    }
                    self.fall_after_vault().write(ftol32(drop.fmul_m(FALL_HEIGHT_UNITS_PER_METRE.get())) as i8);
                } else {
                    self.fall_after_vault().write(FALL_HEIGHT_UNKNOWN as i8);
                }
            }
            let limit = if self.fall_after_vault().read() > FALL_HEIGHT_HIGH {
                x(STICK_ALPHA_HIGH_FALL_LIMIT.get())
            } else {
                x(STICK_ALPHA_LOW_FALL_LIMIT.get())
            };
            let alpha = alpha.read();
            if limit.fcom(x(alpha)).test_parity(0x05) {
                return;
            }
            let mut v = x(alpha).fsub(limit).fmul_m(STICK_ALPHA_SCALE.get());
            let min = x(STICK_ALPHA_MIN.get());
            if !min.fcom(v).test_any(0x41) {
                v = min;
            }
            stick_alpha.write(v.to_f32());
            return;
        }
        if id != anim_id::CLIMB_IDLE {
            return;
        }
        let half_pi = rdata::HALF_PI.get();
        let pi = rdata::PI.get();
        let mut heading = heading_of(entity).fsub_m(half_pi);
        let beta = || x(beta.read());
        if !heading.fcom(beta().fadd_m(pi)).test_any(0x41) {
            heading = heading.fsub_m(rdata::TWO_PI.get());
        } else if !heading.fcom(beta().fsub_m(pi)).test_parity(0x05) {
            heading = heading.fadd_m(rdata::TWO_PI.get());
        }
        if !heading.fcom(beta().fadd_m(STICK_BETA_OUTER.get())).test_any(0x41) {
            stick_beta.write(STICK_BETA_STEP.get());
            return;
        }
        let zero = rdata::ZERO.get();
        if !heading.fcom(beta().fadd_m(half_pi)).test_any(0x41) && !x(stick_beta.read()).fcom(x(zero)).test_parity(0x05) {
            stick_beta.cast::<u32>().write(0);
            return;
        }
        let inner = beta().fsub_m(half_pi);
        if !heading.fcom(inner.fsub(x(STICK_BETA_INNER_MARGIN.get()))).test_parity(0x05) {
            stick_beta.write(x(STICK_BETA_STEP.get()).fchs().to_f32());
            return;
        }
        if heading.fcom(inner).test_parity(0x05) {
            return;
        }
        if x(stick_beta.read()).fcom(x(zero)).test_any(0x41) {
            return;
        }
        stick_beta.cast::<u32>().write(0);
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_TASK_SIMPLE_CLIMB_GET_CAMERA_TARGET_POS,
    HOOK_TASK_SIMPLE_CLIMB_GET_CAMERA_STICK_MODIFIER,
];

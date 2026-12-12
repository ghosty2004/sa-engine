//! `CBmx::LaunchBunnyHopCB`, the animation callback that throws the BMX up when the bunny-hop animation ends.
//! Ported from the 1.0 US bytes.

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_core::mem::GPtr;
use sa_math::fpu::x;
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::views::Bmx;
use sa_world::bindings::{physical_apply_move_force_5429f0, physical_apply_turn_force, stats_get_fat_and_muscle_modifier};
use sa_world::world::cheat::is_active;

/// The cheat that makes BMX bunny hops five times higher.
const HUGE_BUNNY_HOP: usize = 0x31;
/// The jump control that gives the full extra height, the move and turn force scales and the cheat's factor.
const FULL_JUMP_CONTROL: f32 = 25.0;
const MOVE_FORCE_SCALE: f32 = f32::from_bits(0x3D75_C28F);
const TURN_FORCE_SCALE: f32 = f32::from_bits(0x3C23_D70A);
const CHEAT_FACTOR: f32 = 5.0;
/// `STAT_MUSCLE`'s modifier index for `CStats::GetFatAndMuscleModifier`.
const MUSCLE_MODIFIER: u32 = 6;

/// `CBmx::LaunchBunnyHopCB(assoc, bmx)` (0x6C0390, cdecl): with a wheel of each axle on the ground (wheel counts
/// 0/1 and 2/3 above 0), the jump height `1 + min(jumpControl / 25, 1)`, scaled by the player's muscle modifier
/// (status 0) and by 5 with the cheat, gives a move force of `0.06 · mass · height` along the matrix's up and a turn
/// force of `0.01 · turnMass · height` along the up applied at the forward vector.
#[hook(addr = 0x6C0390, conv = cdecl, name = "CBmx::LaunchBunnyHopCB", expect = "83 EC 0C 56 8B 74 24 18 D9 86 30 07 00 00",
       unverified = "frontier2-veh1", route = "L2", hazards = "heap-writes",
       note = "keeps the height in its own argument slot")]
pub fn launch_bunny_hop_cb(_assoc: GPtr<u8>, bmx: GPtr<u8>) {
    let b = Bmx::from(bmx);
    let wheels = b.wheel_counts();
    let grounded = |i: usize| !x(wheels.at(i).read()).fcom(x(0.0)).test_any(0x41);
    if !(grounded(0) || grounded(1)) || !(grounded(2) || grounded(3)) {
        return;
    }
    let mut jump = x(b.control_jump().read()).fdiv_m(FULL_JUMP_CONTROL);
    if !x(1.0).fcom(jump).test_parity(5) {
        jump = x(1.0);
    }
    let mut height = jump.fadd_m(1.0).to_f32();
    if b.info().status().get() == 0 {
        height = X87::from_f64_exact(stats_get_fat_and_muscle_modifier(MUSCLE_MODIFIER)).fmul_m(height).to_f32();
    }
    if is_active(HUGE_BUNNY_HOP) {
        height = x(height).fmul_m(CHEAT_FACTOR).to_f32();
    }
    let m = b.matrix().read().expect("a vehicle has a matrix");
    let (up, forward) = (m.up(), m.forward());
    let f = x(MOVE_FORCE_SCALE).fmul_m(b.mass().read()).fmul_m(height);
    let force = CVector::new(f.fmul_m(up.x().read()).to_f32(), f.fmul_m(up.y().read()).to_f32(), f.fmul_m(up.z().read()).to_f32());
    physical_apply_move_force_5429f0(bmx, force);
    let t = x(TURN_FORCE_SCALE).fmul_m(b.turn_mass().read()).fmul_m(height);
    let force = CVector::new(t.fmul_m(up.x().read()).to_f32(), t.fmul_m(up.y().read()).to_f32(), t.fmul_m(up.z().read()).to_f32());
    let point = CVector::new(forward.x().read(), forward.y().read(), forward.z().read());
    physical_apply_turn_force(bmx, force, point);
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_LAUNCH_BUNNY_HOP_CB];

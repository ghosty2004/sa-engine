//! `CVehicle::FindTyreNearestPoint`, `CAutomobile::GetMovingCollisionOffset`
//!, `CVehicle::CanVehicleBeDamaged` and `CVehicle::IsSphereTouchingVehicle`. Ported from the 1.0 US bytes; gta-reversed as a reading aid
//! (the bytes win).

use sa_core::views::{PhysicalFlags};
use sa_core::rdata::{ZERO};
use sa_core::views::{MatrixLink};
use sa_core::view::View;
use crate::views::{Automobile};
use sa_world::views::{Vehicle};
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::{Cmp, X87};

use crate::common::{entity_get_col_model, f32_of, rd, wr, x, xi};
use sa_world::world::common::entity_pos;

use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_world::bindings::can_physical_be_damaged as physical_can_be_damaged;
use sa_world::views::VehicleFlags;

/// The wheel quadrant of the point relative to the vehicle (forward and right components, z ignored
/// as `axis.z * 0.0`): a bike gives 0 (front) or 2 (rear); a car 0/1 (front left/right) or 2/3
/// (rear left/right).
///
/// Kept as in the original: the position falls back to the placement without a matrix, but the axes
/// are read from the (null) matrix.
///
/// The original never writes ECX, and CVehicle::InflictDamage relies on it: 0x6D7E80 `mov ebp,
/// [esi]; mov ecx, esi; call FindTyreNearestPoint; add al, 0xD; push eax; call [ebp+0xB0]` calls
/// the virtual BurstTyre with `this` still in ECX (UNVERIFIED-WC: without `preserve` the Rust
/// return left a stale ECX there and BurstTyre crashed in the weapon-combat recording).
#[hook(addr = 0x6D7BC0, conv = thiscall, name = "CVehicle::FindTyreNearestPoint", this = "CVehicle",
       expect = "8B 41 14 83 EC 0C", preserve = "ecx",
       route = "L2", hazards = "preserved-regs",
       note = "stores the right component into its own argument slot")]
pub fn vehicle_find_tyre_nearest_point(this: Vehicle, px: f32, py: f32) -> i32 {
    let m: MatrixLink = this.matrix().get();
    let p = if m.is_null() { this.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
    let dx = f32_of(x(px).fsub_m(rd::<f32>(p, 0)));
    // `fst [esp+4]`: the forward component goes on with the unrounded difference, the right one
    // reloads the stored f32
    let dy80 = x(py).fsub_m(rd::<f32>(p, 4));
    let dy = f32_of(dy80);
    let fwd = dy80
        .fmul_m(m.forward().y().read())
        .fadd(x(dx).fmul_m(m.forward().x().read()))
        .fadd(x(m.forward().z().read()).fmul_m(ZERO.get()));
    let right = f32_of(
        x(dy).fmul_m(m.right().y().read()).fadd(x(dx).fmul_m(m.right().x().read())).fadd(x(m.right().z().read()).fmul_m(ZERO.get())),
    );
    let front = fwd.fcom(x(0.0)) == Cmp::Greater;
    let rgt = x(right).fcom(x(0.0)) == Cmp::Greater;
    if (this.kind().read().into_raw() as u32) == 9 {
        return if front { 0 } else { 2 };
    }
    match (front, rgt) {
        (true, true) => 1,
        (true, false) => 0,
        (false, true) => 3,
        (false, false) => 2,
    }
}

#[hook]
impl Automobile {
    #[hook(addr = 0x6A2150, conv = thiscall, name = "CAutomobile::GetMovingCollisionOffset", this = "CAutomobile",
           expect = "51 66 8B 91 6C 08 00 00",
           route = "L2", hazards = "none")]
    pub fn get_moving_collision_offset(self) -> X87 {
        let v = self.misc_component_angle().read();
        if v == 0 {
            return x(ZERO.get());
        }
        let model = self.model_index().read() as i16;
        let k = |bits: u32| xi(i32::from(v)).fmul_m(f32::from_bits(bits));
        if model == 0x196 && self.car_nodes().at(22).is_some() {
            return k(0x3951_B717);
        }
        if model == 0x1BB {
            return k(0xB8D1_B717);
        }
        if model == 0x1E6 && self.car_nodes().at(20).is_some() {
            return k(0x3951_B717);
        }
        if model == 0x250 && self.car_nodes().at(24).is_some() {
            return k(0x391D_4952);
        }
        if model == 0x212 {
            return k(0x3A1D_4952);
        }
        x(ZERO.get())
    }
}

/// False unless damageable (+0x42A bit 5); a moving vehicle flagged +0x40 bit 22 only by the
/// player's ped or vehicle; never by the player's ped when it targets this vehicle (+0xFC); then
/// `CanPhysicalBeDamaged` (clearing `*fireOrExplosion` first), except that a player-controlled
/// vehicle below 250 health is not damaged further by fire/explosions.
#[hook(addr = 0x6D1280, conv = thiscall, name = "CVehicle::CanVehicleBeDamaged", this = "CVehicle",
       expect = "56 8B F1 F6 86 2A 04 00 00 20",
       route = "L2", hazards = "none")]
pub fn vehicle_can_vehicle_be_damaged(this: Vehicle, damager: GPtr<u8>, weapon: u32, out: GPtr<u8>) -> u8 {
    if !this.vehicle_flags().byte_intersects(VehicleFlags::CAN_BE_DAMAGED) {
        return 0;
    }
    if this.info().status().get() != 0
        && this.physical_flags().read().contains(PhysicalFlags::INVULNERABLE)
        && damager != find_player_ped(-1)
        && damager != find_player_vehicle(-1, 0)
    {
        return 0;
    }
    if !find_player_ped(-1).is_null()
        && damager == find_player_ped(-1)
        && rd::<GPtr<u8>>(find_player_ped(-1), 0xFC) == this.ptr()
    {
        return 0;
    }
    wr::<u8>(out, 0, 0);
    if physical_can_be_damaged(this.into(), weapon, out) == 0 {
        return 0;
    }
    if rd::<u8>(out, 0) != 0
        && this.info().status().get() == 0
        && x(this.health().read()).fcom(x(250.0)) == Cmp::Less
    {
        return 0;
    }
    1
}

/// `d = sphere - position` (each stored as f32); for the matrix's right, forward and up rows in
/// turn, the projection `(d.z r.z + d.y r.y) + d.x r.x` must not lie below `min - radius` nor above
/// `radius + max` of the col model's bounding box on that axis (`fcompp` / `test ah, 5` and `test
/// ah, 0x41`; NaN passes). The axes are read from the matrix even when the position fell back to
/// the placement (kept).
#[hook(addr = 0x6D84D0, conv = thiscall, name = "CVehicle::IsSphereTouchingVehicle", this = "CVehicle",
       expect = "83 EC 0C 56 8B F1",
       route = "L2", hazards = "none")]
pub fn vehicle_is_sphere_touching_vehicle(this: Vehicle, sx: f32, sy: f32, sz: f32, radius: f32) -> u8 {
    let p = entity_pos(this.into());
    let d = [
        x(sx).fsub_m(rd::<f32>(p, 0)).to_f32(),
        x(sy).fsub_m(rd::<f32>(p, 4)).to_f32(),
        x(sz).fsub_m(rd::<f32>(p, 8)).to_f32(),
    ];
    let col = entity_get_col_model(this.into());
    let m: MatrixLink = this.matrix().get();
    for axis in 0..3isize {
        let row = 0x10 * axis;
        let v = x(d[2])
            .fmul_m(rd::<f32>(m.into(), row + 8))
            .fadd(x(d[1]).fmul_m(rd::<f32>(m.into(), row + 4)))
            .fadd(x(d[0]).fmul_m(rd::<f32>(m.into(), row)));
        let lo = x(rd::<f32>(col, 4 * axis)).fsub_m(radius);
        if !v.fcom(lo).test_parity(0x05) {
            return 0;
        }
        let hi = x(radius).fadd_m(rd::<f32>(col, 0xC + 4 * axis));
        if !v.fcom(hi).test_any(0x41) {
            return 0;
        }
    }
    1
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_VEHICLE_FIND_TYRE_NEAREST_POINT,
    HOOK_AUTOMOBILE_GET_MOVING_COLLISION_OFFSET,
    HOOK_VEHICLE_CAN_VEHICLE_BE_DAMAGED,
    HOOK_VEHICLE_IS_SPHERE_TOUCHING_VEHICLE,
];

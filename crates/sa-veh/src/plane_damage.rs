//! `CPlane::VehicleDamage`. Ported from the 1.0 US bytes; gta-reversed as a
//! reading aid (the bytes win).

use sa_core::views::PhysicalFlags;
use sa_core::rdata::{FIVE, ONE};
use sa_core::views::{Entity, MatrixLink};
use sa_core::view::View;
use crate::views::Plane;
use sa_world::views::Vehicle;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::{Cmp, X87};

use crate::common::{f32_of, jne_mask, rd, x};

use crate::bindings::fx_set_vel_add;
use crate::bindings::set_component_visibility;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_core::bindings::fx_play;
use sa_core::bindings::general_random_int_in_range as random_in_range_i;
use sa_world::bindings::fx_create_system as create_fx_system;
use sa_world::bindings::fx_kill;
use sa_world::bindings::fx_set_local_particles;
use sa_world::bindings::get_modelling_matrix;
use sa_world::bindings::multiply3x3_vm as multiply_3x3_t;
use sa_world::bindings::vector_magnitude_sqr as magnitude_sqr;
use sa_world::bindings::vector_sub as vec_sub;
use crate::bindings::bouncing_panel_set_panel;
use crate::bindings::can_vehicle_be_damaged;
use crate::bindings::dmg_draw_car_colliding_particles;
orig! {
    fn automobile_vehicle_damage(v: GPtr<u8>, a1: u32, a2: u32, a3: u32, a4: u32, a5: u32, a6: u32) = thiscall 0x6A7650 => unported;
    fn progress_aeroplane_damage(d: GPtr<u8>, node: u32) -> u8 = thiscall 0x6C2460 => unported;
    pub(crate) fn get_aeroplane_comp_status(d: GPtr<u8>, node: u32) -> u32 = thiscall 0x6C2300 => crate::views::DamageManager::get_aeroplane_comp_status_port;
    pub(crate) fn set_aeroplane_comp_status(d: GPtr<u8>, node: u32, status: u32) = thiscall 0x6C22D0 => crate::views::DamageManager::set_aeroplane_comp_status_port;
    fn v_blow_up_car(v: GPtr<u8>, damager: GPtr<u8>, hide: u32) = thiscall vslot 0xA4 => unported;
}

use sa_core::field::ptr_of as buf;

sa_core::globals! {
    list GLOBALS;
    /// `PLANE_DAMAGE_THRESHHOLD`
    pub(crate) static PLANE_DAMAGE_THRESHHOLD @ 0x8D33E4: f32 = 500.0;
    /// `PLANE_DAMAGE_SCALE_MASS`
    pub(crate) static PLANE_DAMAGE_SCALE_MASS @ 0x8D33E8: f32 = 10000.0;
    /// `PLANE_DAMAGE_DESTROY_THRESHHOLD`
    pub(crate) static PLANE_DAMAGE_DESTROY_THRESHHOLD @ 0x8D33EC: f32 = 5000.0;
}

#[hook]
impl Plane {
    /// Otherwise only damageable planes (+0x42A bit 5), and a moving plane flagged +0x40 bit 22
    /// only from the player's ped/vehicle. Weapons: only 19/20/21/51 (intensity 0 then) and only
    /// when `CanVehicleBeDamaged`; the scale is 0.333.
    ///
    /// Kept as in the original: the zero-intensity path's scale is the 1.0 its blow-up threshold
    /// slot was overwritten with.
    #[hook(addr = 0x6CC4B0, conv = thiscall, name = "CPlane::VehicleDamage", this = "CPlane",
           expect = "83 EC 48 A1 E4 33 8D 00",
           route = "L2", hazards = "heap-writes",
           note = "rand at_site 0x6CC85A/0x6CC86D (node 16); may blow the plane up, damages components, starts a smoke FxSystem; the original keeps several values in its argument slots")]
    #[allow(clippy::too_many_arguments)]
    pub fn vehicle_damage(self, intensity: f32, comp: u32, damager: u32, coors: u32, dir: u32, weapon: u32) {
        if (self.model_index().read() as i16) == 0x21B {
            automobile_vehicle_damage(self.into(), intensity.to_bits(), comp, damager, coors, dir, weapon);
            return;
        }
        if !self.vehicle_flags().byte_intersects(VehicleFlags::CAN_BE_DAMAGED) {
            return;
        }
        if self.info().status().get() != 0
            && self.physical_flags().read().contains(PhysicalFlags::INVULNERABLE)
            && GPtr::<u8>::from(self.damage_entity().read()) != find_player_ped(-1)
            && GPtr::<u8>::from(self.damage_entity().read()) != find_player_vehicle(-1, 0)
        {
            return;
        }
        let mut scale = f32::from_bits(0x3EAA_7EFA);
        let mut t1 = PLANE_DAMAGE_THRESHHOLD.get();
        let mut t2 = PLANE_DAMAGE_DESTROY_THRESHHOLD.get();
        let amount: f32;
        let mut coors = coors;
        let mut weapon_hit = false;
        if x(intensity).fcom(x(0.0)) == Cmp::Equal {
            let f = x(self.mass().read()).fdiv_m(PLANE_DAMAGE_SCALE_MASS.get());
            amount = self.damage_intensity().read();
            scale = 1.0;
            let m = if !jne_mask(x(ONE.get()), f, 0x41) { x(ONE.get()) } else { f };
            t1 = f32_of(m.fmul_m(t1));
            t2 = f32_of(f.fmul_m(t2));
            coors = (self.ptr().addr() as u32).wrapping_add(0xEC);
            if !x(amount).fcom(x(0.0)).test_parity(0x41) || self.physical_flags().read().contains(PhysicalFlags::COLLISION_PROOF) {
                return;
            }
            let dmg: Entity = self.damage_entity().get();
            if !dmg.is_null() && rd::<u8>(dmg.into(), 0x36) & 7 == 3 {
                return;
            }
        } else {
            let mut flag = [0u32; 1];
            if can_vehicle_be_damaged(self.into(), GPtr::from_addr(damager as usize), weapon, buf(&mut flag)) == 0 {
                return;
            }
            if !matches!(weapon, 0x13 | 0x14 | 0x15 | 0x33) {
                return;
            }
            weapon_hit = true;
            amount = 0.0;
        }
        let h = Vehicle::from(self).handling_data().read();
        let dmg = x(amount).fmul_m(rd::<f32>(h, 0xC8));
        let old = self.health().read();
        let player_veh = find_player_vehicle(-1, 0);
        let flags = rd::<u8>(self.ptr(), 0x429);
        let k = if self == player_veh {
            if flags & 0x80 != 0 { f32::from_bits(0x3E2A_AAAB) } else { 0.5 }
        } else if flags & 0x80 != 0 {
            f32::from_bits(0x3DAA_AAAB)
        } else {
            let d: Entity = self.damage_entity().get();
            if !d.is_null() && d == find_player_vehicle(-1, 0) { f32::from_bits(0x3F2A_AAAB) } else { 0.25 }
        };
        let dmgf = f32_of(dmg);
        self.health().write(f32_of(x(dmgf).fmul_m(k).fsubr_m(self.health().read())));
        if !jp(x(self.health().read()), x(0.0), 0x41) && !jne_mask(x(old), x(0.0), 0x41) {
            self.health().write(1.0);
        }
        let blow = !x(amount).fcom(x(t2)).test_any(0x41)
            || (!jp(x(self.health().read()), x(ONE.get()), 0x41) && !x(old).fcom(x(0.0)).test_any(0x41));
        if blow {
            v_blow_up_car(self.into(), self.into(), 0);
            return;
        }
        if x(amount).fcom(x(t1)).test_any(0x41) && !weapon_hit {
            return;
        }
        if self.info().status().get() == 5 || jne_mask(x(self.mass().read()), x(1000.0), 0x41) {
            return;
        }
        let m: MatrixLink = self.matrix().get();
        let pos = if m.is_null() { self.ptr().byte_add(4) } else { m.ptr().byte_add(0x30) };
        let mut diff = [0u32; 3];
        vec_sub(buf(&mut diff), GPtr::from_addr(coors as usize), pos);
        let mut local = [0u32; 3];
        let r = multiply_3x3_t(buf(&mut local), buf(&mut diff), m.into());
        let lp = [rd::<f32>(r, 0), rd::<f32>(r, 4), rd::<f32>(r, 8)];
        let mut min = 1000.0f32;
        let mut node = -1i32;
        for n in 12..25i32 {
            let fr = rd::<GPtr<u8>>(self.ptr(), 0x648 + 4 * n as isize);
            if fr.is_null() {
                continue;
            }
            let mut d = [
                f32_of(x(rd::<f32>(fr, 0x40)).fsub_m(lp[0])).to_bits(),
                f32_of(x(rd::<f32>(fr, 0x44)).fsub_m(lp[1])).to_bits(),
                f32_of(x(rd::<f32>(fr, 0x48)).fsub_m(lp[2])).to_bits(),
            ];
            let d2 = X87::from_f64_exact(magnitude_sqr(buf(&mut d)).to_f64());
            if d2.fcom(x(min).fmul_m(min)) == Cmp::Less {
                min = f32_of(d2.fsqrt());
                node = n;
            }
        }
        if node <= -1 {
            return;
        }
        if node == 0x10 && sa_core::orig::at_site(0x6C_C85A, sa_core::crt::rand) & 1 != 0 {
            if self.car_nodes().at(17).bits().read() != 0 && sa_core::orig::at_site(0x6C_C86D, sa_core::crt::rand) & 1 != 0 {
                node = 0x11;
            } else if self.car_nodes().at(18).is_some() {
                node = 0x12;
            }
        }
        let dm = self.ptr().byte_add(0x5A0);
        if progress_aeroplane_damage(dm, node as u32) != 0 {
            if get_aeroplane_comp_status(dm, node as u32) == 1 && (0x10..=0x16).contains(&node) {
                for k in 0..4isize {
                    let id = self.panels().at(k as usize).frame_id().read() as i16;
                    if id == -1 {
                        bouncing_panel_set_panel(self.ptr().byte_add(0x6AC + 0x20 * k), node as u32, 0, 0xBCA3_D70A);
                        break;
                    }
                    if i32::from(id) == node {
                        break;
                    }
                }
            } else if get_aeroplane_comp_status(dm, node as u32) == 2 {
                set_component_visibility(self.into(), rd::<GPtr<u8>>(self.ptr(), 0x648 + 4 * node as isize), 2);
            }
        }
        dmg_draw_car_colliding_particles(self.into(), GPtr::from_addr(coors as usize), f32_of(x(scale).fmul_m(amount)), weapon);
        let fr = rd::<GPtr<u8>>(self.ptr(), 0x648 + 4 * node as isize);
        let mut fpos = [rd::<u32>(fr, 0x40), rd::<u32>(fr, 0x44), rd::<u32>(fr, 0x48)];
        let smoke = self.smoke_particle().read();
        if !smoke.is_null() {
            fx_kill(smoke);
            self.smoke_particle().write(GPtr::NULL);
        }
        let mm = get_modelling_matrix(self.into());
        if mm.is_null() {
            return;
        }
        let fx = create_fx_system(GPtr::from_addr(0xA9_AE80), GPtr::from_addr(0x85_AA80), buf(&mut fpos), mm, 0);
        self.smoke_particle().write(fx);
        if fx.is_null() {
            return;
        }
        fx_play(fx);
        let v = |o: isize| f32_of(x(rd::<f32>(self.ptr(), o)).fchs().fmul_m(FIVE.get())).to_bits();
        let (vz, vx, vy) = (x(self.move_speed().z().read()).fchs(), v(0x44), v(0x48));
        let mut vel = [vx, vy, f32_of(vz.fmul_m(FIVE.get())).to_bits()];
        fx_set_vel_add(self.smoke_particle().read(), buf(&mut vel));
        fx_set_local_particles(self.smoke_particle().read(), 1);
        self.smoke_timer().write((random_in_range_i(2000, 4000)) as u32);
    }
}

use sa_math::fpu::fcom_parity as jp;
use sa_world::views::VehicleFlags;

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_PLANE_VEHICLE_DAMAGE];

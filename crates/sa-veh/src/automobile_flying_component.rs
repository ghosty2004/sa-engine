//! `CAutomobile::SpawnFlyingComponent`. Ported from the 1.0 US bytes;
//! gta-reversed as a reading aid (the bytes win).

use sa_core::views::{PhysicalFlags};
use crate::rdata::{FIVE_871020};
use sa_core::rdata::{ONE_AND_A_HALF, QUARTER, THREE_QUARTERS, TWO_TO_THE_32, ONE_OVER_25, THREE_TENTHS};
use sa_core::views::{MatrixLink};
use sa_core::view::View;
use crate::views::{Automobile};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::vector::CVector;
use sa_math::x87::X87;

use crate::common::{f32_of, ftol32, g, jne_mask, rd, wr, x, xi};

use sa_rwcore::bindings::frame_get_ltm;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::object_ctor;
use sa_core::bindings::object_new;
use sa_rwcore::bindings::rp_atomic_clone;
use sa_core::bindings::rp_atomic_set_frame;
use sa_rwcore::bindings::rw_frame_create;
use sa_core::bindings::vector_dot_product as dot_product;
use sa_core::bindings::vector_normalise;
use sa_world::bindings::world_add;
use sa_stream::bindings::entity_is_visible;
use sa_rwcore::bindings::frame_for_all_objects;
use sa_stream::bindings::set_atomic_render_callback;
use sa_world::bindings::entity_attach_to_rw_object;
use sa_world::bindings::entity_get_col_model;
use sa_core::bindings::matrix_ctor_rw;
use sa_world::bindings::process_col_models;
use sa_world::bindings::vector_scale as scalar_mul_vec;
use sa_world::bindings::vector_sub as vec_sub;
use sa_world::bindings::matrix_add_pos;
use sa_world::bindings::object_set_centre_of_mass as object_set_centre_offset;
use sa_world::bindings::physical_apply_move_force_5429f0 as apply_move_force;
orig! {
    pub(crate) fn v_set_model_index_no_create(e: GPtr<u8>, mi: u32) = thiscall vslot 0x18 => unported;
    pub(crate) fn v_set_is_static(e: GPtr<u8>, s: u32) = thiscall vslot 0x10 => unported;
    pub(crate) fn object_ref_model_info(o: GPtr<u8>, mi: i32) = thiscall 0x59F330 => unported;
    fn object_set_remap_texture(o: GPtr<u8>, tex: u32, txd: i32) = thiscall 0x59F350 => unported;
}

use sa_core::field::ptr_of as buf;

use sa_world::world::common::entity_pos as pos_ptr;
use sa_core::timer::TIME_MS;
use sa_world::world::common::CAM_ENTITY;
use sa_world::world::object::NO_TEMP_OBJECTS;

#[hook]
impl Automobile {
    /// A wrecked (status 5) visible car facing away from the camera (`dir.(cam - car) > -0.5`)
    /// pushes it toward the camera (`(cam - car normalised, z + 0.3) * 5`).
    #[hook(addr = 0x6A8580, conv = thiscall, name = "CAutomobile::SpawnFlyingComponent", this = "CAutomobile",
           expect = "6A FF 90 E9 BC DA D5 FF",
           route = "L2", hazards = "heap-writes",
           recs = "driving",
           note = "entry is `push -1; nop; jmp 0x406044` (the SEH frame setup in a protection fragment, not reproduced); creates a CObject, an RW frame and an atomic clone, adds it to the world")]
    pub fn spawn_flying_component(self, node: i32, kind: u32) -> GPtr<u8> {
        let temp = NO_TEMP_OBJECTS.ptr();
        if temp.read() >= 0x96 {
            return GPtr::NULL;
        }
        let frame = rd::<GPtr<u8>>(self.ptr(), 0x648 + 4 * node as isize);
        if frame.is_null() {
            return GPtr::NULL;
        }
        let mut atomic = [0u32; 1];
        frame_for_all_objects(frame, 0x6A_0750, GPtr::<u8>::addr(buf(&mut atomic)) as u32);
        if atomic[0] == 0 {
            return GPtr::NULL;
        }
        let pool = || g::<GPtr<u8>>(0xB7_449C).read();
        wr::<u8>(pool(), 0x11, 1);
        let mem = object_new(0x17C);
        let obj = if mem.is_null() { mem } else { object_ctor(mem) };
        wr::<u8>(pool(), 0x11, 0);
        if obj.is_null() {
            return GPtr::NULL;
        }
        let ltm = frame_get_ltm(rd::<GPtr<u8>>(self.ptr(), 0x648 + 4 * node as isize));
        if node == 0x12 {
            v_set_model_index_no_create(obj, 0x179);
        } else {
            match kind {
                0 => {
                    v_set_model_index_no_create(obj, 0x177);
                    let mut tmp = [0u32; 0x12];
                    matrix_ctor_rw(buf(&mut tmp), ltm, 0);
                    let vm: MatrixLink = self.matrix().get();
                    let vp = if vm.is_null() { self.ptr().byte_add(4) } else { vm.ptr().byte_add(0x30) };
                    let mut d = [0u32; 3];
                    let r = vec_sub(buf(&mut d), buf(&mut tmp).byte_add(0x30), vp);
                    let off = f32_of(X87::from_f64_exact(dot_product(r, vm.into()).to_f64()).fchs());
                    object_set_centre_offset(obj, off, 0.0, 0.0);
                    matrix_dtor(buf(&mut tmp));
                }
                1 => v_set_model_index_no_create(obj, 0x17B),
                2 => {
                    v_set_model_index_no_create(obj, 0x176);
                    object_set_centre_offset(obj, 0.0, -0.5, 0.0);
                    wr::<u32>(obj, 0x1C, rd::<u32>(obj, 0x1C) | 0x4000);
                }
                3 => {
                    v_set_model_index_no_create(obj, 0x179);
                    object_set_centre_offset(obj, 0.0, f32::from_bits(0x3ECC_CCCD), 0.0);
                }
                4 => {
                    v_set_model_index_no_create(obj, 0x17A);
                    object_set_centre_offset(obj, 0.0, f32::from_bits(0xBE99_999A), 0.0);
                }
                _ => v_set_model_index_no_create(obj, 0x178),
            }
        }
        object_ref_model_info(obj, i32::from(self.model_index().read() as i16));
        let nf = rw_frame_create();
        let clone = rp_atomic_clone(GPtr::from_addr(atomic[0] as usize));
        for k in 0..16isize {
            wr::<u32>(nf, 0x10 + 4 * k, rd::<u32>(ltm, 4 * k));
        }
        rp_atomic_set_frame(clone, nf);
        set_atomic_render_callback(clone, 0);
        entity_attach_to_rw_object(obj, clone, 1);
        wr::<u32>(obj, 0x1C, rd::<u32>(obj, 0x1C) | 0x8_0000);
        wr::<u32>(obj, 0x8C, 0x4120_0000);
        wr::<u32>(obj, 0x90, 0x41C8_0000);
        wr::<u32>(obj, 0x98, 0x3F78_51EC);
        wr::<u32>(obj, 0x9C, 0x3DCC_CCCD);
        wr::<u32>(obj, 0xA0, 0x3DDA_740F);
        wr::<u8>(obj, 0x13C, 3);
        v_set_is_static(obj, 0);
        wr::<u32>(obj, 0x140, (rd::<u32>(obj, 0x140) & 0xFFFF_FFFE) | 0x80);
        wr::<u8>(obj, 0x14C, self.primary_color().read());
        wr::<u8>(obj, 0x14D, self.secondary_color().read());
        object_set_remap_texture(obj, rd::<u32>(self.ptr(), 0x59C), i32::from(self.previous_remap_txd().read()));
        let n = temp.read().wrapping_add(1);
        temp.write(n);
        let now = TIME_MS.get();
        let life = |add: f32| {
            let mut t = xi(now as i32);
            if (now as i32) < 0 {
                t = t.fadd_m(TWO_TO_THE_32.get());
            }
            ftol32(t.fadd_m(add)) as u32
        };
        let dies = if n > 20 {
            life(4000.0)
        } else if n > 10 {
            life(10000.0)
        } else {
            now.wrapping_add(20000)
        };
        wr::<u32>(obj, 0x150, dies);
        for o in [0x44isize, 0x48, 0x4C] {
            wr::<u32>(obj, o, rd::<u32>(self.ptr(), o));
        }
        let wheelish = kind == 3 || kind == 4 || node == 0x12;
        let vz = rd::<f32>(obj, 0x4C);
        let z = if !jne_mask(x(vz), x(0.0), 0x41) {
            x(vz).fmul_m(ONE_AND_A_HALF.get())
        } else if !jne_mask(x(rd::<f32>(self.matrix().get().into(), 0x28)), x(0.0), 0x41) && wheelish {
            x(vz).fmul_m(ONE_AND_A_HALF.get()).fsubr_m(ONE_OVER_25.get())
        } else {
            x(vz).fmul_m(QUARTER.get())
        };
        wr::<f32>(obj, 0x4C, f32_of(z));
        wr::<f32>(obj, 0x44, f32_of(x(rd::<f32>(obj, 0x44)).fmul_m(THREE_QUARTERS.get())));
        wr::<f32>(obj, 0x48, f32_of(x(rd::<f32>(obj, 0x48)).fmul_m(THREE_QUARTERS.get())));
        for o in [0x50isize, 0x54, 0x58] {
            let v = f32_of(x(rd::<f32>(self.ptr(), o)).fdouble());
            wr::<f32>(obj, o, v);
        }
        let vp = pos_ptr(self.into());
        let op = pos_ptr(obj);
        let mut dir = [
            f32_of(x(rd::<f32>(op, 0)).fsub_m(rd::<f32>(vp, 0))).to_bits(),
            f32_of(x(rd::<f32>(op, 4)).fsub_m(rd::<f32>(vp, 4))).to_bits(),
            f32_of(x(rd::<f32>(op, 8)).fsub_m(rd::<f32>(vp, 8))).to_bits(),
        ];
        vector_normalise(GPtr::<u8>::cast::<[f32;3]>(buf(&mut dir)));
        if wheelish {
            let m: MatrixLink = self.matrix().get();
            for (k, d) in dir.iter_mut().enumerate() {
                *d = f32_of(x(f32::from_bits(*d)).fadd_m(rd::<f32>(m.into(), 0x20 + 4 * k as isize))).to_bits();
            }
            if !jne_mask(x(m.up().z().read()), x(0.0), 0x41) {
                let sx = x(self.move_speed().x().read());
                let sy = x(self.move_speed().y().read());
                let sp = f32_of(sx.fmul(sx).fadd(sy.fmul(sy)).fsqrt());
                let mut out = [0u32; 3];
                let r = scalar_mul_vec(buf(&mut out), sp, m.ptr().byte_add(0x20));
                matrix_add_pos(rd::<GPtr<u8>>(obj, 0x14), r);
            }
        }
        let f = |v: &[u32; 3]| CVector { x: f32::from_bits(v[0]), y: f32::from_bits(v[1]), z: f32::from_bits(v[2]) };
        apply_move_force(obj, f(&dir));
        if kind == 1 {
            wr::<u32>(obj, 0x90, 0x40A0_0000);
            wr::<u32>(obj, 0x50, 0x3F00_0000);
            wr::<u32>(obj, 0x98, 0x3F7D_70A4);
        }
        if self.info().status().get() == 5 && entity_is_visible(self.into()) != 0 {
            let cm = CAM_ENTITY.get();
            let cp = if cm.is_null() { GPtr::<u8>::from_addr(0xB6_F02C) } else { cm.byte_add(0x30) };
            let vp = pos_ptr(self.into());
            let mut e = [0u32; 3];
            let r = vec_sub(buf(&mut e), cp, vp);
            let dot = x(f32::from_bits(dir[1]))
                .fmul_m(rd::<f32>(r, 4))
                .fadd(x(f32::from_bits(dir[2])).fmul_m(rd::<f32>(r, 8)))
                .fadd(x(f32::from_bits(dir[0])).fmul_m(rd::<f32>(r, 0)));
            if !jne_mask(dot, x(-0.5), 0x41) {
                let mut e2 = [0u32; 3];
                let r = vec_sub(buf(&mut e2), cp, pos_ptr(self.into()));
                dir = [rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8)];
                vector_normalise(GPtr::<u8>::cast::<[f32;3]>(buf(&mut dir)));
                dir[2] = f32_of(x(f32::from_bits(dir[2])).fadd_m(THREE_TENTHS.get())).to_bits();
                let mut out = [0u32; 3];
                let r = scalar_mul_vec(buf(&mut out), FIVE_871020.get(), buf(&mut dir));
                let v = [rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8)];
                apply_move_force(obj, f(&v));
            }
        }
        let omi = g::<GPtr<u8>>(0xA9_B0C8 + 4 * i32::from(rd::<i16>(obj, 0x22)) as usize).read();
        let ocol = rd::<GPtr<u8>>(omi, 0x14);
        let om = rd::<GPtr<u8>>(obj, 0x14);
        let vm: MatrixLink = self.matrix().get();
        let vcol = entity_get_col_model(self.into());
        if process_col_models(om, ocol, vm.into(), vcol, GPtr::from_addr(0xB9_ACD0), GPtr::NULL, GPtr::NULL, 0) > 0 {
            wr::<GPtr<u8>>(obj, 0x128, self.into());
        }
        if self.physical_flags().read().contains(PhysicalFlags::RENDER_SCORCHED) {
            wr::<u32>(obj, 0x40, rd::<u32>(obj, 0x40) | 0x2000_0000);
        }
        world_add(obj);
        obj
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_AUTOMOBILE_SPAWN_FLYING_COMPONENT];

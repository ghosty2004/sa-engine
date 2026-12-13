//! `CBoat::Render`. Ported from the 1.0 US bytes; gta-reversed as a
//! reading aid (the bytes win).

use crate::views::Boat;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::g;

use sa_core::bindings::matrix_update_rw_matrix;
use sa_world::bindings::rw_im3d_end;
use crate::bindings::vehicle_render;
use sa_world::bindings::rw_im3d_render_indexed_primitive;
use sa_world::bindings::rw_im3d_transform;
use sa_core::timer::TIME_MS;
use sa_core::view::View;
use sa_pop::globals::WATERCLEAR256_RASTER;
orig! {
    fn rw_render_state_set(state: u32, value: u32) -> i32 = cdecl table 0xC97B24 0x20 => unported;
}

const QUAD: usize = 0xC2_78F8;

/// The mask quad's corner positions by model: (x0, y0, z0) and (x2, y2, z2) as bits; vertices 1 and
/// 3 mirror 0 and 2 in x.
fn quad_corners(model: i16) -> Option<[u32; 6]> {
    Some(match model {
        430 => [0xBFB9_999A, 0x3FF3_3333, 0x3F75_C28F, 0xBFB9_999A, 0xC070_0000, 0x3F75_C28F],
        446 => [0xBF9C_6A7F, 0x4000_4189, 0x3FB4_5A1D, 0xBF9E_B852, 0xBFAE_F9DB, 0x3F58_9375],
        452 => [0xBF93_3333, 0x4067_0A3D, 0x3F83_D70A, 0xBF93_3333, 0x3D75_C28F, 0x3F83_D70A],
        453 => [0xBFD4_7AE1, 0xC08F_5C29, 0x3F54_7AE1, 0xBFF3_3333, 0x4035_1EB8, 0x3F80_0000],
        454 => [0xBFF1_6873, 0xC016_353F, 0x3F49_78D5, 0xBFF1_6873, 0xC095_70A4, 0x3F57_8D50],
        472 => [0xBF29_BA5E, 0x4064_28F6, 0x3EC3_9581, 0xBF8B_22D1, 0x3F54_BC6A, 0x3EC3_126F],
        473 => [0xBF4C_0831, 0x3FD2_0C4A, 0x3F12_B021, 0xBF5D_70A4, 0xBFB8_D4FE, 0x3F02_4DD3],
        484 => [0xBF9F_7CEE, 0xBFAF_BE77, 0x3F49_78D5, 0xBF82_F1AA, 0xC0AA_4DD3, 0x3F49_78D5],
        595 => [0xBF80_0000, 0x4020_0000, 0x3E99_999A, 0xBF80_0000, 0xC0AC_CCCD, 0x3E99_999A],
        _ => return None,
    })
}

fn set_corners(c: [u32; 6]) {
    let v = |k: usize, o: usize, val: u32| g::<u32>(QUAD + k * 0x24 + o).write(val);
    for (k, base, flip) in [(0usize, 0usize, 0u32), (1, 0, 0x8000_0000), (2, 3, 0), (3, 3, 0x8000_0000)] {
        v(k, 0, c[base] ^ flip);
        v(k, 4, c[base + 1]);
        v(k, 8, c[base + 2]);
    }
}

/// The quad's uvs (0,0), (1,0), (0,1), (1,1).
fn set_uvs() {
    for (k, u, vv) in [(0usize, 0u32, 0u32), (1, 0x3F80_0000, 0), (2, 0, 0x3F80_0000), (3, 0x3F80_0000, 0x3F80_0000)] {
        g::<u32>(QUAD + k * 0x24 + 0x1C).write(u);
        g::<u32>(QUAD + k * 0x24 + 0x20).write(vv);
    }
}

fn draw_quad(this: Boat) {
    let mut ltm = [0u32; 0x10];
    let lp: GPtr<u8> = GPtr::from_raw(&mut ltm as *mut [u32; 0x10]).cast();
    matrix_update_rw_matrix(this.matrix().get().ptr(), lp);
    if !rw_im3d_transform(GPtr::from_addr(QUAD), 4, lp, 1).is_null() {
        rw_im3d_render_indexed_primitive(3, GPtr::from_addr(0xC2_7988), 6);
        rw_im3d_end();
    }
}

#[hook]
impl Boat {
    #[hook(addr = 0x6F0210, conv = thiscall, name = "CBoat::Render", this = "CBoat",
           expect = "A1 84 CB B7 00",
           route = "L3-only", hazards = "none",
           note = "rendering: RW render states and Im3D; the quad statics 0xC278F8.. are written; the texture-raster address is decoded by a protection fragment (0x40120A: [0x156060C] + [0x5594CB] + CF 0 = 0xC228A8)")]
    pub fn render(self) {
        self.time_till_we_need_this_car().write(TIME_MS.get().wrapping_add(0xBB8));
        let hidden = || g::<u8>(0x96_914B).read() != 0;
        if !hidden() {
            vehicle_render(self.into());
        }
        let model = self.model_index().read() as i16;
        if model == 0x1CC {
            return;
        }
        for k in 0..4 {
            g::<u32>(QUAD + k * 0x24 + 0x18).write(0xFFFF_FFFF);
        }
        for (k, i) in [0u16, 2, 1, 1, 2, 3].into_iter().enumerate() {
            g::<u16>(0xC2_7988 + 2 * k).write(i);
        }
        let Some(c) = quad_corners(model) else { return };
        set_corners(c);
        let raster = WATERCLEAR256_RASTER.get();
        set_uvs();
        rw_render_state_set(1, raster);
        rw_render_state_set(0xC, 1);
        rw_render_state_set(0xE, 0);
        rw_render_state_set(0xA, 1);
        rw_render_state_set(0xB, 2);
        if !hidden() {
            draw_quad(self);
        }
        if model == 0x1D8 {
            set_corners([0xBF8B_22D1, 0x3F54_BC6A, 0x3EC3_126F, 0xBF8C_6A7F, 0xC03E_872B, 0x3EC3_126F]);
            set_uvs();
            if !hidden() {
                draw_quad(self);
            }
        }
        rw_render_state_set(0xE, 1);
        rw_render_state_set(0xA, 5);
        rw_render_state_set(0xB, 6);
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[HOOK_BOAT_RENDER];

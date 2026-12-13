//! `CCheckpoint::Render` (0x725C00, batch `samp2-render-1`): SA:MP's checkpoints and race checkpoints.
//! Ported from the 1.0 US bytes (gta-reversed's version differs: the finish-flag render states, the torus
//! distance test's equality case). Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{k, rd, wr, x, xi};
use crate::markers::place_marker_call;

use sa_core::bindings::calc_screen_coors;
use crate::bindings::get_water_level_no_waves;
use sa_core::bindings::find_player_coors;
use sa_world::bindings::sprite_render_one_xlu_sprite as render_one_xlu_sprite;
use crate::views::Checkpoint;
use sa_core::view::View;

sa_core::globals! {
    list GLOBALS;
    /// `gpFinishFlagTex` (0xC7C718).
    pub static FINISH_FLAG_TEX @ 0xC7C718: GPtr<u8> = GPtr::NULL;
}

orig! {
    /// `C3dMarkers::DirectionArrowSet(CVector pos, float size, int r, int g, int b, int a, float dx, float
    /// dy, float dz)` (0x721140)
    #[allow(clippy::too_many_arguments)]
    fn direction_arrow_set(px: f32, py: f32, pz: f32, size: f32, r: i32, gg: i32, b: i32, a: i32, dx: f32, dy: f32, dz: f32) = cdecl 0x721140 => unported;
    /// `RwRenderStateSet` (`RwEngineInstance` 0xC97B24, slot 0x20)
    fn rw_render_state_set(state: u32, value: u32) -> i32 = cdecl table 0xC97B24 0x20 => unported;
}


/// The marker every non-tube kind places: `PlaceMarker(id, 4 (torus), &pos, size, r, g, b, a, period,
/// fraction, rotateRate (+0xE), fwd, false)`.
fn place_torus(this: GPtr<u8>, pos: u32, alpha: u32) {
    let checkpoint = Checkpoint::from(this);
    place_marker_call(checkpoint.id().read() as u32, 4, pos, checkpoint.size().bits().read(), u32::from(checkpoint.colour().r().read()),
        u32::from(checkpoint.colour().g().read()), u32::from(checkpoint.colour().b().read()), alpha, u32::from(checkpoint.pulse_period().read()),
        checkpoint.pulse_fraction().bits().read(), u32::from(checkpoint.rotate_rate().read() as u16), checkpoint.fwd().x().bits().read(), checkpoint.fwd().y().bits().read(),
        checkpoint.fwd().z().bits().read(), 0);
}

#[hook]
impl Checkpoint {
    /// `CCheckpoint::Render()` (0x725C00, thiscall). Layout: type u16 +0, id +4, colour r/g/b/a +8..+0xB,
    /// pulse period u16 +0xC, rotate rate u16 +0xE, position +0x10, forward +0x1C, pulse fraction +0x28, size
    /// +0x2C, multi size +0x34.
    ///
    /// * Tubes (types 0, 1, 2): `GetWaterLevelNoWaves(pos, &level, 0, 0)`; when it succeeds and `!(level <
    ///   pos.z)` the position's z becomes the level and the z-check flag 0 (else 1). Type 1 (finish): render
    ///   states raster = the finish flag texture's raster, z-write **off**, z-test on, vertex alpha on, address
    ///   wrap; `CalcScreenCoors(pos + (0, 0, 3), out, &w, &h, false, true)`, on success `RenderOneXLUSprite(out,
    ///   w * size * 0.5, h * size * 0.5, r, g, b, 255, 1 / out.z, a, 0, 0)`; states raster 0, z-write on,
    ///   z-test on, vertex alpha **off**. Then `PlaceMarker(id, 2, &pos, size * 1.5, r, g, b, 128, period,
    ///   fraction, 1, (0, 0, 0), flag)`; type 0 adds `DirectionArrowSet(pos, size * 0.625, 255, 64, 64, 255,
    ///   -fwd)`.
    /// * Type 3: nothing while `2 * size > |player - pos|` (`(dz² + dy²) + dx²`, sqrt; NaN: nothing), else as 4.
    /// * Type 6: three extra tori at `pos + fwd * i * multiSize` (i = 1..3; x: `(i*fwd.x)*m + pos.x` at 80
    ///   bits, y: `(f32)(i*fwd.y)*m + pos.y`, z: `(f32)((f32)(i*fwd.z)*m) + pos.z`) with alpha `a - 16*i`
    ///   (byte wrap), then as 4.
    /// * Types 4, 5, 7, 8: `PlaceMarker(id, 4, &pos, size, r, g, b, a, period, fraction, rotateRate, fwd, false)`.
    ///
    /// The tube flag is a byte local whose upper bytes the original pushes uninitialised (`PlaceMarker` reads
    /// the byte); the port passes 0 there.
    #[hook(addr = 0x725C00, conv = thiscall, name = "CCheckpoint::Render", this = "CCheckpoint",
           expect = "83 EC 54 53 55 56 8B F1",
           route = "L2", hazards = "uninit-locals",
           recs = "grove-walk",
           note = "SA:MP checkpoints / race checkpoints; writes pos.z for tubes under water")]
    pub fn render(self) {
        let ty = self.type_().read();
        let pos = self.ptr().byte_add(0x10);
        let pos_addr = pos.addr() as u32;
        match ty {
            0..=2 => {
                let mut level = 0f32;
                let mut flag = 1u32;
                let ok = get_water_level_no_waves(rd::<f32>(pos, 0).to_bits(), rd::<f32>(pos, 4).to_bits(), rd::<f32>(pos, 8).to_bits(), GPtr::from_raw(&mut level),
                    GPtr::NULL, GPtr::NULL);
                if ok != 0 && !x(level).fcom(x(rd::<f32>(pos, 8))).test_any(1) {
                    wr::<f32>(pos, 8, level);
                    flag = 0;
                }
                let (r, gg, b) = (u32::from(self.colour().r().read()), u32::from(self.colour().g().read()), u32::from(self.colour().b().read()));
                let mut above = [rd::<f32>(pos, 0), rd::<f32>(pos, 4), x(rd::<f32>(pos, 8)).fadd_m(k(0x4040_0000)).to_f32()];
                let mut arrow = false;
                if ty == 1 {
                    let tex = FINISH_FLAG_TEX.get();
                    rw_render_state_set(1, rd::<u32>(tex, 0));
                    rw_render_state_set(8, 0);
                    rw_render_state_set(6, 1);
                    rw_render_state_set(0xC, 1);
                    rw_render_state_set(2, 1);
                    let mut out = [0f32; 3];
                    let (mut w, mut h) = (0f32, 0f32);
                    if calc_screen_coors(GPtr::from_raw(above.as_mut_ptr()), GPtr::from_raw(out.as_mut_ptr()),
                        GPtr::from_raw(&mut w), GPtr::from_raw(&mut h), 0, 1) != 0
                    {
                        let rhw = x(1.0).fdiv(x(out[2])).to_f32();
                        let size = self.size().read();
                        let hh = x(h).fmul_m(size).fmul_m(0.5).to_f32();
                        let hw = x(w).fmul_m(size).fmul_m(0.5).to_f32();
                        render_one_xlu_sprite(out[0], out[1], out[2], hw, hh, u32::from(self.colour().r().read()),
                            u32::from(self.colour().g().read()), u32::from(self.colour().b().read()), 0xFF, rhw,
                            u32::from(self.colour().a().read()), 0, 0);
                    }
                    rw_render_state_set(1, 0);
                    rw_render_state_set(8, 1);
                    rw_render_state_set(6, 1);
                    rw_render_state_set(0xC, 0);
                } else {
                    arrow = true;
                }
                let size = x(self.size().read()).fmul_m(k(0x3FC0_0000)).to_f32();
                place_marker_call(self.id().read() as u32, 2, pos_addr, size.to_bits(), r, gg, b, 0x80,
                    u32::from(self.pulse_period().read()), self.pulse_fraction().bits().read(), 1, 0, 0, 0, flag);
                if arrow && self.type_().read() == 0 {
                    let fx = x(self.fwd().x().read()).fchs().to_f32();
                    let fy = x(self.fwd().y().read()).fchs().to_f32();
                    let fz = x(self.fwd().z().read()).fchs().to_f32();
                    let s = x(self.size().read()).fmul_m(k(0x3F20_0000)).to_f32();
                    direction_arrow_set(rd(pos, 0), rd(pos, 4), rd(pos, 8), s, 0xFF, 0x40, 0x40, 0xFF, fx, fy, fz);
                }
            }
            3 => {
                let mut buf = [0f32; 3];
                let p = find_player_coors(GPtr::from_raw(buf.as_mut_ptr()), -1);
                let dx = x(p.wrapping_index(0).read()).fsub_m(rd(pos, 0));
                let dy = x(p.wrapping_index(1).read()).fsub_m(rd(pos, 4));
                let dz = x(p.wrapping_index(2).read()).fsub_m(rd(pos, 8));
                let d = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)).fsqrt();
                let s2 = x(self.size().read()).fadd(x(self.size().read()));
                if s2.fcom(d).test_parity(0x41) {
                    return;
                }
                place_torus(self.into(), pos_addr, u32::from(self.colour().a().read()));
            }
            6 => {
                for i in 1..4i32 {
                    let ms = self.multi_size().read();
                    let fi = xi(i);
                    let ifx = fi.fmul_m(rd(self.into(), 0x1C));
                    let ify = fi.fmul_m(rd(self.into(), 0x20)).to_f32();
                    let ifz = fi.fmul_m(rd(self.into(), 0x24)).to_f32();
                    let zo = x(ifz).fmul_m(ms).to_f32();
                    let mut p = [
                        ifx.fmul_m(ms).fadd_m(rd(pos, 0)).to_f32(),
                        x(ify).fmul_m(ms).fadd_m(rd(pos, 4)).to_f32(),
                        x(zo).fadd_m(rd(pos, 8)).to_f32(),
                    ];
                    let a = u32::from(self.colour().a().read().wrapping_sub((i as u8) << 4));
                    place_torus(self.into(), GPtr::<f32>::from_raw(p.as_mut_ptr()).addr() as u32, a);
                }
                place_torus(self.into(), pos_addr, u32::from(self.colour().a().read()));
            }
            4 | 5 | 7 | 8 => place_torus(self.into(), pos_addr, u32::from(self.colour().a().read())),
            _ => {}
        }
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_CHECKPOINT_RENDER];

//! `CEntity::ModifyMatrixForTreeInWind` (batch `mvpk-world-2`): the wind sway of trees (the RW frame's "at" x/y).
//! Ported from the 1.0 US bytes (gta-reversed `Entity.cpp` as a reading aid; the bytes win). Unverified
//! (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::hook;
use sa_math::x87::X87;

use super::common::{g, rd, wr, x};

use sa_rwcore::bindings::rw_frame_update_objects;
use crate::bindings::wind_find_wind_modifier as wind_modifiers_find;
use sa_core::rdata::HALF;
use sa_core::rdata::ONE_FIFTH;
use sa_core::timer::CODE_PAUSE;
use sa_core::timer::USER_PAUSE;
use sa_core::rdata::ONE;
use sa_core::rdata::THREE_HUNDREDTHS;
use sa_core::rdata::ONE_OVER_200;
use sa_core::rdata::ZERO_POINT_00024414062;
use sa_core::rdata::TWO_TO_THE_32;
use sa_core::rdata::ZERO_POINT_015;
use sa_core::rdata::ONE_OVER_125;
use sa_core::rdata::ZERO_POINT_0015332032;
use crate::globals::WIND;
use crate::globals::WIND_DIR_Y;

const WEATHER_WIND_DIR_X: usize = 0xC813E0;
/// The 16 tree sway steps (0x8CCF30, f32)
const TREE_SWAY_TABLE: usize = 0x8CCF30;
/// `CModelInfo::ms_modelInfoPtrs` (0xA9B0C8)
const MODEL_INFOS: usize = 0xA9B0C8;

use sa_core::field::gf as k;
use sa_core::timer::TIME_MS;
use sa_core::view::View;
use sa_core::views::Entity;

/// `fild` of a dword, + 2^32 when negative (the unsigned conversion the original emits).
#[inline]
pub fn fild_unsigned(v: u32) -> X87 {
    let f = X87::from_i32(v as i32);
    if (v as i32) < 0 { f.fadd_m(TWO_TO_THE_32.get()) } else { f }
}

/// `CEntity::ModifyMatrixForTreeInWind()` (0x534E90, thiscall). x87 (FSIN). Nothing while paused (user or code) or
/// without an RW object (+0x18). The frame's modelling matrix "at" (+0x20) x:
///
/// - wind (0xC812F0) below 0.5 (ordered): `t = (now + this) & 0xFFF`, `fsin(t * 0.0015332) * (wind below 0.2 ? 0.005 :
///   0.008)`;
/// - else `i = (seed +0x20 + now * 8) & 0xFFFF`, `f = (i & 0xFFF) / 4096`, `s = i >> 12`; `((1 - f) * T[s] + f * T[(s +
///   1) & 15] + 1) * wind * 0.015` (T at 0x8CCF30);
///
/// stored f32; models whose flags (+0x12) & 0x7800 are 0x1000 add `wind * 0.03`. Then at.y = at.x, at.x *= the wind
/// direction x (0xC813E0), at.y *= its y (f32), `CWindModifiers::FindWindModifier(position, &at.x, &at.y)` and
/// `RwFrameUpdateObjects(frame)`.
#[hook(addr = 0x534e90, conv = thiscall, name = "CEntity::ModifyMatrixForTreeInWind", expect = "51 A0 49 CB B7 00",
       this = "CEntity", route = "L2", hazards = "x87-transcendental,heap-writes", recs = "grove-walk",
       note = "writes the RW frame matrix (RW heap)")]
pub fn entity_modify_matrix_for_tree_in_wind(this: Entity) {
    if USER_PAUSE.ptr().cast::<u8>().read() != 0 || CODE_PAUSE.ptr().cast::<u8>().read() != 0 {
        return;
    }
    let rw = this.rw_object().read();
    if rw.is_null() {
        return;
    }
    let m = rd::<GPtr<u8>>(rw, 4).byte_add(0x10);
    if m.is_null() {
        return;
    }
    let wind = WIND.get();
    let now = TIME_MS.get();
    let at = m.byte_add(0x20);
    let v = if !x(wind).fcom(x(HALF.get())).test_parity(5) {
        let t = now.wrapping_add(this.ptr().addr() as u32) & 0xFFF;
        let amp = if !x(wind).fcom(x(ONE_FIFTH.get())).test_parity(5) { ONE_OVER_200.get() } else { ONE_OVER_125.get() };
        fild_unsigned(t).fmul_m(ZERO_POINT_0015332032.get()).fsin().fmul_m(amp)
    } else {
        let i = (u32::from(this.random_seed().read()).wrapping_add(now << 3)) & 0xFFFF;
        let s = ((i >> 12) & 0xF) as usize;
        let f = fild_unsigned(i & 0xFFF).fmul_m(ZERO_POINT_00024414062.get());
        let t = |n: usize| g::<f32>(TREE_SWAY_TABLE + 4 * n).read();
        let a = x(ONE.get()).fsub(f).fmul_m(t(s));
        let b = f.fmul_m(t((s + 1) & 0xF));
        a.fadd(b).fadd_m(ONE.get()).fmul_m(wind).fmul_m(ZERO_POINT_015.get())
    };
    wr::<f32>(at, 0, v.to_f32());
    let mi = GPtr::<GPtr<u8>>::from_addr(MODEL_INFOS + 4 * ((this.model_index().read() as i16) as isize as usize)).read();
    if rd::<u16>(mi, 0x12) & 0x7800 == 0x1000 {
        wr::<f32>(at, 0, x(WIND.get()).fmul_m(THREE_HUNDREDTHS.get()).fadd_m(rd::<f32>(at, 0)).to_f32());
    }
    wr::<u32>(at, 4, rd::<u32>(at, 0));
    wr::<f32>(at, 0, x(k(WEATHER_WIND_DIR_X)).fmul_m(rd::<f32>(at, 0)).to_f32());
    wr::<f32>(at, 4, x(WIND_DIR_Y.get()).fmul_m(rd::<f32>(at, 4)).to_f32());
    let mat = this.matrix().get();
    let pos = if mat.is_null() { this.ptr().byte_add(4) } else { mat.ptr().byte_add(0x30) };
    wind_modifiers_find(rd::<u32>(pos, 0), rd::<u32>(pos, 4), rd::<u32>(pos, 8), GPtr::<f32>::cast::<u8>(at.cast()), GPtr::<f32>::cast::<u8>(at.byte_add(4).cast()));
    let rw = this.rw_object().read();
    if !rw.is_null() {
        rw_frame_update_objects(rd::<GPtr<u8>>(rw, 4));
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_ENTITY_MODIFY_MATRIX_FOR_TREE_IN_WIND];

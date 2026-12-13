//! PORT-AUDIO-2 hand ports, helper A (see `docs/arch/audio-port.md`, PORT-AUDIO-2).
//! Ported from the 1.0 US bytes; gta-reversed and `docs/re/specs/AUDIO/*.md` are reading aids (the exe wins).
//!
//! AUDIO static initialisers: the `__init_g_*` functions compute derived float constants
//! (`fld m32; f<op> m32; fstp m32`). They run before D3D sets precision control 24, i.e. under the CRT's
//! PC=53. For one operation on f32 operands the double rounding (to 53, then to 24 bits on `fstp m32`)
//! equals the single PC=24 rounding `X87` models (53 >= 2*24+2). The `fld; fmul; fdivr; fstp` ones keep
//! the product in ST0: under PC=53 it is exact (48 significant bits), the quotient is rounded to 53 bits
//! and then to 24 by the store, which `div_of_product` reproduces with f64 arithmetic.

use sa_core::abi::HookReg;
use sa_core::{hook, orig};

use crate::common::{
    GPtr, ambience_track_manager, audio_engine, audio_hardware, cutscene_track_manager, g,
    radio_track_manager, rd, sound_manager, user_radio_track_manager, wr, x,
};

sa_core::globals! {
    list GLOBALS;
}

use sa_core::bindings::atexit;
use crate::views::BeatInfo;

/// `n / (a * b)` as `fld a; fmul b; fdivr n; fstp m32` computes it under PC=53: the f32 * f32 product is
/// exact in a double, the division rounds to 53 bits and the store to 24 bits.
fn div_of_product(n: f32, a: f32, b: f32) -> f32 {
    let p = f64::from(a) * f64::from(b);
    (f64::from(n) / p) as f32
}

// ---------------------------------------------------------------------------------------------------
// AUDIO static initialisers
// ---------------------------------------------------------------------------------------------------

/// `__init_g_b5f880` (0x84C0E0): `[0xB5F880] = [0x85EEC0] * [0x858620]`.
#[hook(addr = 0x84C0E0, conv = cdecl, name = "__init_g_b5f880", expect = "D9 05 C0 EE 85 00")]
pub fn init_g_b5f880() {
    let v = x(ONE_OVER_200_85EEC0.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B5F880.set(v.to_f32());
}

/// `__init_g_b5f884` (0x84C100): `[0xB5F884] = [0x858624] / [0x85EEC8]`.
#[hook(addr = 0x84C100, conv = cdecl, name = "__init_g_b5f884", expect = "D9 05 24 86 85 00")]
pub fn init_g_b5f884() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85EEC8.get());
    UNKNOWN_B5F884.set(v.to_f32());
}

/// `__init_g_b5f888` (0x84C120): `[0xB5F888] = [0x858628] / [0x85EEC4]`.
#[hook(addr = 0x84C120, conv = cdecl, name = "__init_g_b5f888", expect = "D9 05 28 86 85 00")]
pub fn init_g_b5f888() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85EEC4.get());
    UNKNOWN_B5F888.set(v.to_f32());
}

/// `__init_g_b5f88c` (0x84C140): `[0xB5F88C] = [0x858624] / ([0x85EEC8] * [0x85EEC8])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84C140, conv = cdecl, name = "__init_g_b5f88c", expect = "D9 05 C8 EE 85 00")]
pub fn init_g_b5f88c() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85EEC8.get(),
        FIFTY_85EEC8.get(),
    );
    UNKNOWN_B5F88C.set(v);
}

/// `__init_g_b5f890` (0x84C160): `[0xB5F890] = [0xB5F88C] * [0x85862C]`.
#[hook(addr = 0x84C160, conv = cdecl, name = "__init_g_b5f890", expect = "D9 05 8C F8 B5 00")]
pub fn init_g_b5f890() {
    let v = x(UNKNOWN_B5F88C.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B5F890.set(v.to_f32());
}

/// `__init_g_b5f894` (0x84C180): `[0xB5F894] = [0x858630] / [0x85EEC8]`.
#[hook(addr = 0x84C180, conv = cdecl, name = "__init_g_b5f894", expect = "D9 05 30 86 85 00")]
pub fn init_g_b5f894() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85EEC8.get());
    UNKNOWN_B5F894.set(v.to_f32());
}

/// `__init_84c1a0` (0x84C1A0): `atexit(0x8562E0)`.
#[hook(addr = 0x84C1A0, conv = cdecl, name = "__init_84c1a0", expect = "68 E0 62 85 00")]
pub fn init_84c1a0() {
    atexit(0x8562E0);
}

/// `__init_g_b5f89c` (0x84C1B0): `[0xB5F89C] = [0x85F060] * [0x858620]`.
#[hook(addr = 0x84C1B0, conv = cdecl, name = "__init_g_b5f89c", expect = "D9 05 60 F0 85 00")]
pub fn init_g_b5f89c() {
    let v = x(ONE_OVER_200_85F060.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B5F89C.set(v.to_f32());
}

/// `__init_g_b5f8a0` (0x84C1D0): `[0xB5F8A0] = [0x858624] / [0x85F068]`.
#[hook(addr = 0x84C1D0, conv = cdecl, name = "__init_g_b5f8a0", expect = "D9 05 24 86 85 00")]
pub fn init_g_b5f8a0() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F068.get());
    UNKNOWN_B5F8A0.set(v.to_f32());
}

/// `__init_g_b5f8a4` (0x84C1F0): `[0xB5F8A4] = [0x858628] / [0x85F064]`.
#[hook(addr = 0x84C1F0, conv = cdecl, name = "__init_g_b5f8a4", expect = "D9 05 28 86 85 00")]
pub fn init_g_b5f8a4() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F064.get());
    UNKNOWN_B5F8A4.set(v.to_f32());
}

/// `__init_g_b5f8a8` (0x84C210): `[0xB5F8A8] = [0x858624] / ([0x85F068] * [0x85F068])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84C210, conv = cdecl, name = "__init_g_b5f8a8", expect = "D9 05 68 F0 85 00")]
pub fn init_g_b5f8a8() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F068.get(),
        FIFTY_85F068.get(),
    );
    UNKNOWN_B5F8A8.set(v);
}

/// `__init_g_b5f8ac` (0x84C230): `[0xB5F8AC] = [0xB5F8A8] * [0x85862C]`.
#[hook(addr = 0x84C230, conv = cdecl, name = "__init_g_b5f8ac", expect = "D9 05 A8 F8 B5 00")]
pub fn init_g_b5f8ac() {
    let v = x(UNKNOWN_B5F8A8.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B5F8AC.set(v.to_f32());
}

/// `__init_g_b5f8b0` (0x84C250): `[0xB5F8B0] = [0x858630] / [0x85F068]`.
#[hook(addr = 0x84C250, conv = cdecl, name = "__init_g_b5f8b0", expect = "D9 05 30 86 85 00")]
pub fn init_g_b5f8b0() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F068.get());
    UNKNOWN_B5F8B0.set(v.to_f32());
}

/// `__init_g_b61290` (0x84C2B0): `[0xB61290] = [0x85F084] * [0x858620]`.
#[hook(addr = 0x84C2B0, conv = cdecl, name = "__init_g_b61290", expect = "D9 05 84 F0 85 00")]
pub fn init_g_b61290() {
    let v = x(ONE_OVER_200_85F084.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B61290.set(v.to_f32());
}

/// `__init_g_b61294` (0x84C2D0): `[0xB61294] = [0x858624] / [0x85F08C]`.
#[hook(addr = 0x84C2D0, conv = cdecl, name = "__init_g_b61294", expect = "D9 05 24 86 85 00")]
pub fn init_g_b61294() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F08C.get());
    UNKNOWN_B61294.set(v.to_f32());
}

/// `__init_g_b61298` (0x84C2F0): `[0xB61298] = [0x858628] / [0x85F088]`.
#[hook(addr = 0x84C2F0, conv = cdecl, name = "__init_g_b61298", expect = "D9 05 28 86 85 00")]
pub fn init_g_b61298() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F088.get());
    UNKNOWN_B61298.set(v.to_f32());
}

/// `__init_g_b6129c` (0x84C310): `[0xB6129C] = [0x858624] / ([0x85F08C] * [0x85F08C])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84C310, conv = cdecl, name = "__init_g_b6129c", expect = "D9 05 8C F0 85 00")]
pub fn init_g_b6129c() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F08C.get(),
        FIFTY_85F08C.get(),
    );
    UNKNOWN_B6129C.set(v);
}

/// `__init_g_b612a0` (0x84C330): `[0xB612A0] = [0xB6129C] * [0x85862C]`.
#[hook(addr = 0x84C330, conv = cdecl, name = "__init_g_b612a0", expect = "D9 05 9C 12 B6 00")]
pub fn init_g_b612a0() {
    let v = x(UNKNOWN_B6129C.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B612A0.set(v.to_f32());
}

/// `__init_g_b612a4` (0x84C350): `[0xB612A4] = [0x858630] / [0x85F08C]`.
#[hook(addr = 0x84C350, conv = cdecl, name = "__init_g_b612a4", expect = "D9 05 30 86 85 00")]
pub fn init_g_b612a4() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F08C.get());
    UNKNOWN_B612A4.set(v.to_f32());
}

/// `__init_g_b612a8` (0x84C370): `[0xB612A8] = [0x85F090] * [0x858620]`.
#[hook(addr = 0x84C370, conv = cdecl, name = "__init_g_b612a8", expect = "D9 05 90 F0 85 00")]
pub fn init_g_b612a8() {
    let v = x(ONE_OVER_200_85F090.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B612A8.set(v.to_f32());
}

/// `__init_g_b612ac` (0x84C390): `[0xB612AC] = [0x858624] / [0x85F098]`.
#[hook(addr = 0x84C390, conv = cdecl, name = "__init_g_b612ac", expect = "D9 05 24 86 85 00")]
pub fn init_g_b612ac() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F098.get());
    UNKNOWN_B612AC.set(v.to_f32());
}

/// `__init_g_b612b0` (0x84C3B0): `[0xB612B0] = [0x858628] / [0x85F094]`.
#[hook(addr = 0x84C3B0, conv = cdecl, name = "__init_g_b612b0", expect = "D9 05 28 86 85 00")]
pub fn init_g_b612b0() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F094.get());
    UNKNOWN_B612B0.set(v.to_f32());
}

/// `__init_g_b612b4` (0x84C3D0): `[0xB612B4] = [0x858624] / ([0x85F098] * [0x85F098])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84C3D0, conv = cdecl, name = "__init_g_b612b4", expect = "D9 05 98 F0 85 00")]
pub fn init_g_b612b4() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F098.get(),
        FIFTY_85F098.get(),
    );
    UNKNOWN_B612B4.set(v);
}

/// `__init_g_b612b8` (0x84C3F0): `[0xB612B8] = [0xB612B4] * [0x85862C]`.
#[hook(addr = 0x84C3F0, conv = cdecl, name = "__init_g_b612b8", expect = "D9 05 B4 12 B6 00")]
pub fn init_g_b612b8() {
    let v = x(UNKNOWN_B612B4.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B612B8.set(v.to_f32());
}

/// `__init_g_b612bc` (0x84C410): `[0xB612BC] = [0x858630] / [0x85F098]`.
#[hook(addr = 0x84C410, conv = cdecl, name = "__init_g_b612bc", expect = "D9 05 30 86 85 00")]
pub fn init_g_b612bc() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F098.get());
    UNKNOWN_B612BC.set(v.to_f32());
}

/// `__init_g_b612c0` (0x84C430): `[0xB612C0] = [0x85F0B0] * [0x858620]`.
#[hook(addr = 0x84C430, conv = cdecl, name = "__init_g_b612c0", expect = "D9 05 B0 F0 85 00")]
pub fn init_g_b612c0() {
    let v = x(ONE_OVER_200_85F0B0.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B612C0.set(v.to_f32());
}

/// `__init_g_b612c4` (0x84C450): `[0xB612C4] = [0x858624] / [0x85F0B8]`.
#[hook(addr = 0x84C450, conv = cdecl, name = "__init_g_b612c4", expect = "D9 05 24 86 85 00")]
pub fn init_g_b612c4() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F0B8.get());
    UNKNOWN_B612C4.set(v.to_f32());
}

/// `__init_g_b612c8` (0x84C470): `[0xB612C8] = [0x858628] / [0x85F0B4]`.
#[hook(addr = 0x84C470, conv = cdecl, name = "__init_g_b612c8", expect = "D9 05 28 86 85 00")]
pub fn init_g_b612c8() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F0B4.get());
    UNKNOWN_B612C8.set(v.to_f32());
}

/// `__init_g_b612cc` (0x84C490): `[0xB612CC] = [0x858624] / ([0x85F0B8] * [0x85F0B8])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84C490, conv = cdecl, name = "__init_g_b612cc", expect = "D9 05 B8 F0 85 00")]
pub fn init_g_b612cc() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F0B8.get(),
        FIFTY_85F0B8.get(),
    );
    UNKNOWN_B612CC.set(v);
}

/// `__init_g_b612d0` (0x84C4B0): `[0xB612D0] = [0xB612CC] * [0x85862C]`.
#[hook(addr = 0x84C4B0, conv = cdecl, name = "__init_g_b612d0", expect = "D9 05 CC 12 B6 00")]
pub fn init_g_b612d0() {
    let v = x(UNKNOWN_B612CC.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B612D0.set(v.to_f32());
}

/// `__init_g_b612d4` (0x84C4D0): `[0xB612D4] = [0x858630] / [0x85F0B8]`.
#[hook(addr = 0x84C4D0, conv = cdecl, name = "__init_g_b612d4", expect = "D9 05 30 86 85 00")]
pub fn init_g_b612d4() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F0B8.get());
    UNKNOWN_B612D4.set(v.to_f32());
}

/// `__init_84c4f0` (0x84C4F0): `atexit(0x856310)`.
#[hook(addr = 0x84C4F0, conv = cdecl, name = "__init_84c4f0", expect = "68 10 63 85 00")]
pub fn init_84c4f0() {
    atexit(0x856310);
}

/// `__init_g_b612e8` (0x84C520): `[0xB612E8] = [0x85F0F4] * [0x858620]`.
#[hook(addr = 0x84C520, conv = cdecl, name = "__init_g_b612e8", expect = "D9 05 F4 F0 85 00")]
pub fn init_g_b612e8() {
    let v = x(ONE_OVER_200_85F0F4.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B612E8.set(v.to_f32());
}

/// `__init_g_b61300` (0x84C540): `[0xB61300] = [0x85F108] * [0x858620]`.
#[hook(addr = 0x84C540, conv = cdecl, name = "__init_g_b61300", expect = "D9 05 08 F1 85 00")]
pub fn init_g_b61300() {
    let v = x(ONE_OVER_200_85F108.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B61300.set(v.to_f32());
}

/// `__init_g_b61304` (0x84C560): `[0xB61304] = [0x858624] / [0x85F110]`.
#[hook(addr = 0x84C560, conv = cdecl, name = "__init_g_b61304", expect = "D9 05 24 86 85 00")]
pub fn init_g_b61304() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F110.get());
    UNKNOWN_B61304.set(v.to_f32());
}

/// `__init_g_b61308` (0x84C580): `[0xB61308] = [0x858628] / [0x85F10C]`.
#[hook(addr = 0x84C580, conv = cdecl, name = "__init_g_b61308", expect = "D9 05 28 86 85 00")]
pub fn init_g_b61308() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F10C.get());
    UNKNOWN_B61308.set(v.to_f32());
}

/// `__init_g_b6130c` (0x84C5A0): `[0xB6130C] = [0x858624] / ([0x85F110] * [0x85F110])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84C5A0, conv = cdecl, name = "__init_g_b6130c", expect = "D9 05 10 F1 85 00")]
pub fn init_g_b6130c() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F110.get(),
        FIFTY_85F110.get(),
    );
    UNKNOWN_B6130C.set(v);
}

/// `__init_g_b61310` (0x84C5C0): `[0xB61310] = [0xB6130C] * [0x85862C]`.
#[hook(addr = 0x84C5C0, conv = cdecl, name = "__init_g_b61310", expect = "D9 05 0C 13 B6 00")]
pub fn init_g_b61310() {
    let v = x(UNKNOWN_B6130C.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B61310.set(v.to_f32());
}

/// `__init_g_b61314` (0x84C5E0): `[0xB61314] = [0x858630] / [0x85F110]`.
#[hook(addr = 0x84C5E0, conv = cdecl, name = "__init_g_b61314", expect = "D9 05 30 86 85 00")]
pub fn init_g_b61314() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F110.get());
    UNKNOWN_B61314.set(v.to_f32());
}

/// `__init_g_b6136c` (0x84C600): `[0xB6136C] = [0x85F178] * [0x858620]`.
#[hook(addr = 0x84C600, conv = cdecl, name = "__init_g_b6136c", expect = "D9 05 78 F1 85 00")]
pub fn init_g_b6136c() {
    let v = x(ONE_OVER_200_85F178.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B6136C.set(v.to_f32());
}

/// `__init_g_b61370` (0x84C620): `[0xB61370] = [0x858624] / [0x85F180]`.
#[hook(addr = 0x84C620, conv = cdecl, name = "__init_g_b61370", expect = "D9 05 24 86 85 00")]
pub fn init_g_b61370() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F180.get());
    UNKNOWN_B61370.set(v.to_f32());
}

/// `__init_g_b61374` (0x84C640): `[0xB61374] = [0x858628] / [0x85F17C]`.
#[hook(addr = 0x84C640, conv = cdecl, name = "__init_g_b61374", expect = "D9 05 28 86 85 00")]
pub fn init_g_b61374() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F17C.get());
    UNKNOWN_B61374.set(v.to_f32());
}

/// `__init_g_b61378` (0x84C660): `[0xB61378] = [0x858624] / ([0x85F180] * [0x85F180])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84C660, conv = cdecl, name = "__init_g_b61378", expect = "D9 05 80 F1 85 00")]
pub fn init_g_b61378() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F180.get(),
        FIFTY_85F180.get(),
    );
    UNKNOWN_B61378.set(v);
}

/// `__init_g_b6137c` (0x84C680): `[0xB6137C] = [0xB61378] * [0x85862C]`.
#[hook(addr = 0x84C680, conv = cdecl, name = "__init_g_b6137c", expect = "D9 05 78 13 B6 00")]
pub fn init_g_b6137c() {
    let v = x(UNKNOWN_B61378.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B6137C.set(v.to_f32());
}

/// `__init_g_b61380` (0x84C6A0): `[0xB61380] = [0x858630] / [0x85F180]`.
#[hook(addr = 0x84C6A0, conv = cdecl, name = "__init_g_b61380", expect = "D9 05 30 86 85 00")]
pub fn init_g_b61380() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F180.get());
    UNKNOWN_B61380.set(v.to_f32());
}

/// `__init_g_b6138c` (0x84C6C0): `[0xB6138C] = [0x85F1CC] * [0x858620]`.
#[hook(addr = 0x84C6C0, conv = cdecl, name = "__init_g_b6138c", expect = "D9 05 CC F1 85 00")]
pub fn init_g_b6138c() {
    let v = x(ONE_OVER_200_85F1CC.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B6138C.set(v.to_f32());
}

/// `__init_g_b61390` (0x84C6E0): `[0xB61390] = [0x858624] / [0x85F1D4]`.
#[hook(addr = 0x84C6E0, conv = cdecl, name = "__init_g_b61390", expect = "D9 05 24 86 85 00")]
pub fn init_g_b61390() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F1D4.get());
    UNKNOWN_B61390.set(v.to_f32());
}

/// `__init_g_b61394` (0x84C700): `[0xB61394] = [0x858628] / [0x85F1D0]`.
#[hook(addr = 0x84C700, conv = cdecl, name = "__init_g_b61394", expect = "D9 05 28 86 85 00")]
pub fn init_g_b61394() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F1D0.get());
    UNKNOWN_B61394.set(v.to_f32());
}

/// `__init_g_b61398` (0x84C720): `[0xB61398] = [0x858624] / ([0x85F1D4] * [0x85F1D4])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84C720, conv = cdecl, name = "__init_g_b61398", expect = "D9 05 D4 F1 85 00")]
pub fn init_g_b61398() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F1D4.get(),
        FIFTY_85F1D4.get(),
    );
    UNKNOWN_B61398.set(v);
}

/// `__init_g_b6139c` (0x84C740): `[0xB6139C] = [0xB61398] * [0x85862C]`.
#[hook(addr = 0x84C740, conv = cdecl, name = "__init_g_b6139c", expect = "D9 05 98 13 B6 00")]
pub fn init_g_b6139c() {
    let v = x(UNKNOWN_B61398.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B6139C.set(v.to_f32());
}

/// `__init_g_b613a0` (0x84C760): `[0xB613A0] = [0x858630] / [0x85F1D4]`.
#[hook(addr = 0x84C760, conv = cdecl, name = "__init_g_b613a0", expect = "D9 05 30 86 85 00")]
pub fn init_g_b613a0() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F1D4.get());
    UNKNOWN_B613A0.set(v.to_f32());
}

/// `__init_g_b613a4` (0x84C780): `[0xB613A4] = [0x8AE5F4] - [0x8AE5F0]`.
#[hook(addr = 0x84C780, conv = cdecl, name = "__init_g_b613a4", expect = "D9 05 F4 E5 8A 00")]
pub fn init_g_b613a4() {
    let v = x(MINUS_SEVENTEEN.get()).fsub_m(MINUS_ONE_HUNDRED.get());
    UNKNOWN_B613A4.set(v.to_f32());
}

/// `__init_g_b613a8` (0x84C7A0): `[0xB613A8] = [0x8AE5FC] - [0x8AE5F8]`.
#[hook(addr = 0x84C7A0, conv = cdecl, name = "__init_g_b613a8", expect = "D9 05 FC E5 8A 00")]
pub fn init_g_b613a8() {
    let v = x(ZERO_POINT_FIVE_SIX.get()).fsub_m(g::<f32>(0x8AE5F8).read());
    UNKNOWN_B613A8.set(v.to_f32());
}

/// `__init_g_b613ac` (0x84C7C0): `[0xB613AC] = [0x8AE604] - [0x8AE600]`.
#[hook(addr = 0x84C7C0, conv = cdecl, name = "__init_g_b613ac", expect = "D9 05 04 E6 8A 00")]
pub fn init_g_b613ac() {
    let v = x(MINUS_FIFTEEN.get()).fsub_m(MINUS_ONE_HUNDRED_8AE600.get());
    UNKNOWN_B613AC.set(v.to_f32());
}

/// `__init_g_b613b4` (0x84C800): `[0xB613B4] = [0x8AE614] - [0x8AE610]`.
#[hook(addr = 0x84C800, conv = cdecl, name = "__init_g_b613b4", expect = "D9 05 14 E6 8A 00")]
pub fn init_g_b613b4() {
    let v = x(ELEVEN.get()).fsub_m(TWO_8AE610.get());
    UNKNOWN_B613B4.set(v.to_f32());
}

/// `__init_g_b613b8` (0x84C820): `[0xB613B8] = [0x8AE61C] - [0x8AE618]`.
#[hook(addr = 0x84C820, conv = cdecl, name = "__init_g_b613b8", expect = "D9 05 1C E6 8A 00")]
pub fn init_g_b613b8() {
    let v = x(ZERO_POINT_SEVEN_ONE.get()).fsub_m(ZERO_POINT_FOUR.get());
    UNKNOWN_B613B8.set(v.to_f32());
}

/// `__init_g_b613c4` (0x84C880): `[0xB613C4] = [0x8AE680] - [0x8AE67C]`.
#[hook(addr = 0x84C880, conv = cdecl, name = "__init_g_b613c4", expect = "D9 05 80 E6 8A 00")]
pub fn init_g_b613c4() {
    let v = x(ONE_POINT_TWO_8AE680.get()).fsub_m(ZERO_POINT_EIGHT_8AE67C.get());
    UNKNOWN_B613C4.set(v.to_f32());
}

/// `__init_g_b613c8` (0x84C8A0): `[0xB613C8] = [0x8AE690] - [0x8AE68C]`.
#[hook(addr = 0x84C8A0, conv = cdecl, name = "__init_g_b613c8", expect = "D9 05 90 E6 8A 00")]
pub fn init_g_b613c8() {
    let v = x(ONE_POINT_SIX_8AE690.get()).fsub_m(ONE_8AE68C.get());
    UNKNOWN_B613C8.set(v.to_f32());
}

/// `__init_g_b61c1c` (0x84C8E0): `[0xB61C1C] = [0x85F258] * [0x858620]`.
#[hook(addr = 0x84C8E0, conv = cdecl, name = "__init_g_b61c1c", expect = "D9 05 58 F2 85 00")]
pub fn init_g_b61c1c() {
    let v = x(ONE_OVER_200_85F258.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B61C1C.set(v.to_f32());
}

/// `__init_g_b61c20` (0x84C900): `[0xB61C20] = [0x858624] / [0x85F260]`.
#[hook(addr = 0x84C900, conv = cdecl, name = "__init_g_b61c20", expect = "D9 05 24 86 85 00")]
pub fn init_g_b61c20() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F260.get());
    UNKNOWN_B61C20.set(v.to_f32());
}

/// `__init_g_b61c24` (0x84C920): `[0xB61C24] = [0x858628] / [0x85F25C]`.
#[hook(addr = 0x84C920, conv = cdecl, name = "__init_g_b61c24", expect = "D9 05 28 86 85 00")]
pub fn init_g_b61c24() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F25C.get());
    UNKNOWN_B61C24.set(v.to_f32());
}

/// `__init_g_b61c28` (0x84C940): `[0xB61C28] = [0x858624] / ([0x85F260] * [0x85F260])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84C940, conv = cdecl, name = "__init_g_b61c28", expect = "D9 05 60 F2 85 00")]
pub fn init_g_b61c28() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F260.get(),
        FIFTY_85F260.get(),
    );
    UNKNOWN_B61C28.set(v);
}

/// `__init_g_b61c2c` (0x84C960): `[0xB61C2C] = [0xB61C28] * [0x85862C]`.
#[hook(addr = 0x84C960, conv = cdecl, name = "__init_g_b61c2c", expect = "D9 05 28 1C B6 00")]
pub fn init_g_b61c2c() {
    let v = x(UNKNOWN_B61C28.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B61C2C.set(v.to_f32());
}

/// `__init_g_b61c30` (0x84C980): `[0xB61C30] = [0x858630] / [0x85F260]`.
#[hook(addr = 0x84C980, conv = cdecl, name = "__init_g_b61c30", expect = "D9 05 30 86 85 00")]
pub fn init_g_b61c30() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F260.get());
    UNKNOWN_B61C30.set(v.to_f32());
}

/// `__init_g_b61ce0` (0x84C9D0): `[0xB61CE0] = [0x85F350] * [0x858620]`.
#[hook(addr = 0x84C9D0, conv = cdecl, name = "__init_g_b61ce0", expect = "D9 05 50 F3 85 00")]
pub fn init_g_b61ce0() {
    let v = x(ONE_OVER_200_85F350.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B61CE0.set(v.to_f32());
}

/// `__init_g_b61ce4` (0x84C9F0): `[0xB61CE4] = [0x858624] / [0x85F358]`.
#[hook(addr = 0x84C9F0, conv = cdecl, name = "__init_g_b61ce4", expect = "D9 05 24 86 85 00")]
pub fn init_g_b61ce4() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F358.get());
    UNKNOWN_B61CE4.set(v.to_f32());
}

/// `__init_g_b61ce8` (0x84CA10): `[0xB61CE8] = [0x858628] / [0x85F354]`.
#[hook(addr = 0x84CA10, conv = cdecl, name = "__init_g_b61ce8", expect = "D9 05 28 86 85 00")]
pub fn init_g_b61ce8() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F354.get());
    UNKNOWN_B61CE8.set(v.to_f32());
}

/// `__init_g_b61cec` (0x84CA30): `[0xB61CEC] = [0x858624] / ([0x85F358] * [0x85F358])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84CA30, conv = cdecl, name = "__init_g_b61cec", expect = "D9 05 58 F3 85 00")]
pub fn init_g_b61cec() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F358.get(),
        FIFTY_85F358.get(),
    );
    UNKNOWN_B61CEC.set(v);
}

/// `__init_g_b61cf0` (0x84CA50): `[0xB61CF0] = [0xB61CEC] * [0x85862C]`.
#[hook(addr = 0x84CA50, conv = cdecl, name = "__init_g_b61cf0", expect = "D9 05 EC 1C B6 00")]
pub fn init_g_b61cf0() {
    let v = x(UNKNOWN_B61CEC.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B61CF0.set(v.to_f32());
}

/// `__init_g_b61cf4` (0x84CA70): `[0xB61CF4] = [0x858630] / [0x85F358]`.
#[hook(addr = 0x84CA70, conv = cdecl, name = "__init_g_b61cf4", expect = "D9 05 30 86 85 00")]
pub fn init_g_b61cf4() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F358.get());
    UNKNOWN_B61CF4.set(v.to_f32());
}

/// `__init_g_b61d58` (0x84CA90): `[0xB61D58] = [0x858624] / [0x85F360]`.
#[hook(addr = 0x84CA90, conv = cdecl, name = "__init_g_b61d58", expect = "D9 05 24 86 85 00")]
pub fn init_g_b61d58() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F360.get());
    UNKNOWN_B61D58.set(v.to_f32());
}

/// `__init_g_b61d5c` (0x84CAB0): `[0xB61D5C] = [0x858628] / [0x85F35C]`.
#[hook(addr = 0x84CAB0, conv = cdecl, name = "__init_g_b61d5c", expect = "D9 05 28 86 85 00")]
pub fn init_g_b61d5c() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F35C.get());
    UNKNOWN_B61D5C.set(v.to_f32());
}

/// `__init_g_b61d60` (0x84CAD0): `[0xB61D60] = [0x858624] / ([0x85F360] * [0x85F360])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84CAD0, conv = cdecl, name = "__init_g_b61d60", expect = "D9 05 60 F3 85 00")]
pub fn init_g_b61d60() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F360.get(),
        FIFTY_85F360.get(),
    );
    UNKNOWN_B61D60.set(v);
}

/// `__init_g_b61d64` (0x84CAF0): `[0xB61D64] = [0xB61D60] * [0x85862C]`.
#[hook(addr = 0x84CAF0, conv = cdecl, name = "__init_g_b61d64", expect = "D9 05 60 1D B6 00")]
pub fn init_g_b61d64() {
    let v = x(UNKNOWN_B61D60.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B61D64.set(v.to_f32());
}

/// `__init_g_b61d68` (0x84CB10): `[0xB61D68] = [0x858630] / [0x85F360]`.
#[hook(addr = 0x84CB10, conv = cdecl, name = "__init_g_b61d68", expect = "D9 05 30 86 85 00")]
pub fn init_g_b61d68() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F360.get());
    UNKNOWN_B61D68.set(v.to_f32());
}

/// `__init_g_b61d6c` (0x84CB30): `[0xB61D6C] = [0x85F364] * [0x858620]`.
#[hook(addr = 0x84CB30, conv = cdecl, name = "__init_g_b61d6c", expect = "D9 05 64 F3 85 00")]
pub fn init_g_b61d6c() {
    let v = x(ONE_OVER_200_85F364.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B61D6C.set(v.to_f32());
}

/// `__init_g_b61d74` (0x84CB50): `[0xB61D74] = [0x85F36C] * [0x858620]`.
#[hook(addr = 0x84CB50, conv = cdecl, name = "__init_g_b61d74", expect = "D9 05 6C F3 85 00")]
pub fn init_g_b61d74() {
    let v = x(ONE_OVER_200_85F36C.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B61D74.set(v.to_f32());
}

/// `__init_g_b62c74` (0x84CB70): `[0xB62C74] = [0x858624] / [0x85F398]`.
#[hook(addr = 0x84CB70, conv = cdecl, name = "__init_g_b62c74", expect = "D9 05 24 86 85 00")]
pub fn init_g_b62c74() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F398.get());
    UNKNOWN_B62C74.set(v.to_f32());
}

/// `__init_g_b62c78` (0x84CB90): `[0xB62C78] = [0x858628] / [0x85F394]`.
#[hook(addr = 0x84CB90, conv = cdecl, name = "__init_g_b62c78", expect = "D9 05 28 86 85 00")]
pub fn init_g_b62c78() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F394.get());
    UNKNOWN_B62C78.set(v.to_f32());
}

/// `__init_g_b62c7c` (0x84CBB0): `[0xB62C7C] = [0x858624] / ([0x85F398] * [0x85F398])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84CBB0, conv = cdecl, name = "__init_g_b62c7c", expect = "D9 05 98 F3 85 00")]
pub fn init_g_b62c7c() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F398.get(),
        FIFTY_85F398.get(),
    );
    UNKNOWN_B62C7C.set(v);
}

/// `__init_g_b62c80` (0x84CBD0): `[0xB62C80] = [0xB62C7C] * [0x85862C]`.
#[hook(addr = 0x84CBD0, conv = cdecl, name = "__init_g_b62c80", expect = "D9 05 7C 2C B6 00")]
pub fn init_g_b62c80() {
    let v = x(UNKNOWN_B62C7C.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B62C80.set(v.to_f32());
}

/// `__init_g_b62c84` (0x84CBF0): `[0xB62C84] = [0x858630] / [0x85F398]`.
#[hook(addr = 0x84CBF0, conv = cdecl, name = "__init_g_b62c84", expect = "D9 05 30 86 85 00")]
pub fn init_g_b62c84() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F398.get());
    UNKNOWN_B62C84.set(v.to_f32());
}

/// `__init_g_b62c88` (0x84CC10): `[0xB62C88] = [0x85F39C] * [0x858620]`.
#[hook(addr = 0x84CC10, conv = cdecl, name = "__init_g_b62c88", expect = "D9 05 9C F3 85 00")]
pub fn init_g_b62c88() {
    let v = x(ONE_OVER_200_85F39C.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B62C88.set(v.to_f32());
}

/// `__init_84cc30` (0x84CC30): `atexit(0x856350)`.
#[hook(addr = 0x84CC30, conv = cdecl, name = "__init_84cc30", expect = "68 50 63 85 00")]
pub fn init_84cc30() {
    atexit(0x856350);
}

/// `__init_g_b62c8c` (0x84CC40): `[0xB62C8C] = [0x85F3B8] * [0x858620]`.
#[hook(addr = 0x84CC40, conv = cdecl, name = "__init_g_b62c8c", expect = "D9 05 B8 F3 85 00")]
pub fn init_g_b62c8c() {
    let v = x(ONE_OVER_200_85F3B8.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B62C8C.set(v.to_f32());
}

/// `__init_g_b62c90` (0x84CC60): `[0xB62C90] = [0x858624] / [0x85F3C0]`.
#[hook(addr = 0x84CC60, conv = cdecl, name = "__init_g_b62c90", expect = "D9 05 24 86 85 00")]
pub fn init_g_b62c90() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_85F3C0.get());
    UNKNOWN_B62C90.set(v.to_f32());
}

/// `__init_g_b62c94` (0x84CC80): `[0xB62C94] = [0x858628] / [0x85F3BC]`.
#[hook(addr = 0x84CC80, conv = cdecl, name = "__init_g_b62c94", expect = "D9 05 28 86 85 00")]
pub fn init_g_b62c94() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_AND_THREE_FIFTHS_85F3BC.get());
    UNKNOWN_B62C94.set(v.to_f32());
}

/// `__init_g_b62c98` (0x84CCA0): `[0xB62C98] = [0x858624] / ([0x85F3C0] * [0x85F3C0])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84CCA0, conv = cdecl, name = "__init_g_b62c98", expect = "D9 05 C0 F3 85 00")]
pub fn init_g_b62c98() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_85F3C0.get(),
        FIFTY_85F3C0.get(),
    );
    UNKNOWN_B62C98.set(v);
}

/// `__init_g_b62c9c` (0x84CCC0): `[0xB62C9C] = [0xB62C98] * [0x85862C]`.
#[hook(addr = 0x84CCC0, conv = cdecl, name = "__init_g_b62c9c", expect = "D9 05 98 2C B6 00")]
pub fn init_g_b62c9c() {
    let v = x(UNKNOWN_B62C98.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B62C9C.set(v.to_f32());
}

/// `__init_g_b62ca0` (0x84CCE0): `[0xB62CA0] = [0x858630] / [0x85F3C0]`.
#[hook(addr = 0x84CCE0, conv = cdecl, name = "__init_g_b62ca0", expect = "D9 05 30 86 85 00")]
pub fn init_g_b62ca0() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_85F3C0.get());
    UNKNOWN_B62CA0.set(v.to_f32());
}

/// `__init_g_b62ca8` (0x84CD00): `[0xB62CA8] = [0x85F3C8] * [0x858620]`.
#[hook(addr = 0x84CD00, conv = cdecl, name = "__init_g_b62ca8", expect = "D9 05 C8 F3 85 00")]
pub fn init_g_b62ca8() {
    let v = x(ONE_OVER_200_85F3C8.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B62CA8.set(v.to_f32());
}

/// `__init_g_b6b96c` (0x84CD40): `[0xB6B96C] = [0x85F43C] * [0x858620]`.
#[hook(addr = 0x84CD40, conv = cdecl, name = "__init_g_b6b96c", expect = "D9 05 3C F4 85 00")]
pub fn init_g_b6b96c() {
    let v = x(ONE_OVER_200_85F43C.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B6B96C.set(v.to_f32());
}

/// `__init_84cd60` (0x84CD60): `atexit(0x856370)`.
#[hook(addr = 0x84CD60, conv = cdecl, name = "__init_84cd60", expect = "68 70 63 85 00")]
pub fn init_84cd60() {
    atexit(0x856370);
}

/// `__init_g_b6ba08` (0x84CD70): `[0xB6BA08] = [0x860AE0] * [0x858620]`.
#[hook(addr = 0x84CD70, conv = cdecl, name = "__init_g_b6ba08", expect = "D9 05 E0 0A 86 00")]
pub fn init_g_b6ba08() {
    let v = x(ONE_TWO_HUNDREDTH_860AE0.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B6BA08.set(v.to_f32());
}

/// `__init_g_b6ba0c` (0x84CD90): `[0xB6BA0C] = [0x858624] / [0x860AE8]`.
#[hook(addr = 0x84CD90, conv = cdecl, name = "__init_g_b6ba0c", expect = "D9 05 24 86 85 00")]
pub fn init_g_b6ba0c() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_860AE8.get());
    UNKNOWN_B6BA0C.set(v.to_f32());
}

/// `__init_g_b6ba10` (0x84CDB0): `[0xB6BA10] = [0x858628] / [0x860AE4]`.
#[hook(addr = 0x84CDB0, conv = cdecl, name = "__init_g_b6ba10", expect = "D9 05 28 86 85 00")]
pub fn init_g_b6ba10() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_POINT_SIX_860AE4.get());
    UNKNOWN_B6BA10.set(v.to_f32());
}

/// `__init_g_b6ba14` (0x84CDD0): `[0xB6BA14] = [0x858624] / ([0x860AE8] * [0x860AE8])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84CDD0, conv = cdecl, name = "__init_g_b6ba14", expect = "D9 05 E8 0A 86 00")]
pub fn init_g_b6ba14() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_860AE8.get(),
        FIFTY_860AE8.get(),
    );
    UNKNOWN_B6BA14.set(v);
}

/// `__init_g_b6ba18` (0x84CDF0): `[0xB6BA18] = [0xB6BA14] * [0x85862C]`.
#[hook(addr = 0x84CDF0, conv = cdecl, name = "__init_g_b6ba18", expect = "D9 05 14 BA B6 00")]
pub fn init_g_b6ba18() {
    let v = x(UNKNOWN_B6BA14.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B6BA18.set(v.to_f32());
}

/// `__init_g_b6ba1c` (0x84CE10): `[0xB6BA1C] = [0x858630] / [0x860AE8]`.
#[hook(addr = 0x84CE10, conv = cdecl, name = "__init_g_b6ba1c", expect = "D9 05 30 86 85 00")]
pub fn init_g_b6ba1c() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_860AE8.get());
    UNKNOWN_B6BA1C.set(v.to_f32());
}

/// `__init_g_b6ba30` (0x84CEB0): `[0xB6BA30] = [0x8CBC64] - [0x8CBC60]`.
#[hook(addr = 0x84CEB0, conv = cdecl, name = "__init_g_b6ba30", expect = "D9 05 64 BC 8C 00")]
pub fn init_g_b6ba30() {
    let v = x(ONE_POINT_TWO_FIVE.get()).fsub_m(ONE_8CBC60.get());
    UNKNOWN_B6BA30.set(v.to_f32());
}

/// `__init_g_b6ba34` (0x84CED0): `[0xB6BA34] = [0xB6B9D4] - [0x8CBC68]`.
#[hook(addr = 0x84CED0, conv = cdecl, name = "__init_g_b6ba34", expect = "D9 05 D4 B9 B6 00")]
pub fn init_g_b6ba34() {
    let v = x(UNKNOWN_B6B9D4.get()).fsub_m(PE_VOL_BASE_4.get());
    UNKNOWN_B6BA34.set(v.to_f32());
}

/// `__init_g_b6ba48` (0x84CF60): `[0xB6BA48] = [0x8CBC84] - [0x8CBC80]`.
#[hook(addr = 0x84CF60, conv = cdecl, name = "__init_g_b6ba48", expect = "D9 05 84 BC 8C 00")]
pub fn init_g_b6ba48() {
    let v = x(ONE_POINT_TWO_FIVE_8CBC84.get()).fsub_m(ZERO_POINT_NINE_TWO_FIVE.get());
    UNKNOWN_B6BA48.set(v.to_f32());
}

/// `__init_g_b6ba4c` (0x84CF80): `[0xB6BA4C] = [0x8CBC88] - [0xB6B9D8]`.
#[hook(addr = 0x84CF80, conv = cdecl, name = "__init_g_b6ba4c", expect = "D9 05 88 BC 8C 00")]
pub fn init_g_b6ba4c() {
    let v = x(TWO_8CBC88.get()).fsub_m(PE_VOL_BASE_3.get());
    UNKNOWN_B6BA4C.set(v.to_f32());
}

/// `__init_g_b6ba60` (0x84D010): `[0xB6BA60] = [0x8CBCA0] - [0x8CBC9C]`.
#[hook(addr = 0x84D010, conv = cdecl, name = "__init_g_b6ba60", expect = "D9 05 A0 BC 8C 00")]
pub fn init_g_b6ba60() {
    let v = x(MINUS_ONE.get()).fsub_m(MINUS_TWO.get());
    UNKNOWN_B6BA60.set(v.to_f32());
}

/// `__init_g_b6ba7c` (0x84D0F0): `[0xB6BA7C] = [0x8CBF0C] - [0xB6BA00]`.
#[hook(addr = 0x84D0F0, conv = cdecl, name = "__init_g_b6ba7c", expect = "D9 05 0C BF 8C 00")]
pub fn init_g_b6ba7c() {
    let v = x(NINE.get()).fsub_m(UNKNOWN_B6BA00.get());
    UNKNOWN_B6BA7C.set(v.to_f32());
}

/// `__init_g_b6ba8c` (0x84D170): `[0xB6BA8C] = [0x8CBF78] - [0x8CBF74]`.
#[hook(addr = 0x84D170, conv = cdecl, name = "__init_g_b6ba8c", expect = "D9 05 78 BF 8C 00")]
pub fn init_g_b6ba8c() {
    let v = x(MINUS_FIVE.get()).fsub_m(MINUS_EIGHT_8CBF74.get());
    UNKNOWN_B6BA8C.set(v.to_f32());
}

/// `__init_g_b6ba98` (0x84D1F0): `[0xB6BA98] = [0x8CBFCC] - [0x8CBFC8]`.
#[hook(addr = 0x84D1F0, conv = cdecl, name = "__init_g_b6ba98", expect = "D9 05 CC BF 8C 00")]
pub fn init_g_b6ba98() {
    let v = x(MINUS_THREE.get()).fsub_m(MINUS_NINE_8CBFC8.get());
    UNKNOWN_B6BA98.set(v.to_f32());
}

/// `__init_g_b6badc` (0x84D330): `[0xB6BADC] = [0x862DE4] * [0x858620]`.
#[hook(addr = 0x84D330, conv = cdecl, name = "__init_g_b6badc", expect = "D9 05 E4 2D 86 00")]
pub fn init_g_b6badc() {
    let v = x(ONE_TWO_HUNDREDTH_862DE4.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B6BADC.set(v.to_f32());
}

/// `__init_g_b6bae0` (0x84D350): `[0xB6BAE0] = [0x862E08] * [0x858620]`.
#[hook(addr = 0x84D350, conv = cdecl, name = "__init_g_b6bae0", expect = "D9 05 08 2E 86 00")]
pub fn init_g_b6bae0() {
    let v = x(ONE_TWO_HUNDREDTH_862E08.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B6BAE0.set(v.to_f32());
}

/// `__init_g_b6bae4` (0x84D370): `[0xB6BAE4] = [0x858624] / [0x862E10]`.
#[hook(addr = 0x84D370, conv = cdecl, name = "__init_g_b6bae4", expect = "D9 05 24 86 85 00")]
pub fn init_g_b6bae4() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_862E10.get());
    UNKNOWN_B6BAE4.set(v.to_f32());
}

/// `__init_g_b6bae8` (0x84D390): `[0xB6BAE8] = [0x858628] / [0x862E0C]`.
#[hook(addr = 0x84D390, conv = cdecl, name = "__init_g_b6bae8", expect = "D9 05 28 86 85 00")]
pub fn init_g_b6bae8() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_POINT_SIX_862E0C.get());
    UNKNOWN_B6BAE8.set(v.to_f32());
}

/// `__init_g_b6baec` (0x84D3B0): `[0xB6BAEC] = [0x858624] / ([0x862E10] * [0x862E10])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84D3B0, conv = cdecl, name = "__init_g_b6baec", expect = "D9 05 10 2E 86 00")]
pub fn init_g_b6baec() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_862E10.get(),
        FIFTY_862E10.get(),
    );
    UNKNOWN_B6BAEC.set(v);
}

/// `__init_g_b6baf0` (0x84D3D0): `[0xB6BAF0] = [0xB6BAEC] * [0x85862C]`.
#[hook(addr = 0x84D3D0, conv = cdecl, name = "__init_g_b6baf0", expect = "D9 05 EC BA B6 00")]
pub fn init_g_b6baf0() {
    let v = x(UNKNOWN_B6BAEC.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B6BAF0.set(v.to_f32());
}

/// `__init_g_b6baf4` (0x84D3F0): `[0xB6BAF4] = [0x858630] / [0x862E10]`.
#[hook(addr = 0x84D3F0, conv = cdecl, name = "__init_g_b6baf4", expect = "D9 05 30 86 85 00")]
pub fn init_g_b6baf4() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_862E10.get());
    UNKNOWN_B6BAF4.set(v.to_f32());
}

/// `__init_g_b6bb00` (0x84D410): `[0xB6BB00] = [0x862E20] * [0x858620]`.
#[hook(addr = 0x84D410, conv = cdecl, name = "__init_g_b6bb00", expect = "D9 05 20 2E 86 00")]
pub fn init_g_b6bb00() {
    let v = x(ONE_TWO_HUNDREDTH_862E20.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B6BB00.set(v.to_f32());
}

/// `__init_g_b6bb04` (0x84D430): `[0xB6BB04] = [0x858624] / [0x862E28]`.
#[hook(addr = 0x84D430, conv = cdecl, name = "__init_g_b6bb04", expect = "D9 05 24 86 85 00")]
pub fn init_g_b6bb04() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_862E28.get());
    UNKNOWN_B6BB04.set(v.to_f32());
}

/// `__init_g_b6bb08` (0x84D450): `[0xB6BB08] = [0x858628] / [0x862E24]`.
#[hook(addr = 0x84D450, conv = cdecl, name = "__init_g_b6bb08", expect = "D9 05 28 86 85 00")]
pub fn init_g_b6bb08() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_POINT_SIX_862E24.get());
    UNKNOWN_B6BB08.set(v.to_f32());
}

/// `__init_g_b6bb0c` (0x84D470): `[0xB6BB0C] = [0x858624] / ([0x862E28] * [0x862E28])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84D470, conv = cdecl, name = "__init_g_b6bb0c", expect = "D9 05 28 2E 86 00")]
pub fn init_g_b6bb0c() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_862E28.get(),
        FIFTY_862E28.get(),
    );
    UNKNOWN_B6BB0C.set(v);
}

/// `__init_g_b6bb10` (0x84D490): `[0xB6BB10] = [0xB6BB0C] * [0x85862C]`.
#[hook(addr = 0x84D490, conv = cdecl, name = "__init_g_b6bb10", expect = "D9 05 0C BB B6 00")]
pub fn init_g_b6bb10() {
    let v = x(UNKNOWN_B6BB0C.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B6BB10.set(v.to_f32());
}

/// `__init_g_b6bb14` (0x84D4B0): `[0xB6BB14] = [0x858630] / [0x862E28]`.
#[hook(addr = 0x84D4B0, conv = cdecl, name = "__init_g_b6bb14", expect = "D9 05 30 86 85 00")]
pub fn init_g_b6bb14() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_862E28.get());
    UNKNOWN_B6BB14.set(v.to_f32());
}

/// `__init_g_b6bc78` (0x84D510): `[0xB6BC78] = [0x862E48] * [0x858620]`.
#[hook(addr = 0x84D510, conv = cdecl, name = "__init_g_b6bc78", expect = "D9 05 48 2E 86 00")]
pub fn init_g_b6bc78() {
    let v = x(ONE_TWO_HUNDREDTH_862E48.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_B6BC78.set(v.to_f32());
}

/// `__init_g_b6bc7c` (0x84D530): `[0xB6BC7C] = [0x858624] / [0x862E50]`.
#[hook(addr = 0x84D530, conv = cdecl, name = "__init_g_b6bc7c", expect = "D9 05 24 86 85 00")]
pub fn init_g_b6bc7c() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_862E50.get());
    UNKNOWN_B6BC7C.set(v.to_f32());
}

/// `__init_g_b6bc80` (0x84D550): `[0xB6BC80] = [0x858628] / [0x862E4C]`.
#[hook(addr = 0x84D550, conv = cdecl, name = "__init_g_b6bc80", expect = "D9 05 28 86 85 00")]
pub fn init_g_b6bc80() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_POINT_SIX_862E4C.get());
    UNKNOWN_B6BC80.set(v.to_f32());
}

/// `__init_g_b6bc84` (0x84D570): `[0xB6BC84] = [0x858624] / ([0x862E50] * [0x862E50])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x84D570, conv = cdecl, name = "__init_g_b6bc84", expect = "D9 05 50 2E 86 00")]
pub fn init_g_b6bc84() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_862E50.get(),
        FIFTY_862E50.get(),
    );
    UNKNOWN_B6BC84.set(v);
}

/// `__init_g_b6bc88` (0x84D590): `[0xB6BC88] = [0xB6BC84] * [0x85862C]`.
#[hook(addr = 0x84D590, conv = cdecl, name = "__init_g_b6bc88", expect = "D9 05 84 BC B6 00")]
pub fn init_g_b6bc88() {
    let v = x(UNKNOWN_B6BC84.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_B6BC88.set(v.to_f32());
}

/// `__init_g_b6bc8c` (0x84D5B0): `[0xB6BC8C] = [0x858630] / [0x862E50]`.
#[hook(addr = 0x84D5B0, conv = cdecl, name = "__init_g_b6bc8c", expect = "D9 05 30 86 85 00")]
pub fn init_g_b6bc8c() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_862E50.get());
    UNKNOWN_B6BC8C.set(v.to_f32());
}

/// `__init_g_bd00e0` (0x850200): `[0xBD00E0] = [0x868B34] * [0x858620]`.
#[hook(addr = 0x850200, conv = cdecl, name = "__init_g_bd00e0", expect = "D9 05 34 8B 86 00")]
pub fn init_g_bd00e0() {
    let v = x(ONE_TWO_HUNDREDTH_868B34.get()).fmul_m(g::<f32>(0x858620).read());
    UNKNOWN_BD00E0.set(v.to_f32());
}

/// `__init_g_bd00e4` (0x850220): `[0xBD00E4] = [0x858624] / [0x868B3C]`.
#[hook(addr = 0x850220, conv = cdecl, name = "__init_g_bd00e4", expect = "D9 05 24 86 85 00")]
pub fn init_g_bd00e4() {
    let v = x(g::<f32>(0x858624).read()).fdiv_m(FIFTY_868B3C.get());
    UNKNOWN_BD00E4.set(v.to_f32());
}

/// `__init_g_bd00e8` (0x850240): `[0xBD00E8] = [0x858628] / [0x868B38]`.
#[hook(addr = 0x850240, conv = cdecl, name = "__init_g_bd00e8", expect = "D9 05 28 86 85 00")]
pub fn init_g_bd00e8() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_POINT_SIX_868B38.get());
    UNKNOWN_BD00E8.set(v.to_f32());
}

/// `__init_g_bd00ec` (0x850260): `[0xBD00EC] = [0x858624] / ([0x868B3C] * [0x868B3C])` (the product stays in ST0, see `div_of_product`).
#[hook(addr = 0x850260, conv = cdecl, name = "__init_g_bd00ec", expect = "D9 05 3C 8B 86 00")]
pub fn init_g_bd00ec() {
    let v = div_of_product(
        g::<f32>(0x858624).read(),
        FIFTY_868B3C.get(),
        FIFTY_868B3C.get(),
    );
    UNKNOWN_BD00EC.set(v);
}

/// `__init_g_bd00f0` (0x850280): `[0xBD00F0] = [0xBD00EC] * [0x85862C]`.
#[hook(addr = 0x850280, conv = cdecl, name = "__init_g_bd00f0", expect = "D9 05 EC 00 BD 00")]
pub fn init_g_bd00f0() {
    let v = x(UNKNOWN_BD00EC.get()).fmul_m(g::<f32>(0x85862C).read());
    UNKNOWN_BD00F0.set(v.to_f32());
}

/// `__init_g_bd00f4` (0x8502A0): `[0xBD00F4] = [0x858630] / [0x868B3C]`.
#[hook(addr = 0x8502A0, conv = cdecl, name = "__init_g_bd00f4", expect = "D9 05 30 86 85 00")]
pub fn init_g_bd00f4() {
    let v = x(g::<f32>(0x858630).read()).fdiv_m(FIFTY_868B3C.get());
    UNKNOWN_BD00F4.set(v.to_f32());
}

/// `__init_g_c0b1d8` (0x851600): `[0xC0B1D8] = [0x858628] / [0x86CF0C]`.
#[hook(addr = 0x851600, conv = cdecl, name = "__init_g_c0b1d8", expect = "D9 05 28 86 85 00")]
pub fn init_g_c0b1d8() {
    let v = x(g::<f32>(0x858628).read()).fdiv_m(THREE_POINT_SIX_86CF0C.get());
    UNKNOWN_C0B1D8.set(v.to_f32());
}

// ---------------------------------------------------------------------------------------------------
// Game-side members
// ---------------------------------------------------------------------------------------------------

/// `CTimer::m_UserPause` (0xB7CB49)
const TIMER_USER_PAUSE: usize = 0xB7CB49;
/// `CTimer::m_CodePause` (0xB7CB48)
const TIMER_CODE_PAUSE: usize = 0xB7CB48;
/// `CTimer::m_snTimeInMilliseconds` (0xB7CB84)
const TIMER_MS: usize = 0xB7CB84;
/// `CAEPoliceScannerAudioEntity::s_nScannerPlaybackState` (0xB61D4C, int16)
const PS_PLAYBACK_STATE: usize = 0xB61D4C;

fn game_paused() -> bool {
    g::<u8>(TIMER_USER_PAUSE).read() != 0 || g::<u8>(TIMER_CODE_PAUSE).read() != 0
}
orig! {
    /// `CAEPoliceScannerAudioEntity::StopScanner(bool)` (0x4E6DC0)
    fn ps_stop_scanner(b: u32) = cdecl 0x4E6DC0 => unported;
}

#[hook]
impl AeAmbienceTrackManager {
    /// +0xC, +0x10 = -1; +0, +1, +2 = 0; +0x14 = 0; +3 = 0xFF. Returns the original's EAX (0); EDX (-1) is
    /// not modelled (the only caller, `CAudioEngine::Reset`, overwrites it).
    #[hook(addr = 0x4D6CA0, conv = thiscall, name = "CAEAmbienceTrackManager::Reset", expect = "33 C0 83 CA FF")]
    pub fn reset(self) -> u32 {
        self.special_mission_ambience_track_id().write(-1);
        self.override_radio().write(false);
        self.last_ambience_overrode_radio().write(false);
        self.prev_ambience_play_time_ms().write(-1);
        self.prev_ambience_stop_time_ms().write(0);
        self.start_ambience_at_beginning().write(false);
        self.ambience_radio_station().write(0xFF);
        0
    }
}

#[hook]
impl AeCutsceneTrackManager {
    /// `this[+1] = pause`.
    #[hook(addr = 0x4DBF00, conv = thiscall, name = "CAECutsceneTrackManager::PauseTrack", expect = "8A 44 24 04 88 41 01")]
    pub fn pause_track(self, pause: u8) {
        self.paused().write_raw(pause);
    }

    /// Frequency factor 0.0 while the game or the track (+1) is paused, else 1.0, on channel 0 of slot
    /// `(int16)this[+4]`.
    #[hook(addr = 0x4DBF60, conv = thiscall, name = "CAECutsceneTrackManager::CheckForPause", expect = "51 A0 49 CB B7 00")]
    pub fn check_for_pause(self) {
        let factor: u32 = if game_paused() || self.paused().read() {
            0
        } else {
            0x3F80_0000
        };
        let slot = rd::<i16>(self.into(), 4) as i32 as u32;
        audio_hardware().set_channel_frequency_scaling_factor(slot, 0, factor);
    }
}

#[hook]
impl AeFrontendAudioEntity {
    /// Byte +0x1CC while the game is paused, else +0x124 (the `m_bRadioTuneSound*` flags).
    #[hook(addr = 0x4DD480, conv = thiscall, name = "CAEFrontendAudioEntity::IsRadioTuneSoundActive", expect = "A0 49 CB B7 00")]
    pub fn is_radio_tune_sound_active(self) -> u8 {
        if game_paused() {
            rd::<u8>(self.into(), 0x1CC)
        } else {
            rd::<u8>(self.into(), 0x124)
        }
    }
}

#[hook]
impl AeRadioTrackManager {
    /// Entry `nop; jmp` into the `.text` chunk 0x405FF5. Station byte +0xE9, 0xFF (none) reported as 13
    /// (radio off).
    #[hook(addr = 0x4E83F0, conv = thiscall, name = "CAERadioTrackManager::GetCurrentRadioStationID", expect = "90 E9 FF DB F1 FF")]
    pub fn get_current_radio_station_id(self) -> u8 {
        let id = self.active_settings().station_id().read();
        if id == 0xFF { 13 } else { id }
    }

    /// Bytes +0xAD and +0xE9.
    #[hook(addr = 0x4E8330, conv = thiscall, name = "CAERadioTrackManager::InitialiseRadioStationID", expect = "8A 44 24 04 88 81 AD 00 00 00")]
    pub fn initialise_radio_station_id(self, id: u8) {
        self.requested_settings().station_id().write(id);
        self.active_settings().station_id().write(id);
    }

    /// Station 12 becomes 13 while the word at 0xB6B976 is 0; while the game is paused it stores the
    /// station at +0x78 and the pause-mode time at +0x5C, else at +0x7C (sign-extended).
    #[hook(addr = 0x4E8290, conv = thiscall, name = "CAERadioTrackManager::RetuneRadio", expect = "8A 44 24 04 3C 0C")]
    pub fn retune_radio(self, station: u8) {
        let mut s = station;
        if s == 12 && USER_TRACKS_WORD.get() == 0 {
            s = 13;
        }
        if game_paused() {
            self.radio_station_menu_request().write(i32::from(s as i8));
            self.retune_started_time().write(TIME_MS_PAUSE_MODE.get());
        } else {
            self.radio_station_script_request().write(i32::from(s as i8));
        }
    }

    /// Stats bytes 0xB62C58..0xB62C5A = 0xFF, 0xB62C5B..0xB62C71 = 0 (store order of the bytes: 0xB62C71,
    /// 5A, 59, 58, then 70 down to 5B).
    #[hook(addr = 0x4E8200, conv = thiscall, name = "CAERadioTrackManager::ResetStatistics", expect = "32 C0 80 C9 FF")]
    pub fn reset_statistics(self) {
        STATS_CITIES_PASSED.set(0);
        STATS_LAST_HIT_GAME_CLOCK_DAYS.set(0xFF);
        STATS_LAST_HIT_GAME_CLOCK_HOURS.set(0xFF);
        g::<u8>(0xB62C58).write(0xFF);
        for a in (0xB62C5B..=0xB62C70usize).rev() {
            g::<u8>(a).write(0);
        }
    }
}

/// `CAEPoliceScannerAudioEntity::DisableScanner(bool, bool)` (0x4E71B0): sets `s_bScannerDisabled`; when
/// asked to stop and a dialogue is playing for a controlling entity, `StopScanner(arg2)` (the argument
/// dword passed through).
#[hook(addr = 0x4E71B0, conv = cdecl, name = "CAEPoliceScannerAudioEntity::DisableScanner", expect = "8A 44 24 04 84 C0")]
pub fn ps_disable_scanner(stop: u32, b: u32) {
    PS_SCANNER_DISABLED.set(1);
    if stop as u8 != 0 && g::<i16>(PS_PLAYBACK_STATE).read() != 0 && PS_CONTROLLING.get() != 0 {
        ps_stop_scanner(b);
    }
}

/// `CAEPoliceScannerAudioEntity::CanWePlayNewScannerDialogue()` (0x4E6C00): no playback, the next
/// dialogue time reached (unsigned), the byte 0xB6F065 clear and the scanner enabled.
#[hook(addr = 0x4E6C00, conv = cdecl, name = "CAEPoliceScannerAudioEntity::CanWePlayNewScannerDialogue", expect = "66 83 3D 4C 1D B6 00 00")]
pub fn ps_can_we_play_new_scanner_dialogue() -> u8 {
    if g::<i16>(PS_PLAYBACK_STATE).read() != 0 {
        return 0;
    }
    if TIME_MS.get() < PS_NEXT_DIALOGUE_TIME.get() {
        return 0;
    }
    if g::<u8>(0xB6F065).read() != 0 {
        return 0;
    }
    u8::from(PS_SCANNER_DISABLED.get() == 0)
}
use sa_world::bindings::entity_clean_up_old_reference;

#[hook]
impl AeScriptAudioEntity {
    /// 1 for slots >= 4 or a negative bank (+0xA8 of the slot's 32-byte record); else the hardware's sound
    /// loading status when the sound id (+0xAC) is >= 0, its bank loading status otherwise (bank slot `slot
    /// + 26`). The original's pushed slot words carry leftover upper halves (EAX's / the caller's EDX);
    /// both callees read only the low word.
    #[hook(addr = 0x4EBF60, conv = thiscall, name = "CAEScriptAudioEntity::GetMissionAudioLoadingStatus", expect = "8A 54 24 04 80 FA 04")]
    pub fn get_mission_audio_loading_status(self, slot: u8) -> u8 {
        if slot >= 4 {
            return 1;
        }
        let rec = self.ptr().byte_add(isize::from(slot) * 32);
        if rd::<i32>(rec, 0xA8) < 0 {
            return 1;
        }
        let bank = u32::from(rd::<u16>(rec, 0xA8));
        let bank_slot = u32::from(slot) + 0x1A;
        if rd::<i32>(rec, 0xAC) >= 0 {
            let sound = u32::from(rd::<u16>(rec, 0xAC));
            audio_hardware().get_sound_loading_status(bank, sound, bank_slot)
        } else {
            audio_hardware().get_sound_bank_loading_status(bank, bank_slot)
        }
    }

    /// For slots < 4 cancels the sounds of bank slot `slot + 26` (with the flag 1), then clears the slot
    /// record: +0x9C = 0, position (+0x90, +0x94, +0x98) = -1000.0, +0xA0 = 0 (the bytes' store order). The
    /// original's bank-slot dword carries EAX's leftover upper half; the callee reads only the low word.
    #[hook(addr = 0x4EC040, conv = thiscall, name = "CAEScriptAudioEntity::ClearMissionAudio", expect = "83 EC 0C 53 8A 5C 24 14")]
    pub fn clear_mission_audio(self, slot: u32) {
        let slot = slot as u8;
        if slot >= 4 {
            return;
        }
        sound_manager().cancel_sounds_in_bank_slot(u32::from(slot) + 0x1A, 1);
        let rec = self.ptr().byte_add(isize::from(slot) * 32);
        const MINUS_1000: u32 = 0xC47A_0000;
        wr::<u32>(rec, 0x9C, 0);
        wr::<u32>(rec, 0x90, MINUS_1000);
        wr::<u32>(rec, 0xA0, 0);
        wr::<u32>(rec, 0x94, MINUS_1000);
        wr::<u32>(rec, 0x98, MINUS_1000);
    }

    /// `ClearMissionAudio(0..3)`, then +0x7C = 0, +0x110 = 0, +0x7D = 0, +0x8C = 2.0.
    #[hook(addr = 0x4EC150, conv = thiscall, name = "CAEScriptAudioEntity::Reset", expect = "56 57 8B F9 33 F6")]
    pub fn reset(self) {
        for i in 0..4u32 {
            self.clear_mission_audio(i);
        }
        self.mini_game_one_shot_triggered().write(false);
        self.crane().write(None);
        self.in_a_crane().write(false);
        self.mission_sound_envelope_phase().write(f32::from_bits(0x4000_0000));
    }
}

#[hook]
impl AeSoundManager {
    /// For each of the 300 sounds (+0xC, 0x74 bytes each) in use (word +0x50): word +0x60 = 1 (stop
    /// request), then a registered physical entity (+0) is released (`CleanUpOldReference(&sound.entity)`)
    /// and cleared.
    #[hook(addr = 0x4EF4D0, conv = thiscall, name = "CAESoundManager::Reset", expect = "56 57 8D 71 0C")]
    pub fn reset(self) {
        let mut s = self.virtually_playing_sound_list().at(0).physical_entity().ptr();
        for _ in 0..300 {
            if rd::<u16>(s, 0x50) != 0 {
                wr::<u16>(s, 0x60, 1);
                let e = rd::<GPtr<u8>>(s, 0);
                if !e.is_null() {
                    entity_clean_up_old_reference(e.into(), s.cast::<u8>());
                    wr::<u32>(s, 0, 0);
                }
            }
            s = s.byte_add(0x74);
        }
    }
}

/// `CAESoundManager::GetVirtualChannelForPhysicalChannel(int16 physical)` (0x4EF630): -1 when
/// `physical - first channel (+2)` is negative (16-bit) or not below the channel count (+0); else the
/// word entry of the table at +0x87F4. AX only (the upper half of EAX is path-dependent).
/// AX-only result (the upper EAX is the caller's leftover on some paths): hooked by PORT-AUDIO-3 through an
/// `sa_core::abi::Ax` wrapper in `port3_lead.rs`.
pub fn sm_get_virtual_channel_for_physical_channel(this: AeSoundManager, physical: u32) -> u16 {
    let idx = (physical as u16).wrapping_sub(this.audio_hardware_handle().read() as u16) as i16;
    if idx < 0 || i32::from(idx) >= i32::from(this.num_allocated_physical_channels().read()) {
        return 0xFFFF;
    }
    let table = this.physically_playing_sound_list().read();
    rd::<u16>(table, isize::from(idx) * 2)
}

/// Shifts a radio index history (`n` dwords, newest first) down by one and stores `index` at the front,
/// unless it is already the newest entry. Returns whether it stored.
fn push_history(base: usize, n: usize, index: u32) -> bool {
    if g::<u32>(base).read() == index {
        return false;
    }
    for i in (1..n).rev() {
        let v = g::<u32>(base + (i - 1) * 4).read();
        g::<u32>(base + i * 4).write(v);
    }
    g::<u32>(base).write(index);
    true
}

#[hook]
impl AeRadioTrackManager {
    /// The station's 8-entry history at 0xB62980 (`this` unused).
    #[hook(addr = 0x4E9720, conv = thiscall, name = "CAERadioTrackManager::AddIdentIndexToHistory", expect = "0F BE 4C 24 04")]
    pub fn add_ident_index_to_history(self, station: u32, index: u32) {
        let base = (0xB62980 + (i32::from(station as i8) << 5)) as u32 as usize;
        push_history(base, 8, index);
    }

    /// The station's 40-entry history at 0xB620C0; after a store `this[station + 8] = 0`.
    #[hook(addr = 0x4E9760, conv = thiscall, name = "CAERadioTrackManager::AddAdvertIndexToHistory", expect = "53 8B 5C 24 0C")]
    pub fn add_advert_index_to_history(self, station: u32, index: u32) {
        let st = i32::from(station as i8);
        let base = (0xB620C0 + st * 160) as u32 as usize;
        if push_history(base, 40, index) {
            wr::<u8>(self.into(), st as isize + 8, 0);
        }
    }

    /// The station's 15-entry history at 0xB61D78; after a store `this[station + 8] = 0`.
    #[hook(addr = 0x4E97B0, conv = thiscall, name = "CAERadioTrackManager::AddDJBanterIndexToHistory", expect = "53 8B 5C 24 0C")]
    pub fn add_dj_banter_index_to_history(self, station: u32, index: u32) {
        let st = i32::from(station as i8);
        let base = (0xB61D78 + st * 60) as u32 as usize;
        if push_history(base, 15, index) {
            wr::<u8>(self.into(), st as isize + 8, 0);
        }
    }
}

#[hook]
impl AeMp3BankLoader {
    /// Initialised (+0x14) and the slot's bank (`(int16)` word +0x10 of the 0x12D4-byte slot record at
    /// `*this`) equals `bank`.
    #[hook(addr = 0x4E0250, conv = thiscall, name = "CAEMP3BankLoader::GetSoundBankLoadingStatus", expect = "8A 41 14 84 C0")]
    pub fn get_sound_bank_loading_status(self, bank: u32, slot: u32) -> u8 {
        if !self.is_initialised().read() {
            return 0;
        }
        let slots = self.bank_slots().get();
        let rec = slots.ptr().byte_add((i32::from(slot as i16).wrapping_mul(0x12D4)) as isize);
        u8::from(i32::from(rd::<i16>(rec, 0x10)) == i32::from(bank as u16))
    }

    /// The bank is loaded in the slot (as `GetSoundBankLoadingStatus`) and the slot's sound word (+0x66C +
    /// 2*slot) equals `sound` (signed vs zero-extended compares, as the bytes).
    #[hook(addr = 0x4E0400, conv = thiscall, name = "CAEMP3BankLoader::GetSoundLoadingStatus", expect = "8A 41 14 84 C0")]
    pub fn get_sound_loading_status(self, bank: u32, sound: u32, slot: u32) -> u8 {
        if !self.is_initialised().read() {
            return 0;
        }
        let s = i32::from(slot as i16);
        let slots = self.bank_slots().get();
        let rec = slots.ptr().byte_add(s.wrapping_mul(0x12D4) as isize);
        if i32::from(rd::<i16>(rec, 0x10)) != i32::from(bank as u16) {
            return 0;
        }
        u8::from(i32::from(rd::<i16>(self.into(), (0x66C + s * 2) as isize)) == i32::from(sound as u16))
    }
}

/// Slot record (0x12D4 bytes) `slot` of the MP3 bank loader (array at `*this`).
fn mp3_slot(this: GPtr<u8>, slot: i32) -> GPtr<u8> {
    rd::<GPtr<u8>>(this, 0).byte_add(slot.wrapping_mul(0x12D4) as isize)
}

#[hook]
impl AeBankLoader {
    /// `&lookups(+4)[bank]` (12 bytes each) when initialised (+0x14) and `bank < (int16)` count (+0xE),
    /// else null.
    #[hook(addr = 0x4E01B0, conv = thiscall, name = "CAEBankLoader::GetBankLookup", expect = "8A 41 14 84 C0")]
    pub fn get_bank_lookup(self, bank: u32) -> u32 {
        if !self.is_initialised().read() {
            return 0;
        }
        let b = i32::from(bank as u16);
        if b >= i32::from(self.bank_lkup_cnt().read() as i16) {
            return 0;
        }
        self.bank_lkups().bits().read().wrapping_add((b * 12) as u32)
    }
}

#[hook]
impl AeMp3BankLoader {
    /// `[0x858B50]` when not initialised; else the sound's int16 headroom (+0x1E of its 12-byte entry in
    /// the slot record) * 0.01 (`[0x858C58]`, ST0). The original also stores the int in its own argument
    /// slot (`[esp+8]`, popped by the return; not modelled).
    #[hook(addr = 0x4E01E0, conv = thiscall, name = "CAEMP3BankLoader::GetSoundHeadroom", expect = "8A 41 14 84 C0")]
    pub fn get_sound_headroom(self, sound: u32, slot: u32) -> f32 {
        if !self.is_initialised().read() {
            return g::<f32>(0x858B50).read();
        }
        let rec = mp3_slot(self.into(), i32::from(slot as i16));
        let v = i32::from(rd::<i16>(rec, i32::from(sound as u16) as isize * 12 + 0x1E));
        crate::common::xi(v).fmul_m(g::<f32>(0x858C58).read()).to_f32()
    }

    /// Initialised and the slot's `(int16)` bank word (+0x10) equals `bank`.
    #[hook(addr = 0x4E0220, conv = thiscall, name = "CAEMP3BankLoader::IsSoundBankLoaded", expect = "8A 41 14 84 C0")]
    pub fn is_sound_bank_loaded(self, bank: u32, slot: u32) -> u8 {
        if !self.is_initialised().read() {
            return 0;
        }
        let rec = mp3_slot(self.into(), i32::from(slot as i16));
        u8::from(i32::from(rd::<i16>(rec, 0x10)) == i32::from(bank as u16))
    }

    /// -1 when not initialised, else the dword at +0x18 of the sound's 12-byte entry in the slot record.
    #[hook(addr = 0x4E0380, conv = thiscall, name = "CAEMP3BankLoader::GetLoopOffset", expect = "8A 41 14 84 C0")]
    pub fn get_loop_offset(self, sound: u32, slot: u32) -> u32 {
        if !self.is_initialised().read() {
            return 0xFFFF_FFFF;
        }
        let rec = mp3_slot(self.into(), i32::from(slot as i16));
        rd::<u32>(rec, (i32::from(sound as u16) + 2) as isize * 12)
    }

    /// Same bytes as `GetSoundLoadingStatus` (0x4E0400).
    #[hook(addr = 0x4E03B0, conv = thiscall, name = "CAEMP3BankLoader::IsSoundLoaded", expect = "8A 41 14 84 C0")]
    pub fn is_sound_loaded(self, bank: u32, sound: u32, slot: u32) -> u8 {
        self.get_sound_loading_status_port(bank, sound, slot)
    }

    /// Null (and `*size` untouched) when not initialised; null and `*size = 0` when `slot >= (int16)` count
    /// (+0xC); else `*size` = the slot record's +4 and the result its +0 (re-read after the store) + the
    /// buffer base +0x1C.
    #[hook(addr = 0x4DFDE0, conv = thiscall, name = "CAEMP3BankLoader::GetBankSlotBuffer", expect = "8A 41 14 84 C0")]
    pub fn get_bank_slot_buffer(self, slot: u32, size: GPtr<u32>) -> u32 {
        if !self.is_initialised().read() {
            return 0;
        }
        let s = i32::from(slot as u16);
        if s >= i32::from(self.bank_slot_cnt().read() as i16) {
            size.write(0);
            return 0;
        }
        size.write(rd::<u32>(mp3_slot(self.into(), s), 4));
        rd::<u32>(mp3_slot(self.into(), s), 0).wrapping_add(self.buffer().bits().read())
    }
}

#[hook]
impl AeUserRadioTrackManager {
    /// -1 without tracks (word +6) or for play modes other than 0..2; mode 2 (sequential): `(index + 1) %
    /// count`; modes 0/1 (random): `CAEAudioUtility::GetRandomNumberInRange(0, count - 1)` redrawn while it
    /// repeats the current index and more than one track exists. The result is stored at 0xBA67F4.
    #[hook(addr = 0x4F3250, conv = thiscall, name = "CAEUserRadioTrackManager::SelectUserTrackIndex", expect = "56 8B F1 66 8B 4E 06")]
    pub fn select_user_track_index(self) -> u32 {
        let count = self.user_tracks_count().read();
        if count == 0 {
            return 0xFFFF_FFFF;
        }
        let mode = MENU_RADIO_MODE.ptr().cast::<i8>().read();
        if mode < 0 {
            return 0xFFFF_FFFF;
        }
        if mode <= 1 {
            let mut r;
            let mut n = count;
            loop {
                r = crate::common::ae_random_int(0, i32::from(n) - 1) as u32;
                let c = self.user_tracks_count().read();
                if c <= 1 || r != MENU_USER_TRACK_INDEX.get() {
                    break;
                }
                n = c;
            }
            MENU_USER_TRACK_INDEX.set(r);
            return r;
        }
        if mode != 2 {
            return 0xFFFF_FFFF;
        }
        let r = MENU_USER_TRACK_INDEX.get().wrapping_add(1) % u32::from(count);
        MENU_USER_TRACK_INDEX.set(r);
        r
    }
}
const PS_CF8: usize = 0xB61CF8; // dword
const PS_SLOTS: usize = 0xB61D14; // int16[5..]
const PS_LIST_A: usize = 0xB61D34; // 5 dwords (s_SlotState / bank-sound pairs)
const PS_LIST_B: usize = 0xB61D20; // 5 dwords

use crate::bindings::sound_set_flags;
use crate::bindings::sound_stop_and_forget as sound_stop_sound_and_forget;
use sa_core::bindings::audio_report_frontend_event as engine_report_frontend_audio_event;
use crate::bindings::ps_finished_playing_call;
orig! {
    /// `CAEPoliceScannerAudioEntity::PlayLoadedDialogue()` (0x4E6F60)
    fn ps_play_loaded_dialogue(this: GPtr<u8>) = thiscall 0x4E6F60 => unported;
    /// `CAEPoliceScannerAudioEntity::PopulateScannerDialogueLists(const int16* banks, const int16* sounds)` (0x4E6B60)
    fn ps_populate_lists_call(a: u32, b: u32) = cdecl 0x4E6B60 => ps_populate_scanner_dialogue_lists;
    /// `CAEPoliceScannerAudioEntity::PrepSlots()` (0x4E6BC0)
    fn ps_prep_slots_call() = cdecl 0x4E6BC0 => ps_prep_slots;
}

/// `CAEPoliceScannerAudioEntity::PrepSlots()` (0x4E6BC0): when a list is set (0xB61D10), for each of its 5
/// int16 pairs the slot word (0xB61D14 + 2i) is 1 if either word is negative, else 0.
#[hook(addr = 0x4E6BC0, conv = cdecl, name = "CAEPoliceScannerAudioEntity::PrepSlots", expect = "A1 10 1D B6 00")]
pub fn ps_prep_slots() {
    let list = PS_CURRENT_SLOTS.get();
    if list == 0 {
        return;
    }
    for i in 0..5usize {
        let e = g::<i16>(list as usize + i * 4);
        let neg = e.read() < 0 || e.byte_add(2).read() < 0;
        g::<u16>(PS_SLOTS + i * 2).write(u16::from(neg));
    }
}

/// `CAEPoliceScannerAudioEntity::FinishedPlayingScannerDialogue()` (0x4E6C30): reports frontend event
/// 0x30 (volume 0.0, speed 1.0), then resets the scanner state: slot words (0xB61D14..0xB61D1D) = 1, next
/// dialogue time = now + `[0x8C8140]`, state/controller/list/flags = 0 and the two dialogue lists
/// (0xB61D20, 0xB61D34; 5 int16 pairs each) = -1, in the bytes' store order.
#[hook(addr = 0x4E6C30, conv = cdecl, name = "CAEPoliceScannerAudioEntity::FinishedPlayingScannerDialogue", expect = "53 68 00 00 80 3F")]
pub fn ps_finished_playing_scanner_dialogue() {
    engine_report_frontend_audio_event(GPtr::from(audio_engine()), 0x30, f32::from_bits(0), f32::from_bits(0x3F80_0000));
    let delay = UNKNOWN_8C8140.get();
    let now = TIME_MS.get();
    SLOT_STATE.set(0x10001);
    g::<u32>(PS_SLOTS + 4).write(0x10001);
    PS_NEXT_DIALOGUE_TIME.set(now.wrapping_add(delay));
    g::<u16>(PS_PLAYBACK_STATE).write(0);
    PS_CONTROLLING.set(0);
    PS_CURRENT_SLOTS.set(0);
    PS_STOPPING_SCANNER.set(0);
    g::<u32>(PS_CF8).write(0);
    g::<u16>(PS_SLOTS + 8).write(1);
    for i in 0..5usize {
        g::<u16>(PS_LIST_A + 2 + i * 4).write(0xFFFF);
        g::<u16>(PS_LIST_A + i * 4).write(0xFFFF);
        g::<u16>(PS_LIST_B + 2 + i * 4).write(0xFFFF);
        g::<u16>(PS_LIST_B + i * 4).write(0xFFFF);
    }
}

/// `CAEPoliceScannerAudioEntity::PopulateScannerDialogueLists(a, b)` (0x4E6B60): while no dialogue plays,
/// copies 5 dwords from `a` to 0xB61D34 and from `b` to 0xB61D20 (interleaved per index, as the bytes).
#[hook(addr = 0x4E6B60, conv = cdecl, name = "CAEPoliceScannerAudioEntity::PopulateScannerDialogueLists", expect = "66 83 3D 4C 1D B6 00 00")]
pub fn ps_populate_scanner_dialogue_lists(a: u32, b: u32) {
    if g::<i16>(PS_PLAYBACK_STATE).read() != 0 {
        return;
    }
    for i in 0..5u32 {
        let v = g::<u32>(a.wrapping_add(i * 4) as usize).read();
        g::<u32>(PS_LIST_A + i as usize * 4).write(v);
        let w = g::<u32>(b.wrapping_add(i * 4) as usize).read();
        g::<u32>(PS_LIST_B + i as usize * 4).write(w);
    }
}

/// `CAEPoliceScannerAudioEntity::Reset()` (0x4E6E90): while a dialogue plays, sets the stopping flag,
/// stops and forgets the scanner sound (0xB61D00) and runs `FinishedPlayingScannerDialogue`; then (tail
/// jump) runs it once more.
#[hook(addr = 0x4E6E90, conv = cdecl, name = "CAEPoliceScannerAudioEntity::Reset", expect = "66 83 3D 4C 1D B6 00 00")]
pub fn ps_reset() {
    if g::<i16>(PS_PLAYBACK_STATE).read() != 0 {
        let sound = g::<GPtr<u8>>(PS_SOUND.addr() as usize).read();
        PS_STOPPING_SCANNER.set(1);
        if !sound.is_null() {
            sound_stop_sound_and_forget(sound);
            PS_SOUND.set(0);
        }
        ps_finished_playing_call();
    }
    ps_finished_playing_call();
}

/// `CAEPoliceScannerAudioEntity::PlayPoliceScannerDialogue(a, b)` (0x4E6ED0): when no dialogue plays, the
/// next dialogue time is reached, the byte 0xB6F065 is clear and the scanner is enabled: fills the lists,
/// takes control (`this`), state 2 and the two start times (now + `[0x8C8144]` / `[0x8C8148]`, `now` read
/// before the calls).
#[hook(addr = 0x4E6ED0, conv = thiscall, name = "CAEPoliceScannerAudioEntity::PlayPoliceScannerDialogue", expect = "66 83 3D 4C 1D B6 00 00")]
pub fn ps_play_police_scanner_dialogue(this: GPtr<u8>, a: u32, b: u32) {
    if g::<i16>(PS_PLAYBACK_STATE).read() != 0 {
        return;
    }
    let now = TIME_MS.get();
    if now < PS_NEXT_DIALOGUE_TIME.get()
        || g::<u8>(0xB6F065).read() != 0
        || PS_SCANNER_DISABLED.get() != 0
    {
        return;
    }
    ps_populate_lists_call(a, b);
    g::<GPtr<u8>>(PS_CONTROLLING.addr() as usize).write(this);
    SECTION_PLAYING.set(0);
    PS_CURRENT_SLOTS.set(PS_LIST_A as u32);
    ps_prep_slots_call();
    let d0 = UNKNOWN_8C8144.get();
    let d1 = UNKNOWN_8C8148.get();
    g::<u16>(PS_PLAYBACK_STATE).write(2);
    PLAYBACK_START_TIME.set(now.wrapping_add(d0));
    ABORT_PLAYBACK_TIME.set(now.wrapping_add(d1));
}

/// `CAEPoliceScannerAudioEntity::UpdateParameters(CAESound*, int16 curPlayPos)` (0x4E7590): sound ended
/// (-1): forget it, then either play the next loaded dialogue, or (stopping and still playing) finish the
/// dialogue. Playing while stopping: volume (+0x14) -= `[0x8C8150]`. Otherwise, past `length (+0x70) -
/// [0x8C814C]` and not sound 0x25: `SetFlags(4, 0)`, forget the sound, play the next loaded dialogue.
#[hook(addr = 0x4E7590, conv = thiscall, name = "CAEPoliceScannerAudioEntity::UpdateParameters", expect = "66 8B 54 24 08")]
pub fn ps_update_parameters(this: GPtr<u8>, sound: AeSound, pos: u32) {
    let pos = pos as i16;
    let stopping = PS_STOPPING_SCANNER.get();
    if pos == -1 {
        PS_SOUND.set(0);
        if stopping == 0 {
            ps_play_loaded_dialogue(this);
            return;
        }
        if g::<i16>(PS_PLAYBACK_STATE).read() == 0 {
            return;
        }
        PS_STOPPING_SCANNER.set(1);
        ps_finished_playing_call();
        return;
    }
    if stopping != 0 {
        let v = x(sound.volume().read()).fsub_m(SIX.get());
        sound.volume().write(v.to_f32());
        return;
    }
    let len = sound.length().read();
    if len <= 0 {
        return;
    }
    if i32::from(pos) <= i32::from(len) - i32::from(UNKNOWN_8C814C.get()) {
        return;
    }
    if sound.bank_slot().read() == 0x25 {
        return;
    }
    sound_set_flags(sound.into(), 4, 0);
    PS_SOUND.set(0);
    ps_play_loaded_dialogue(this);
}

use crate::bindings::ae_random_float;
use crate::bindings::position_relative_to_camera_vec as env_get_position_relative_to_camera;

/// `CAESound::UnregisterWithPhysicalEntity()` (0x4EF1A0): releases the reference at +8
/// (`CleanUpOldReference(&m_pPhysicalEntity)`) and clears it.
#[hook(addr = 0x4EF1A0, conv = thiscall, name = "CAESound::UnregisterWithPhysicalEntity", expect = "56 8D 71 08 8B 0E")]
pub fn sound_unregister_with_physical_entity(this: GPtr<u8>) {
    let r = this.byte_add(8);
    let e = rd::<GPtr<u8>>(r, 0);
    if !e.is_null() {
        entity_clean_up_old_reference(e.into(), r.cast::<u8>());
        BeatInfo::from(r).beat_window().at(0).time().write(0);
    }
}

/// `CAESound::UpdatePlayTime(int16 length, int16 loopStart, int16 timeElapsed)` (0x4EF2E0): length at
/// +0x70; unless the sound is paused (+0x5E): when it is stopped (+0x68) the play time (+0x5C) is -1,
/// else `ftol(elapsed * speed(+0x64) + playTime)` (x87, PC=24); at or past the length it wraps to
/// `playTime % length + loopStart` or becomes -1 without a loop. The original reuses its argument slot
/// for the `fild` operands (not modelled). A zero length past the check faults in the original (`idiv`);
/// the port stores `loopStart` instead.
#[hook(addr = 0x4EF2E0, conv = thiscall, name = "CAESound::UpdatePlayTime", expect = "56 8B F1 66 83 7E 5E 00")]
pub fn sound_update_play_time(this: AeSound, length: u32, loop_start: u32, elapsed: u32) {
    let len = length as i16;
    this.length().write(len);
    if (this.is_physically_playing().read() as u16) != 0 {
        return;
    }
    if (this.has_requested_stopped().read() as u16) != 0 {
        this.play_time().write(-1);
        return;
    }
    let v = crate::common::xi(i32::from(elapsed as i16))
        .fmul_m(this.listener_speed().read())
        .fadd(crate::common::xi(i32::from(this.play_time().read())));
    let t = crate::common::ftol32(v) as i16;
    this.play_time().write(t);
    if t < len {
        return;
    }
    if loop_start as u16 == 0xFFFF {
        this.play_time().write(-1);
        return;
    }
    let rem = i32::from(t).checked_rem(i32::from(len)).unwrap_or(0);
    this.play_time().write((rem as u32).wrapping_add(loop_start) as u16 as i16);
}

/// `CAESound::CalculateFrequency()` (0x4EF390): with a frequency variance (+0x20) above `[0x858B50]` and
/// below the frequency (+0x1C): `freq = GetRandomNumberInRange<float>(var * [0x858C1C], var) + freq`,
/// else `freq`; stored at +0x64.
#[hook(addr = 0x4EF390, conv = thiscall, name = "CAESound::CalculateFrequency", expect = "56 8B F1 D9 46 20")]
pub fn sound_calculate_frequency(this: GPtr<u8>) {
    let audio_engine = AudioEngine::from(this);
    let var = rd::<f32>(this, 0x20);
    let c1 = x(var).fcom(x(g::<f32>(0x858B50).read()));
    if !c1.test_any(0x41) {
        let c2 = x(var).fcom(x(rd::<f32>(this, 0x1C)));
        if !c2.test_parity(0x05) {
            let lo = x(var).fmul_m(g::<f32>(0x858C1C).read()).to_f32();
            let r = ae_random_float(lo, var);
            let f = x(r).fadd_m(rd::<f32>(this, 0x1C));
            wr::<f32>(this, 0x64, f.to_f32());
            return;
        }
    }
    audio_engine.beat_info().beat_window().at(11).key().write(audio_engine.beat_info().beat_window().at(2).key().read());
}

/// `CAESound::UpdateFrequency()` (0x4EF3E0): when the variance (+0x20) equals `[0x858B50]` the speed
/// (+0x64) becomes the frequency (+0x1C).
#[hook(addr = 0x4EF3E0, conv = thiscall, name = "CAESound::UpdateFrequency", expect = "D9 41 20 D8 1D 50 8B 85 00")]
pub fn sound_update_frequency(this: GPtr<u8>) {
    let audio_engine = AudioEngine::from(this);
    let c = x(rd::<f32>(this, 0x20)).fcom(x(g::<f32>(0x858B50).read()));
    if !c.test_parity(0x44) {
        audio_engine.beat_info().beat_window().at(11).key().write(audio_engine.beat_info().beat_window().at(2).key().read());
    }
}

/// `CAESound::GetRelativePosition(CVector* out)` (0x4EF350, catalogue `-orginal`): the position (+0x24)
/// itself when flag bit 0 of +0x56 (relative) is set, else `GetPositionRelativeToCamera(out, &pos)`.
#[hook(addr = 0x4EF350, conv = thiscall, name = "CAESound::GetRelativePosition-orginal", expect = "8A 41 56 83 C1 24")]
pub fn sound_get_relative_position(this: GPtr<u8>, out: u32) {
    let pos = Vector::from(this.byte_add(0x24));
    if rd::<u8>(this, 0x56) & 1 == 0 {
        env_get_position_relative_to_camera(GPtr::from_addr(out as usize), pos.into());
        return;
    }
    let o = Vector::from(g::<u8>(out as usize));
    o.x().write(pos.x().read());
    o.y().write(pos.y().read());
    o.z().write(pos.z().read());
}

#[hook]
impl AeCutsceneTrackManager {
    /// Slot at +4, flags +0/+1/+0x1C = 0, +0x14/+0x18 = 0, status +8 = 8, track ids +0xC/+0x10 = -1;
    /// returns 1 (EAX).
    #[hook(addr = 0x5B9630, conv = thiscall, name = "CAECutsceneTrackManager::Initialise", expect = "8B 44 24 04 89 41 04")]
    pub fn initialise(self, slot: u32) -> u32 {
        self.audio_channel().write(slot as i32);
        self.play_request().write(false);
        self.paused().write(false);
        self.is_user_track().write(0);
        self.f14().write(0);
        self.f18().write(0);
        self.status().write(8);
        self.track_id().write(u32::MAX);
        self.f10().write(-1);
        1
    }
}

#[hook]
impl AeRadioTrackManager {
    /// With a station (+0xE9) or the radio fully off (mode +0x68 == 7, +0, +0x6C, +0x70 all 0): a pending
    /// retune (+0x78) to 13 (off) reports events 0x26 and 0x23 and restarts on 13; any other pending
    /// station reports 0x25 and clears the station (when it was 13) or stops the radio
    /// (`CAudioEngine::StopRadio(null, true)`), reports 0x22 and, 700 ms (pause-mode clock) after the
    /// retune time +0x5C, starts the pending station. Each restart uses the bass byte +0xEA and gain +0xEC
    /// and clears +0x78 to -1.
    #[hook(addr = 0x4EB890, conv = thiscall, name = "CAERadioTrackManager::CheckForStationRetuneDuringPause", expect = "56 8B F1 8A 8E E9 00 00 00")]
    pub fn check_for_station_retune_during_pause(self) {
        let engine = audio_engine();
        let cur = self.active_settings().station_id().read();
        if cur == 0
            && (self.mode().read() as u32 != 7
                || self.initialised().read()
                || (self.stations_listed().read() as u32) != 0
                || (self.stations_list_down().read() as u32) != 0)
        {
            return;
        }
        let pending = self.radio_station_menu_request().read();
        if pending == 13 {
            engine_report_frontend_audio_event(engine.into(), 0x26, f32::from_bits(0), f32::from_bits(0x3F80_0000));
            engine_report_frontend_audio_event(engine.into(), 0x23, f32::from_bits(0), f32::from_bits(0x3F80_0000));
            let gain = self.active_settings().bass_gain().read().to_bits();
            let bass = u32::from(self.active_settings().bass_setting().read());
            self.start_radio_manual_port(13, bass, gain, 0);
            self.radio_station_menu_request().write(-1);
            return;
        }
        if pending < 0 {
            return;
        }
        if cur == 13 {
            engine_report_frontend_audio_event(engine.into(), 0x25, f32::from_bits(0), f32::from_bits(0x3F80_0000));
            self.active_settings().station_id().write(0xFF);
        } else {
            engine.stop_radio(GPtr::<u8>::addr(GPtr::NULL) as u32, 1);
        }
        engine_report_frontend_audio_event(engine.into(), 0x22, f32::from_bits(0), f32::from_bits(0x3F80_0000));
        let due = self.retune_started_time().read().wrapping_add(700);
        if TIME_MS_PAUSE_MODE.get() > due {
            let gain = self.active_settings().bass_gain().read().to_bits();
            let bass = u32::from(self.active_settings().bass_setting().read());
            let st = u32::from(rd::<u8>(self.into(), 0x78));
            self.start_radio_manual_port(st, bass, gain, 0);
            self.radio_station_menu_request().write(-1);
        }
    }
}

#[hook]
impl AeScriptAudioEntity {
    /// For an attached entity (+0x9C of the slot's record) its matrix position (`m_matrix + 0x30`) or else
    /// its placement position (+4); otherwise the record's position (+0x90) unless it is the "unset"
    /// (-1000, -1000, -1000, bitwise) or all three components compare equal to `[0x858B50]` (0.0), which
    /// give null.
    #[hook(addr = 0x4EC4D0, conv = thiscall, name = "CAEScriptAudioEntity::GetMissionAudioPosition", expect = "0F B6 44 24 04")]
    pub fn get_mission_audio_position(self, slot: u32) -> u32 {
        let rec = self.ptr().byte_add(isize::from(slot as u8) * 32);
        let ent = rd::<u32>(rec, 0x9C);
        if ent != 0 {
            let m = rd::<u32>(g::<u8>(ent as usize), 0x14);
            return if m != 0 {
                m.wrapping_add(0x30)
            } else {
                ent.wrapping_add(4)
            };
        }
        let p = Vector::from(rec.byte_add(0x90));
        const UNSET: u32 = 0xC47A_0000;
        if p.x().read().to_bits() == UNSET && p.y().read().to_bits() == UNSET && p.z().read().to_bits() == UNSET {
            return 0;
        }
        let zero = x(g::<f32>(0x858B50).read());
        for off in [0isize, 4, 8] {
            if x(rd::<f32>(p.into(), off)).fcom(zero).test_parity(0x44) {
                return p.ptr().addr() as u32;
            }
        }
        0
    }
}

#[hook]
impl AeRadioTrackManager {
    /// Draws `GetRandomNumberInRange([0x8C8B88], [0x8C8B8C])` (bounds re-read per draw) until the index is
    /// neither in the station's 23-entry exclusion list (0x8CADD0 + station * 0x5C) nor in its 40-entry
    /// advert history (0xB620C0 + station * 160). `this` is unused.
    #[hook(addr = 0x4E9570, conv = thiscall, name = "CAERadioTrackManager::ChooseAdvertIndex", expect = "56 0F BE 74 24 08")]
    pub fn choose_advert_index(self, station: u32) -> u32 {
        let st = i32::from(station as i8);
        let excl = (0x8CADD0 + st * 0x5C) as u32 as usize;
        let hist = (0xB620C0 + st * 160) as u32 as usize;
        'draw: loop {
            let min = UNKNOWN_8C8B88.get();
            let max = UNKNOWN_8C8B8C.get();
            let r = crate::common::ae_random_int(min, max) as u32;
            for i in 0..23 {
                if g::<u32>(excl + i * 4).read() == r {
                    continue 'draw;
                }
            }
            for i in 0..40 {
                if g::<u32>(hist + i * 4).read() == r {
                    continue 'draw;
                }
            }
            return r;
        }
    }
}

/// `CClock::ms_nGameClockDays` (0xB70154) and
/// `CClock::ms_nGameClockHours` (0xB70153)
const CLOCK_DAYS: usize = 0xB70154;

#[hook]
impl AeRadioTrackManager {
    /// The entry chunk continues at 0x406AAD. For modes 0..2: mode 3 unless paused without the flag; the
    /// current station's 44-byte record (+0x100 + station * 0x2C, station re-read before every store as the
    /// bytes do) is reset and stamped (time, clock), its listen time (+0x18 + 4 * station) accumulated, and
    /// the record filled from the playing tracks according to the track type +0xF5 (jump table 0x4E9D8C; 13
    /// instead clears +0x33C). Then +0/+3 = 0; paused without the flag: +0x78 = -1, +0x5C = 0. With
    /// `settings`: reset the queue, report event 0x23, store station (-1 becomes 13) and bass into
    /// `settings` (+0x1A, +6), record the stop time/clock/station unless the radio is fully off, and
    /// replace station 0 by `GetRandomNumberInRange(1, 13)`. Without `settings` and with the flag: reset
    /// the queue counters.
    #[hook(addr = 0x4E9820, conv = thiscall, name = "CAERadioTrackManager::StopRadio", expect = "53 55 56 8B F1")]
    pub fn stop_radio(self, settings: VehicleAudioSettings, flag: u32) {
        let flag = flag as u8;
        let st = || i32::from(self.active_settings().station_id().read() as i8);
        let rec = |off: i32| (st() * 0x2C + off) as isize;
        let mode = self.mode().read() as u32;
        if mode <= 2 {
            if !game_paused() || flag != 0 {
                self.mode().write(3);
            }
            wr::<u32>(self.into(), rec(0x100), 0);
            wr::<i32>(self.into(), rec(0x114), -1);
            wr::<i32>(self.into(), rec(0x118), -1);
            wr::<u8>(self.into(), rec(0x124), 6);
            wr::<u32>(self.into(), rec(0x104), 0);
            wr::<i32>(self.into(), rec(0x114), -1);
            wr::<i32>(self.into(), rec(0x11C), -1);
            wr::<u8>(self.into(), rec(0x125), 6);
            wr::<u32>(self.into(), rec(0x108), 0);
            wr::<i32>(self.into(), rec(0x114), -1);
            wr::<i32>(self.into(), rec(0x120), -1);
            wr::<u8>(self.into(), rec(0x126), 6);
            wr::<u32>(self.into(), rec(0x110), TIME_MS.get());
            wr::<u8>(self.into(), rec(0x127), g::<u8>(CLOCK_DAYS).read());
            wr::<u8>(self.into(), rec(0x128), CLOCK_HOURS.get());
            let s = self.active_settings().station_id().read();
            let d = rd::<i32>(self.into(), rec(0x10C));
            if d >= 0 && s != 0 && s != 13 {
                let off = 0x18 + i32::from(s as i8) * 4;
                let v = rd::<u32>(self.into(), off as isize)
                    .wrapping_add(TIME_MS_PAUSE_MODE.get().wrapping_sub(d as u32));
                wr::<u32>(self.into(), off as isize, v);
            }
            if self.active_settings().station_id().read() == 13 {
                self.radio_state().at(13).elapsed().at(0).write(0);
            } else {
                let v = (self.active_settings().track_length_ms().read() as u32)
                    .wrapping_sub(self.active_settings().play_time().read() as u32)
                    .wrapping_sub(100);
                wr::<u32>(self.into(), rec(0x100), v);
                let ty = i32::from(self.active_settings().curr_track_type().read() as i8) as u32;
                // The record is filled from the queue: ids +0xC4/+0xC8/+0xCC/+0xD8/+0xE0, types +0xF0..+0xF2/+0xF5.
                let fill_from_queue = |three: bool| {
                    let first = self.active_settings().track_queue().at(0).read() as u32;
                    if first == self.active_settings().curr_track_id().read() as u32 {
                        wr::<u32>(self.into(), rec(0x118), first);
                        wr::<u8>(self.into(), rec(0x124), self.active_settings().track_types().at(0).read());
                        wr::<u32>(self.into(), rec(0x11C), self.active_settings().track_queue().at(1).read() as u32);
                        wr::<u8>(self.into(), rec(0x125), self.active_settings().track_types().at(1).read());
                        if three {
                            wr::<u32>(self.into(), rec(0x120), self.active_settings().track_queue().at(2).read() as u32);
                            wr::<u8>(self.into(), rec(0x126), self.active_settings().track_types().at(2).read());
                        }
                    } else {
                        wr::<u32>(self.into(), rec(0x118), self.active_settings().curr_track_id().read() as u32);
                        wr::<u8>(self.into(), rec(0x124), self.active_settings().curr_track_type().read());
                        wr::<u32>(self.into(), rec(0x11C), self.active_settings().track_queue().at(0).read() as u32);
                        wr::<u8>(self.into(), rec(0x125), self.active_settings().track_types().at(0).read());
                        if three {
                            wr::<u32>(self.into(), rec(0x120), self.active_settings().track_queue().at(1).read() as u32);
                            wr::<u8>(self.into(), rec(0x126), self.active_settings().track_types().at(1).read());
                        }
                    }
                };
                match ty {
                    0 | 1 | 2 | 5 => {
                        wr::<u32>(self.into(), rec(0x114), self.active_settings().play_time().read() as u32);
                        wr::<u32>(self.into(), rec(0x118), self.active_settings().curr_track_id().read() as u32);
                        wr::<u8>(self.into(), rec(0x124), self.active_settings().curr_track_type().read());
                    }
                    3 => {
                        if self.active_settings().station_id().read() == 11 {
                            let i = isize::from(self.active_settings().track_indices().at(0).read());
                            self.radio_state().at(11).elapsed().at(1).write(g::<u32>((0x8CAD50 + i * 4) as u32 as usize).read() as i32);
                        } else {
                            wr::<u32>(self.into(), rec(0x104), 0x249F0);
                        }
                        wr::<u32>(self.into(), rec(0x108), 0x1388);
                        wr::<u32>(self.into(), rec(0x114), self.active_settings().play_time().read() as u32);
                        fill_from_queue(true);
                    }
                    4 | 7 => {
                        wr::<u32>(self.into(), rec(0x104), 0x1388);
                        wr::<u32>(self.into(), rec(0x114), self.active_settings().play_time().read() as u32);
                        fill_from_queue(false);
                    }
                    _ => {}
                }
            }
        }
        self.initialised().write(false);
        self.enabled_in_pause_mode().write(false);
        if game_paused() && flag == 0 {
            self.radio_station_menu_request().write(-1);
            self.retune_started_time().write(0);
        }
        if settings.is_null() {
            if flag != 0 {
                self.stations_listed().write(0);
                self.stations_list_down().write(0);
                self.retune_just_started().write(false);
            }
            return;
        }
        self.stations_listed().write(0);
        self.stations_list_down().write(0);
        self.radio_station_script_request().write(-1);
        self.display_station_name().write(false);
        self.retune_just_started().write(false);
        engine_report_frontend_audio_event(GPtr::from(audio_engine()), 0x23, f32::from_bits(0), f32::from_bits(0x3F80_0000));
        if self.active_settings().station_id().read() == 0xFF {
            self.active_settings().station_id().write(13);
        }
        settings.radio_station().write(self.active_settings().station_id().read());
        settings.bass_setting().write(self.active_settings().bass_setting().read());
        let off = self.mode().read() as u32 == 7
            && !self.initialised().read()
            && (self.stations_listed().read() as u32) == 0
            && (self.stations_list_down().read() as u32) == 0;
        if !off {
            self.saved_time_ms().write(TIME_MS.get());
            self.saved_game_clock_days().write(g::<u8>(CLOCK_DAYS).read());
            self.saved_game_clock_hours().write(CLOCK_HOURS.get());
            self.saved_radio_station_id().write(i32::from(self.active_settings().station_id().read() as i8));
        }
        if self.active_settings().station_id().read() == 0 {
            let r = crate::common::ae_random_int(1, 13);
            self.active_settings().station_id().write(r as u8);
        }
    }
}

use sa_world::bindings::la_riots_active_here as game_logic_la_riots_active_here;
orig! {
    /// `CWeather::ForecastWeather(eWeatherType, int32 numSteps)` (0x72A590)
    fn weather_forecast_weather(ty: u32, steps: u32) -> u8 = cdecl 0x72A590 => unported;
}

#[hook]
impl AeRadioTrackManager {
    /// First a mission/stat-driven banter chosen by `m_nSpecialDJBanterPending` (0xB62C73) and
    /// `m_nSpecialDJBanterIndex` (0xB62C72) from the tables 0x8C8BF0 (8 bytes per station), 0x8C8C50 (2 per
    /// station) or 0x8CB280 (22 per station), rejected when 0x782 or already in the station's DJ banter
    /// history; otherwise station 0 picks from the riot list (0x8C8E30) or the generic list (0x8C8CB0) with
    /// station argument 0, and other stations (60% chance, not during a mission flag 0xB72914) try weather
    /// lists (fog/sandstorm 0x8C8E90, rain 0x8C8F50; the bytes' sunny-weather test `hours >= 8 && hours <
    /// 6` can never pass), then time-of-day lists (morning 0x8C8DD0, evening 0x8C8D70, night 0x8C8E30) and
    /// finally the generic list. Returns the full EAX.
    #[hook(addr = 0x4EA2D0, conv = thiscall, name = "CAERadioTrackManager::ChooseDJBanterIndex", expect = "0F BE 05 73 2C B6 00")]
    pub fn choose_dj_banter_index(self, station: u32) -> u32 {
        let st = i32::from(station as i8);
        let mut idx: i32 = -1;
        let pending = i32::from(SPECIAL_DJ_BANTER_PENDING.get());
        let special = SPECIAL_DJ_BANTER_INDEX.get();
        let mut candidate: Option<i32> = None;
        match pending {
            0 => candidate = Some(g::<i32>((0x8C8BF0 + st * 8) as u32 as usize).read()),
            1 => {
                let use_it = special == 0
                    || (special == 1
                        && g::<u32>((0x8C8C50 + st * 8) as u32 as usize).read()
                            != g::<u32>((0x8C8C54 + st * 8) as u32 as usize).read());
                if use_it {
                    let a = (0x8C8C50 + (i32::from(special) + st * 2) * 4) as u32 as usize;
                    candidate = Some(g::<i32>(a).read());
                }
            }
            2 => {
                let a = (0x8CB280 + (st * 0x16 + i32::from(special)) * 4) as u32 as usize;
                candidate = Some(g::<i32>(a).read());
            }
            _ => {}
        }
        if let Some(c) = candidate {
            idx = c;
            if c == 0x782 {
                idx = -1;
            } else if c >= 0 {
                let hist = (0xB61D78 + st * 0x3C) as u32 as usize;
                if (0..15).any(|i| g::<i32>(hist + i * 4).read() == c) {
                    idx = -1;
                }
            }
            if idx != -1 {
                return idx as u32;
            }
        }
        let from_list = |list: u32| self.choose_dj_banter_index_from_list(station, GPtr::from_addr(list as usize)) as u32;
        if station as u8 == 0 {
            let list = if game_logic_la_riots_active_here() != 0 {
                0x8C8E30
            } else {
                0x8C8CB0
            };
            return from_list(list);
        }
        let p = |bits: u32| crate::common::ae_resolve_probability(f32::from_bits(bits)) != 0;
        if !p(0x3F19_999A) || g::<u32>(0xB72914).read() != 0 {
            return idx as u32;
        }
        let hours = CLOCK_HOURS.get();
        let mut tried = false;
        if weather_forecast_weather(0x10, 3) != 0 || weather_forecast_weather(8, 3) != 0 {
            if p(0x3F00_0000) {
                let r = from_list(0x8C8E90);
                if r != 0xFFFF_FFFF {
                    return r;
                }
            }
            tried = true;
        } else {
            // The sunny-weather branch: evaluated for its calls, its `hours >= 8 && hours < 6` never holds.
            let _ = weather_forecast_weather(0, 3) != 0
                || weather_forecast_weather(2, 3) != 0
                || weather_forecast_weather(0xD, 3) != 0
                || weather_forecast_weather(6, 3) != 0
                || weather_forecast_weather(0xB, 3) != 0
                || weather_forecast_weather(0x11, 3) != 0;
        }
        if !tried && weather_forecast_weather(9, 3) != 0 && p(0x3F00_0000) {
            let r = from_list(0x8C8F50);
            if r != 0xFFFF_FFFF {
                return r;
            }
        }
        let tod = if (6..9).contains(&hours) {
            Some(0x8C8DD0)
        } else if (0x12..0x15).contains(&hours) {
            Some(0x8C8D70)
        } else if !(3..0x16).contains(&hours) {
            Some(0x8C8E30)
        } else {
            None
        };
        if let Some(list) = tod
            && p(0x3E99_999A)
        {
            let r = from_list(list);
            if r != 0xFFFF_FFFF {
                return r;
            }
        }
        from_list(0x8C8CB0)
    }
}
use sa_stream::bindings::streaming_is_very_busy;

/// `CAEPoliceScannerAudioEntity::LoadSlots()` (0x4E6CD0): for each of the 5 slots (state words 0xB61D14,
/// bank slots 33..37) of the current list (0xB61D10, (bank, sound) int16 pairs): state 2 (loading)
/// becomes 3 once `IsSoundLoaded`; state 0 becomes 1 for an empty pair, else (unless streaming is very
/// busy) requests `LoadSound` and becomes 2. When every slot was done, the playback state (0xB61D4C)
/// becomes 4. The list pointer is re-read after each hardware call, as the bytes do.
#[hook(addr = 0x4E6CD0, conv = cdecl, name = "CAEPoliceScannerAudioEntity::LoadSlots", expect = "51 8B 0D 10 1D B6 00")]
pub fn ps_load_slots() {
    let mut list = PS_CURRENT_SLOTS.get();
    if list == 0 {
        return;
    }
    let hw = audio_hardware();
    let mut done = true;
    for i in 0..5usize {
        let st = g::<i16>(PS_SLOTS + i * 2);
        let slot = 0x21 + i as u32;
        let pair = |l: u32| g::<u8>(l as usize + i * 4);
        match st.read() {
            2 => {
                let p = pair(list);
                let loaded =
                    hw.is_sound_loaded(u32::from(rd::<u16>(p, 0)), u32::from(rd::<u16>(p, 2)), slot);
                list = PS_CURRENT_SLOTS.get();
                if loaded != 0 {
                    st.write(3);
                } else {
                    done = false;
                }
            }
            0 => {
                let p = pair(list);
                if rd::<i16>(p, 0) < 0 || rd::<i16>(p, 2) < 0 {
                    st.write(1);
                } else {
                    if streaming_is_very_busy() as u8 == 0 {
                        let p = pair(PS_CURRENT_SLOTS.get());
                        hw.load_sound(u32::from(rd::<u16>(p, 0)), u32::from(rd::<u16>(p, 2)), slot);
                        st.write(2);
                    }
                    list = PS_CURRENT_SLOTS.get();
                    done = false;
                }
            }
            _ => {}
        }
    }
    if done {
        g::<u16>(PS_PLAYBACK_STATE).write(4);
    }
}

orig! {
    /// `CAEPoliceScannerAudioEntity::LoadSlots()` (0x4E6CD0)
    fn ps_load_slots_call() = cdecl 0x4E6CD0 => ps_load_slots;
}

/// `CAEPoliceScannerAudioEntity::Service()` (0x4E7630): the byte 0xB6F065 during a dialogue sets the
/// stopping flag. By playback state (jump table 0x4E774C): 2 = loading (finish when stopping or past the
/// load deadline 0xB61D08, else `LoadSlots`); 4 = loaded (finish when stopping; at 0xB61D0C: the
/// volume offset 0xB61CF8 = 0 with the vehicle-radio pointer 0xB6B98C set, else `[0x8C815C]`; report events
/// 0x31 (`[0xB61D54]` + offset) and 0x2F (`[0x8C8158]` + offset); next time now + `[0x8C8154]`; state 5);
/// 5 = (finish when stopping; at 0xB61D0C with a controller: state 7 and its `PlayLoadedDialogue`).
#[hook(addr = 0x4E7630, conv = cdecl, name = "CAEPoliceScannerAudioEntity::Service", expect = "A0 65 F0 B6 00")]
pub fn ps_service() {
    let state = g::<i16>(PS_PLAYBACK_STATE).read();
    let stopping = if g::<u8>(0xB6F065).read() != 0 && state != 0 {
        PS_STOPPING_SCANNER.set(1);
        1
    } else {
        PS_STOPPING_SCANNER.get()
    };
    match state {
        2 => {
            if TIME_MS.get() > ABORT_PLAYBACK_TIME.get() || stopping != 0 {
                ps_finished_playing_call();
            } else {
                ps_load_slots_call();
            }
        }
        4 => {
            if stopping != 0 {
                ps_finished_playing_call();
                return;
            }
            if TIME_MS.get() < PLAYBACK_START_TIME.get() {
                return;
            }
            let off = if PLAYER_ATTACHED_FOR_RADIO.get() != 0 {
                0
            } else {
                UNKNOWN_8C815C.get()
            };
            g::<u32>(PS_CF8).write(off);
            let engine = audio_engine();
            let v = x(UNKNOWN_B61D54.get())
                .fadd_m(g::<f32>(PS_CF8).read())
                .to_f32();
            engine_report_frontend_audio_event(engine.into(), 0x31, f32::from_bits(v.to_bits()), f32::from_bits(0x3F80_0000));
            let v = x(MINUS_SIX_8C8158.get())
                .fadd_m(g::<f32>(PS_CF8).read())
                .to_f32();
            engine_report_frontend_audio_event(engine.into(), 0x2F, f32::from_bits(v.to_bits()), f32::from_bits(0x3F80_0000));
            let t = TIME_MS.get().wrapping_add(UNKNOWN_8C8154.get());
            PLAYBACK_START_TIME.set(t);
            g::<u16>(PS_PLAYBACK_STATE).write(5);
        }
        5 => {
            if stopping != 0 {
                ps_finished_playing_call();
                return;
            }
            if TIME_MS.get() < PLAYBACK_START_TIME.get() {
                return;
            }
            let c = g::<GPtr<u8>>(PS_CONTROLLING.addr() as usize).read();
            if c.is_null() {
                return;
            }
            g::<u16>(PS_PLAYBACK_STATE).write(7);
            ps_play_loaded_dialogue(c);
        }
        _ => {}
    }
}

use sa_world::bindings::get_stat_value as stats_get_stat_value;

/// The mission-progress stats `CheckForMissionStatsChanges` watches, in the bytes' order: stat id, the
/// last-seen byte (0xB62C71 down to 0xB62C5B) and the special banter index stored on a change to 1
/// (`None` = the stat value itself).
const MISSION_STATS: [(u32, Option<u8>); 22] = [
    (0x147, Some(0)),
    (0x148, None),
    (0x149, Some(2)),
    (0x13E, Some(3)),
    (0x140, Some(4)),
    (0x14A, Some(5)),
    (0x14B, Some(6)),
    (0x14C, Some(7)),
    (0x14D, Some(8)),
    (0x137, Some(9)),
    (0x143, Some(10)),
    (0x134, Some(11)),
    (0x136, Some(12)),
    (0x14F, Some(13)),
    (0x150, Some(14)),
    (0x151, Some(15)),
    (0x12E, Some(16)),
    (0x152, Some(17)),
    (0x153, Some(18)),
    (0x154, Some(19)),
    (0x155, Some(20)),
    (0x156, Some(21)),
];

#[hook]
impl AeRadioTrackManager {
    /// First expires a pending special banter (0xB62C73 = 3) once `days * 24 - hour0 + hour >= duration`
    /// (days since 0xB62C5A, wrapped with the previous month's length from 0x8CCF24); then for stat 0xB5
    /// and the 22 `MISSION_STATS`: when the last-seen byte (int8) is below the stat value, the byte becomes
    /// `ftol(stat)`; stat 0xB5 at 1 or 2 arms banter type 1 (index value - 1, 24 h), the others at 1 arm
    /// type 2 (168 h) with their index; each arming stamps the day (0xB62C5A) and hour (0xB62C59).
    /// `CStats::GetStatValue` is called twice per changed stat (compare, then `_ftol`), as the bytes do;
    /// its ST0 is taken as an f32 (exact for the stats' integer values below 2^24).
    #[hook(addr = 0x4E8410, conv = thiscall, name = "CAERadioTrackManager::CheckForMissionStatsChanges", expect = "51 80 3D 73 2C B6 00 03")]
    pub fn check_for_mission_stats_changes(self) {
        const PENDING: usize = 0xB62C73;
        const INDEX: usize = 0xB62C72;
        const DAY0: usize = 0xB62C5A;
        const HOUR0: usize = 0xB62C59;
        const DURATION: usize = 0xB62C58;
        if g::<u8>(PENDING).read() != 3 {
            let mut d = i32::from(g::<u8>(CLOCK_DAYS).read()) - i32::from(g::<i8>(DAY0).read());
            if d < 0 {
                let mut m = g::<u8>(0xB70155).read().wrapping_sub(1) as i8;
                if m < 0 {
                    m = m.wrapping_add(12);
                }
                d += i32::from(g::<u8>((0x8CCF24 + i32::from(m)) as u32 as usize).read());
            }
            let h = d * 24 - i32::from(g::<i8>(HOUR0).read()) + i32::from(CLOCK_HOURS.get());
            if h >= i32::from(g::<u8>(DURATION).read()) {
                g::<u8>(PENDING).write(3);
            }
        }
        let arm = |duration: u8, pending: u8, index: u8| {
            g::<u8>(DAY0).write(g::<u8>(CLOCK_DAYS).read());
            g::<u8>(HOUR0).write(CLOCK_HOURS.get());
            g::<u8>(DURATION).write(duration);
            g::<u8>(PENDING).write(pending);
            g::<u8>(INDEX).write(index);
        };
        // Returns the new last-seen byte when the stat moved past it.
        let changed = |stat: u32, byte: usize| -> Option<u8> {
            let v = stats_get_stat_value(stat as u16) as f32;
            let seen = crate::common::xi(i32::from(g::<i8>(byte).read()));
            if seen.fcom(x(v)).test_parity(0x05) {
                return None;
            }
            let n = crate::common::ftol32(x(stats_get_stat_value(stat as u16) as f32)) as u8;
            g::<u8>(byte).write(n);
            Some(n)
        };
        if let Some(n) = changed(0xB5, 0xB62C71)
            && (n == 1 || n == 2)
        {
            arm(0x18, 1, n - 1);
        }
        for (k, &(stat, index)) in MISSION_STATS.iter().enumerate() {
            if let Some(n) = changed(stat, 0xB62C70 - k)
                && n == 1
            {
                arm(0xA8, 2, index.unwrap_or(n));
            }
        }
    }
}

use crate::bindings::queue_up_tracks_for_station as radio_queue_up_tracks_for_station;

/// Days since the stamp `day0` with the previous month's length (0x8CCF24) when the day number wrapped,
/// as `CheckForMissionStatsChanges` / `TrackRadioStation` compute it.
fn days_since(day0: i8) -> i32 {
    let mut d = i32::from(g::<u8>(CLOCK_DAYS).read()) - i32::from(day0);
    if d < 0 {
        let mut m = g::<u8>(0xB70155).read().wrapping_sub(1) as i8;
        if m < 0 {
            m = m.wrapping_add(12);
        }
        d += i32::from(g::<u8>((0x8CCF24 + i32::from(m)) as u32 as usize).read());
    }
    d
}

#[hook]
impl AeRadioTrackManager {
    /// Resumes a station from its history record (+0x100 + station * 0x2C) as if it had kept playing. Fails
    /// (0) when the record was stamped more than 5 game hours ago, the elapsed time is past the record +
    /// 160 s, or the resumed track type is 6. Otherwise it clears the 5-entry queue (+0x88 ids, +0xB4
    /// types, +0xBB indices), sets the play offset (+0xA4) and refills the queue from the record (type jump
    /// table 0x4EB158) or through `QueueUpTracksForStation` (the local `int8` index lives on the Rust
    /// stack), and returns 1. The elapsed time is at least 7000 ms, and at least record +0x100 + 1 with the
    /// flag. The station argument dword is passed through to the callees except where the bytes push a
    /// literal 12 or 0.
    #[hook(addr = 0x4EAC30, conv = thiscall, name = "CAERadioTrackManager::TrackRadioStation", expect = "83 EC 10 53 8B 5C 24 18")]
    pub fn track_radio_station(self, station: u32, flag: u32) -> u8 {
        let st8 = station as u8;
        let r = i32::from(st8 as i8) * 0x2C;
        let ri = |off: i32| (r + off) as isize;
        let mut idx_buf = [0u8; 4];
        let idx = GPtr::from_raw(idx_buf.as_mut_ptr());
        let queue = self.requested_settings();
        let q = |stn: u32, ty: u32| radio_queue_up_tracks_for_station(self.into(), stn, idx, ty, queue.into());
        let hours0 = rd::<i8>(self.into(), ri(0x128));
        if hours0 >= 0 {
            let day0 = rd::<i8>(self.into(), ri(0x127));
            if day0 >= 0 {
                let h = days_since(day0) * 24 - i32::from(hours0) + i32::from(CLOCK_HOURS.get());
                if h > 5 {
                    return 0;
                }
            }
        }
        let mut elapsed = g::<i32>(TIMER_MS).read().wrapping_sub(rd::<i32>(self.into(), ri(0x110)));
        if elapsed <= 7000 {
            elapsed = 7000;
        }
        if flag as u8 != 0 {
            let t = rd::<i32>(self.into(), ri(0x100)).wrapping_add(1);
            if elapsed <= t {
                elapsed = t;
            }
        }
        for i in 0..5isize {
            wr::<i32>(self.into(), 0x88 + i * 4, -1);
            wr::<u8>(self.into(), 0xB4 + i, 6);
            wr::<u8>(self.into(), 0xBB + i, 0xFF);
        }
        let mut total: i32 = 0;
        let mut hit = None;
        for i in 0..3i32 {
            total = total.wrapping_add(rd::<i32>(self.into(), ri(0x100 + 4 * i)));
            if elapsed <= total {
                hit = Some(i);
                break;
            }
        }
        let Some(i) = hit else {
            if elapsed <= total.wrapping_add(7000) {
                if st8 == 12 {
                    q(12, 4);
                    q(12, 4);
                } else {
                    q(station, 3);
                }
                let v = elapsed.wrapping_sub(total);
                self.requested_settings().play_time().write(if v < 5000 { v } else { 5000 });
                return 1;
            }
            if elapsed <= total.wrapping_add(155_000) {
                q(station, 4);
                self.requested_settings().play_time().write(elapsed.wrapping_sub(total).wrapping_sub(5000));
                return 1;
            }
            if elapsed > total.wrapping_add(160_000) {
                return 0;
            }
            if st8 == 12 {
                q(12, 4);
                if MENU_RADIO_MODE.get() == 0
                    && crate::common::ae_resolve_probability(f32::from_bits(0x3E2E_147B)) != 0
                {
                    q(12, 1);
                }
            } else {
                q(station, 5);
                let k = isize::from(rd::<i8>(idx, 0));
                self.add_music_track_index_to_history(station, u32::from(rd::<u8>(self.into(), 0xBA + k)));
                if st8 == 0 {
                    q(0, 2);
                } else {
                    let p1 = crate::common::ae_resolve_probability(0.5) != 0;
                    let p2 = crate::common::ae_resolve_probability(0.5) != 0;
                    if p2 {
                        q(station, 0);
                    }
                    if p1 {
                        q(station, 3);
                    } else if q(station, 2) == 0 {
                        q(station, 1);
                    }
                }
            }
            self.requested_settings().play_time().write(elapsed.wrapping_sub(total).wrapping_sub(155_000));
            return 1;
        };
        let a4 = if i == 0 {
            rd::<i32>(self.into(), ri(0x114)).wrapping_add(elapsed)
        } else {
            rd::<i32>(self.into(), ri(0x100 + 4 * i))
                .wrapping_sub(total)
                .wrapping_add(elapsed)
        };
        self.requested_settings().play_time().write(a4);
        let ty = i32::from(rd::<i8>(self.into(), ri(0x124 + i))) as u32;
        let copy = |n: i32| {
            for j in 0..n {
                wr::<u32>(queue.into(), (j * 4) as isize, rd::<u32>(self.into(), ri(0x118 + 4 * (i + j))));
                wr::<u8>(self.into(), (0xB4 + j) as isize, rd::<u8>(self.into(), ri(0x124 + i + j)));
            }
        };
        match ty {
            0..=2 => {
                copy(1);
                wr::<u8>(idx, 0, 1);
                if st8 == 12 {
                    q(12, 4);
                } else {
                    q(station, 3);
                }
            }
            5 => {
                copy(1);
                wr::<u8>(idx, 0, 1);
                if st8 == 0 {
                    q(0, 2);
                } else {
                    if crate::common::ae_resolve_probability(0.5) != 0 {
                        q(station, 0);
                    }
                    if q(station, 2) == 0 {
                        q(station, 1);
                    }
                }
            }
            3 => copy(3),
            4 => copy(2),
            7 => {
                copy(2);
                if self.requested_settings().track_queue().at(1).read() == -1 {
                    let u = user_radio_track_manager().select_user_track_index();
                    queue.track_queue().at(1).write(u as i32);
                    queue.track_types().at(1).write(7);
                    queue.track_indices().at(1).write(rd::<u8>(queue.into(), 4) as i8);
                }
            }
            _ => return 0,
        }
        1
    }
}

/// `CStats::GetStatValue(stat)` compared with the f32 constant at `c` (`fcomp m32`).
fn stat_cmp(stat: u32, c: usize) -> sa_math::x87::Cmp {
    x(stats_get_stat_value(stat as u16) as f32).fcom(x(g::<f32>(c).read()))
}

#[hook]
impl AeRadioTrackManager {
    /// Builds a candidate list (stack array of 31 bytes initialised to -1, count `bl`) from
    /// mission-progress stats compared with `[0x858B50]` (0.0) / `[0x858B90]` (`CStats::GetStatValue`, the
    /// bytes' decision chain transcribed as a state machine over the original addresses), then draws
    /// `GetRandomNumberInRange(0, count - 1)` until the candidate is not among the first `count - 1`
    /// entries of the talk show history (0xB62C1C). Returns the original's EAX: the drawn index with its
    /// low byte replaced by the candidate. The port's array is 256 bytes of -1 (the original's bytes past
    /// 31 would be other stack slots; no path stores that many).
    #[hook(addr = 0x4E8E40, conv = thiscall, name = "CAERadioTrackManager::ChooseTalkRadioShow", expect = "83 EC 20 53 56")]
    pub fn choose_talk_radio_show(self) -> u32 {
        let mut arr = [0xFFu8; 256];
        let mut bl: u8 = 0;
        let mut pc: u32 = 0x4E8E56;
        loop {
            pc = match pc {
                0x4E8E56 => {
                    if !stat_cmp(0x136, 0x858B50).test_parity(0x44) {
                        0x4E8E94
                    } else {
                        0x4E8E73
                    }
                }
                0x4E8E73 => {
                    if stat_cmp(0x137, 0x858B50).test_parity(0x44) {
                        0x4E8E94
                    } else {
                        0x4E8E8D
                    }
                }
                0x4E8E8D => {
                    arr[0] = 0xe;
                    0x4E8E92
                }
                0x4E8E92 => 0x4E8EB3,
                0x4E8E94 => {
                    if !stat_cmp(0x138, 0x858B50).test_parity(0x44) {
                        0x4E8EB5
                    } else {
                        0x4E8EAE
                    }
                }
                0x4E8EAE => {
                    arr[0] = 0xf;
                    0x4E8EB3
                }
                0x4E8EB3 => {
                    bl = 1;
                    0x4E8EB5
                }
                0x4E8EB5 => {
                    if stat_cmp(0x139, 0x858B50).test_parity(0x44) {
                        0x4E8ED9
                    } else {
                        0x4E8ECF
                    }
                }
                0x4E8ECF => {
                    arr[usize::from(bl)] = 0xc;
                    0x4E8ED7
                }
                0x4E8ED7 => 0x4E8F15,
                0x4E8ED9 => {
                    if !stat_cmp(0x139, 0x858B50).test_parity(0x44) {
                        0x4E8F17
                    } else {
                        0x4E8EF3
                    }
                }
                0x4E8EF3 => {
                    if stat_cmp(0x138, 0x858B50).test_parity(0x44) {
                        0x4E8F17
                    } else {
                        0x4E8F0D
                    }
                }
                0x4E8F0D => {
                    arr[usize::from(bl)] = 0xd;
                    0x4E8F15
                }
                0x4E8F15 => {
                    bl = bl.wrapping_add(1);
                    0x4E8F17
                }
                0x4E8F17 => {
                    if !stat_cmp(0x13B, 0x858B50).test_parity(0x44) {
                        0x4E8F55
                    } else {
                        0x4E8F31
                    }
                }
                0x4E8F31 => {
                    if stat_cmp(0x13C, 0x858B50).test_parity(0x44) {
                        0x4E8F55
                    } else {
                        0x4E8F4B
                    }
                }
                0x4E8F4B => {
                    arr[usize::from(bl)] = 0x6;
                    0x4E8F53
                }
                0x4E8F53 => {
                    bl = bl.wrapping_add(1);
                    0x4E8F55
                }
                0x4E8F55 => {
                    if !stat_cmp(0x12E, 0x858B50).test_parity(0x44) {
                        0x4E8F93
                    } else {
                        0x4E8F6F
                    }
                }
                0x4E8F6F => {
                    if stat_cmp(0x13A, 0x858B50).test_parity(0x44) {
                        0x4E8F93
                    } else {
                        0x4E8F89
                    }
                }
                0x4E8F89 => {
                    arr[usize::from(bl)] = 0x3;
                    0x4E8F91
                }
                0x4E8F91 => 0x4E8FF3,
                0x4E8F93 => {
                    if !stat_cmp(0x13C, 0x858B50).test_parity(0x44) {
                        0x4E8FD1
                    } else {
                        0x4E8FAD
                    }
                }
                0x4E8FAD => {
                    if stat_cmp(0x13D, 0x858B50).test_parity(0x44) {
                        0x4E8FD1
                    } else {
                        0x4E8FC7
                    }
                }
                0x4E8FC7 => {
                    arr[usize::from(bl)] = 0x4;
                    0x4E8FCF
                }
                0x4E8FCF => 0x4E8FF3,
                0x4E8FD1 => {
                    if !stat_cmp(0x13D, 0x858B50).test_parity(0x44) {
                        0x4E8FF5
                    } else {
                        0x4E8FEB
                    }
                }
                0x4E8FEB => {
                    arr[usize::from(bl)] = 0x5;
                    0x4E8FF3
                }
                0x4E8FF3 => {
                    bl = bl.wrapping_add(1);
                    0x4E8FF5
                }
                0x4E8FF5 => {
                    if stat_cmp(0x13E, 0x858B50).test_parity(0x44) {
                        0x4E9019
                    } else {
                        0x4E900F
                    }
                }
                0x4E900F => {
                    arr[usize::from(bl)] = 0x7;
                    0x4E9017
                }
                0x4E9017 => 0x4E903B,
                0x4E9019 => {
                    if !stat_cmp(0x13E, 0x858B50).test_parity(0x44) {
                        0x4E903D
                    } else {
                        0x4E9033
                    }
                }
                0x4E9033 => {
                    arr[usize::from(bl)] = 0x8;
                    0x4E903B
                }
                0x4E903B => {
                    bl = bl.wrapping_add(1);
                    0x4E903D
                }
                0x4E903D => {
                    if stat_cmp(0x13F, 0x858B50).test_parity(0x44) {
                        0x4E9061
                    } else {
                        0x4E9057
                    }
                }
                0x4E9057 => {
                    arr[usize::from(bl)] = 0x9;
                    0x4E905F
                }
                0x4E905F => 0x4E90DB,
                0x4E9061 => {
                    if !stat_cmp(0x13F, 0x858B50).test_parity(0x44) {
                        0x4E90B9
                    } else {
                        0x4E907B
                    }
                }
                0x4E907B => {
                    if stat_cmp(0x130, 0x858B50).test_parity(0x44) {
                        0x4E90B9
                    } else {
                        0x4E9095
                    }
                }
                0x4E9095 => {
                    if stat_cmp(0x140, 0x858B50).test_parity(0x44) {
                        0x4E90B9
                    } else {
                        0x4E90AF
                    }
                }
                0x4E90AF => {
                    arr[usize::from(bl)] = 0xa;
                    0x4E90B7
                }
                0x4E90B7 => 0x4E90DB,
                0x4E90B9 => {
                    if !stat_cmp(0x140, 0x858B50).test_parity(0x44) {
                        0x4E90DD
                    } else {
                        0x4E90D3
                    }
                }
                0x4E90D3 => {
                    arr[usize::from(bl)] = 0xb;
                    0x4E90DB
                }
                0x4E90DB => {
                    bl = bl.wrapping_add(1);
                    0x4E90DD
                }
                0x4E90DD => {
                    if stat_cmp(0x141, 0x858B50).test_parity(0x44) {
                        0x4E9101
                    } else {
                        0x4E90F7
                    }
                }
                0x4E90F7 => {
                    arr[usize::from(bl)] = 0x1b;
                    0x4E90FF
                }
                0x4E90FF => 0x4E9123,
                0x4E9101 => {
                    if !stat_cmp(0x141, 0x858B50).test_parity(0x44) {
                        0x4E9125
                    } else {
                        0x4E911B
                    }
                }
                0x4E911B => {
                    arr[usize::from(bl)] = 0x1c;
                    0x4E9123
                }
                0x4E9123 => {
                    bl = bl.wrapping_add(1);
                    0x4E9125
                }
                0x4E9125 => {
                    if stat_cmp(0x142, 0x858B50).test_parity(0x44) {
                        0x4E9149
                    } else {
                        0x4E913F
                    }
                }
                0x4E913F => {
                    arr[usize::from(bl)] = 0x1d;
                    0x4E9147
                }
                0x4E9147 => 0x4E916B,
                0x4E9149 => {
                    if !stat_cmp(0x142, 0x858B50).test_parity(0x44) {
                        0x4E916D
                    } else {
                        0x4E9163
                    }
                }
                0x4E9163 => {
                    arr[usize::from(bl)] = 0x1e;
                    0x4E916B
                }
                0x4E916B => {
                    bl = bl.wrapping_add(1);
                    0x4E916D
                }
                0x4E916D => {
                    if stat_cmp(0x143, 0x858B50).test_parity(0x44) {
                        0x4E9191
                    } else {
                        0x4E9187
                    }
                }
                0x4E9187 => {
                    arr[usize::from(bl)] = 0x0;
                    0x4E918F
                }
                0x4E918F => 0x4E91F1,
                0x4E9191 => {
                    if !stat_cmp(0x144, 0x858B50).test_parity(0x44) {
                        0x4E91CF
                    } else {
                        0x4E91AB
                    }
                }
                0x4E91AB => {
                    if stat_cmp(0x145, 0x858B50).test_parity(0x44) {
                        0x4E91CF
                    } else {
                        0x4E91C5
                    }
                }
                0x4E91C5 => {
                    arr[usize::from(bl)] = 0x1;
                    0x4E91CD
                }
                0x4E91CD => 0x4E91F1,
                0x4E91CF => {
                    if !stat_cmp(0x146, 0x858B50).test_parity(0x44) {
                        0x4E91F3
                    } else {
                        0x4E91E9
                    }
                }
                0x4E91E9 => {
                    arr[usize::from(bl)] = 0x2;
                    0x4E91F1
                }
                0x4E91F1 => {
                    bl = bl.wrapping_add(1);
                    0x4E91F3
                }
                0x4E91F3 => {
                    if stat_cmp(0x12E, 0x858B50).test_parity(0x44) {
                        0x4E921A
                    } else {
                        0x4E920D
                    }
                }
                0x4E920D => {
                    arr[usize::from(bl)] = 0x10;
                    0x4E9215
                }
                0x4E9215 => 0x4E947F,
                0x4E921A => {
                    if !stat_cmp(0x12E, 0x858B50).test_parity(0x44) {
                        0x4E925B
                    } else {
                        0x4E9234
                    }
                }
                0x4E9234 => {
                    if stat_cmp(0x12F, 0x858B50).test_parity(0x44) {
                        0x4E925B
                    } else {
                        0x4E924E
                    }
                }
                0x4E924E => {
                    arr[usize::from(bl)] = 0x11;
                    0x4E9256
                }
                0x4E9256 => 0x4E947F,
                0x4E925B => {
                    if !stat_cmp(0x12F, 0x858B50).test_parity(0x44) {
                        0x4E929C
                    } else {
                        0x4E9275
                    }
                }
                0x4E9275 => {
                    if stat_cmp(0x143, 0x858B50).test_parity(0x44) {
                        0x4E929C
                    } else {
                        0x4E928F
                    }
                }
                0x4E928F => {
                    arr[usize::from(bl)] = 0x12;
                    0x4E9297
                }
                0x4E9297 => 0x4E947F,
                0x4E929C => {
                    if !stat_cmp(0x143, 0x858B50).test_parity(0x44) {
                        0x4E92DD
                    } else {
                        0x4E92B6
                    }
                }
                0x4E92B6 => {
                    if stat_cmp(0x130, 0x858B50).test_parity(0x44) {
                        0x4E92DD
                    } else {
                        0x4E92D0
                    }
                }
                0x4E92D0 => {
                    arr[usize::from(bl)] = 0x13;
                    0x4E92D8
                }
                0x4E92D8 => 0x4E947F,
                0x4E92DD => {
                    if !stat_cmp(0x130, 0x858B50).test_parity(0x44) {
                        0x4E931E
                    } else {
                        0x4E92F7
                    }
                }
                0x4E92F7 => {
                    if stat_cmp(0x131, 0x858B50).test_parity(0x44) {
                        0x4E931E
                    } else {
                        0x4E9311
                    }
                }
                0x4E9311 => {
                    arr[usize::from(bl)] = 0x14;
                    0x4E9319
                }
                0x4E9319 => 0x4E947F,
                0x4E931E => {
                    if !stat_cmp(0x131, 0x858B50).test_parity(0x44) {
                        0x4E935F
                    } else {
                        0x4E9338
                    }
                }
                0x4E9338 => {
                    if stat_cmp(0x132, 0x858B50).test_parity(0x44) {
                        0x4E935F
                    } else {
                        0x4E9352
                    }
                }
                0x4E9352 => {
                    arr[usize::from(bl)] = 0x15;
                    0x4E935A
                }
                0x4E935A => 0x4E947F,
                0x4E935F => {
                    if !stat_cmp(0x132, 0x858B50).test_parity(0x44) {
                        0x4E93A0
                    } else {
                        0x4E9379
                    }
                }
                0x4E9379 => {
                    if stat_cmp(0x133, 0x858B50).test_parity(0x44) {
                        0x4E93A0
                    } else {
                        0x4E9393
                    }
                }
                0x4E9393 => {
                    arr[usize::from(bl)] = 0x16;
                    0x4E939B
                }
                0x4E939B => 0x4E947F,
                0x4E93A0 => {
                    if !stat_cmp(0x133, 0x858B50).test_parity(0x44) {
                        0x4E93E1
                    } else {
                        0x4E93BA
                    }
                }
                0x4E93BA => {
                    if stat_cmp(0x134, 0x858B50).test_parity(0x44) {
                        0x4E93E1
                    } else {
                        0x4E93D4
                    }
                }
                0x4E93D4 => {
                    arr[usize::from(bl)] = 0x17;
                    0x4E93DC
                }
                0x4E93DC => 0x4E947F,
                0x4E93E1 => {
                    if !stat_cmp(0x134, 0x858B50).test_parity(0x44) {
                        0x4E941F
                    } else {
                        0x4E93FB
                    }
                }
                0x4E93FB => {
                    if stat_cmp(0x135, 0x858B50).test_parity(0x44) {
                        0x4E941F
                    } else {
                        0x4E9415
                    }
                }
                0x4E9415 => {
                    arr[usize::from(bl)] = 0x18;
                    0x4E941D
                }
                0x4E941D => 0x4E947F,
                0x4E941F => {
                    if !stat_cmp(0x135, 0x858B50).test_parity(0x44) {
                        0x4E945D
                    } else {
                        0x4E9439
                    }
                }
                0x4E9439 => {
                    if !stat_cmp(0xB5, 0x858B90).test_parity(0x44) {
                        0x4E945D
                    } else {
                        0x4E9453
                    }
                }
                0x4E9453 => {
                    arr[usize::from(bl)] = 0x19;
                    0x4E945B
                }
                0x4E945B => 0x4E947F,
                0x4E945D => {
                    if stat_cmp(0xB5, 0x858B90).test_parity(0x44) {
                        0x4E9481
                    } else {
                        0x4E9477
                    }
                }
                0x4E9477 => {
                    arr[usize::from(bl)] = 0x1a;
                    0x4E947F
                }
                0x4E947F => {
                    bl = bl.wrapping_add(1);
                    0x4E9481
                }
                _ => break,
            };
        }
        let n = i32::from(bl as i8) - 1;
        loop {
            let r = crate::common::ae_random_int(0, n) as u32;
            let v = arr.get(r as usize).copied().unwrap_or(0xFF);
            let mut repeat = false;
            if n > 0 {
                for i in 0..n {
                    if g::<u8>(0xB62C1C + i as usize).read() == v {
                        repeat = true;
                        break;
                    }
                }
            }
            if !repeat {
                return (r & !0xFF) | u32::from(v);
            }
        }
    }
}
use crate::bindings::get_bank_and_sound_from_script_slot_audio_event as util_get_bank_and_sound_from_script_slot_audio_event;

#[hook]
impl AeScriptAudioEntity {
    /// For slots < 4 whose previous sample finished: resolves the event to (bank +0xA8, sound +0xAC) of the
    /// slot's 32-byte record and loads the sound (sound >= 0, `LoadSound`) or the whole bank
    /// (`LoadSoundBank`) into bank slot `slot + 26`; then the record's event (+0xA4) = `event` (re-read
    /// from the argument after the call, which receives its address), entity (+0x9C) = 0 and position
    /// (+0x90..+0x98) = -1000. The bank-slot words carry leftover upper halves in the original; the callees
    /// read only the low word.
    #[hook(addr = 0x4EC190, conv = thiscall, name = "CAEScriptAudioEntity::PreloadMissionAudio", expect = "83 EC 0C 53 8B 5C 24 14")]
    pub fn preload_mission_audio(self, slot: u32, event: u32) {
        let s = slot as u8;
        if s >= 4 || self.is_mission_audio_sample_finished(slot) == 0 {
            return;
        }
        let rec = self.ptr().byte_add(isize::from(s) * 32);
        let mut ev = [event];
        let evp = GPtr::from_raw(ev.as_mut_ptr().cast::<u8>());
        if util_get_bank_and_sound_from_script_slot_audio_event(
            evp,
            rec.byte_add(0xA8),
            rec.byte_add(0xAC),
            u32::from(s),
        ) == 0
        {
            return;
        }
        let hw = audio_hardware();
        let bank_slot = u32::from(s) + 0x1A;
        if rd::<i32>(rec, 0xAC) >= 0 {
            hw.load_sound(u32::from(rd::<u16>(rec, 0xA8)), u32::from(rd::<u16>(rec, 0xAC)), bank_slot);
        } else {
            hw.load_sound_bank(u32::from(rd::<u16>(rec, 0xA8)), bank_slot);
        }
        wr::<u32>(rec, 0xA4, rd::<u32>(evp, 0));
        wr::<u32>(rec, 0x9C, 0);
        wr::<u32>(rec, 0x90, 0xC47A_0000);
        wr::<u32>(rec, 0x94, 0xC47A_0000);
        wr::<u32>(rec, 0x98, 0xC47A_0000);
    }

    /// With an attached entity (+0x110) and no event 0x3FB sound playing for this entity, plays resident
    /// sound event 0x3FB (bank 0x28, slot 0x2C, sfx 0) on that entity with volume 0.0, speed 1.0, play time
    /// 0 and max distance 2.5 at the position (-1000, -1000, -1000) (a local `CVector`).
    #[hook(addr = 0x4EC900, conv = thiscall, name = "CAEScriptAudioEntity::Service", expect = "83 EC 0C 56 8B F1")]
    pub fn service(self) {
        let mut pos = [0xC47A_0000u32; 3];
        let entity = self.crane().bits().read();
        if entity == 0 {
            return;
        }
        if sound_manager().are_sounds_of_this_event_playing_for_this_entity(0x3FB, self.ptr().addr() as u32)
            != 0
        {
            return;
        }
        let entity = self.crane().bits().read();
        let p = GPtr::from_raw(pos.as_mut_ptr().cast::<u8>());
        self.play_resident_sound_event(0x28, 0x2C, 0, 0x3FB, Vector::from(p), entity, 0, 0x3F80_0000, 0, 0x4020_0000);
    }
}

use crate::bindings::sound_set_position;
use crate::bindings::ambience_stop_special_mission_ambience_track;

#[hook]
impl AeScriptAudioEntity {
    /// For each of the 4 mission-audio records: the record's own sound (+0xA0) is cleared and the function
    /// returns when it ended (-1), else follows the record's entity (+0x9C; `SetPosition`). Any other sound
    /// is handled by its event (+0xC), once per record (the bytes run the switch inside the record loop):
    /// 0x68 / 0x412 / 0x48F / 0x499 / 0x47B stop after 300 / 300 / 300 / 300 / 500 ms past `this[+0x80]`
    /// (0x68 then plays resident event 0x3FD at the sound's position, else keeps volume/speed from
    /// +0x84/+0x88); 0x43E fades volume and speed after 4500 ms and plays mission bank sound 0x488 after
    /// 4800 ms (once, flag +0x7C); 0x459 / 0x45E move the volume towards the int8 at `[0xBD00F8] + event`
    /// (mode +0x8C = 1.0 up, 2.0 down then stop). The 0x488 sound: slot 3, sfx `GetRandomNumberInRange(1,
    /// 3)`, position a (-1000, -1000, -1000) local, volume delta 0, max distance 2.0, speed 1.0.
    #[hook(addr = 0x4EC970, conv = thiscall, name = "CAEScriptAudioEntity::UpdateParameters", expect = "83 EC 14 53 55 56")]
    pub fn update_parameters(self, sound: GPtr<u8>, pos: u32) {
        let mut local = [0xC47A_0000u32; 3];
        if sound.is_null() {
            return;
        }
        const ADJ: usize = 0x858B1C;
        for i in 0..4isize {
            let rec = self.ptr().byte_add(0x9C + i * 32);
            if rd::<u32>(rec, 4) == sound.addr() as u32 {
                if pos as u16 == 0xFFFF {
                    wr::<u32>(self.into(), (i + 5) * 32, 0);
                    return;
                }
                let ent = rd::<u32>(rec, 0);
                if ent != 0 {
                    let e = g::<u8>(ent as usize);
                    let m = rd::<u32>(e, 0x14);
                    let p = if m != 0 {
                        g::<u8>(m as usize + 0x30)
                    } else {
                        e.byte_add(4)
                    };
                    sound_set_position(sound.addr() as u32, rd::<u32>(p, 0), rd::<u32>(p, 4), rd::<u32>(p, 8));
                }
                continue;
            }
            let ev = rd::<i32>(sound, 0xC);
            let now = TIME_MS.get();
            let since = |ms: u32| now > self.last_mini_game_loop_trigger_time_ms().read().wrapping_add(ms);
            match ev {
                0x68 => {
                    if since(300) {
                        sound_stop_sound_and_forget(sound);
                        self.last_mini_game_loop_trigger_time_ms().write(0);
                        let phys = rd::<u32>(sound, 8);
                        self.play_resident_sound_event(0x28, 0x2C, 2, 0x3FD, Vector::from(sound.byte_add(0x24)), phys, 0xC140_0000, 0x3F80_0000, 0, 0x4020_0000);
                    } else {
                        wr::<f32>(sound, 0x14, x(self.crane_volume().read()).to_f32());
                        wr::<f32>(sound, 0x1C, x(self.crane_frequency_scaling().read()).to_f32());
                    }
                }
                0x43E => {
                    if since(4500) {
                        let v = x(rd::<f32>(sound, 0x14));
                        if v.fcom(x(g::<f32>(0x85A708).read())).test_any(0x41) {
                            sound_stop_sound_and_forget(sound);
                            self.last_mini_game_loop_trigger_time_ms().write(0);
                        } else {
                            wr::<f32>(sound, 0x14, v.fsub_m(g::<f32>(ADJ).read()).to_f32());
                        }
                        let zero = x(g::<f32>(0x858B50).read());
                        let s = x(rd::<f32>(sound, 0x1C));
                        if !s.fcom(zero).test_any(0x41) {
                            let t = s.fsub_m(g::<f32>(0x858CDC).read());
                            let r = if zero.fcom(t).test_any(0x41) { t } else { zero };
                            wr::<f32>(sound, 0x1C, r.to_f32());
                        }
                    }
                    if since(0x12C0) && !self.mini_game_one_shot_triggered().read() {
                        let r = crate::common::ae_random_int(1, 3) as u32;
                        let p = GPtr::from_raw(local.as_mut_ptr().cast::<u8>());
                        self.play_mission_bank_sound(0x488, Vector::from(p), 0, r, 3, 0, 0, 0x4000_0000, 0x3F80_0000);
                        self.mini_game_one_shot_triggered().write(true);
                    }
                }
                0x459 | 0x45E => {
                    let t = i32::from(rd::<i8>(g::<u8>(AUDIO_EVENT_VOLUMES.get() as usize), ev as isize));
                    let target = crate::common::xi(t).to_f32();
                    let mode = self.mission_sound_envelope_phase().read().to_bits();
                    if mode == 0x3F80_0000 {
                        let s = x(rd::<f32>(sound, 0x14));
                        if !s.fcom(x(target)).test_parity(0x05) {
                            let t = s.fadd_m(g::<f32>(ADJ).read());
                            let r = if t.fcom(x(target)).test_parity(0x05) {
                                x(target)
                            } else {
                                t
                            };
                            wr::<f32>(sound, 0x14, r.to_f32());
                        }
                    } else if mode == 0x4000_0000 {
                        let target = x(target).fsub_m(g::<f32>(0x859008).read()).to_f32();
                        let s = x(rd::<f32>(sound, 0x14));
                        if s.fcom(x(target)).test_any(0x41) {
                            sound_stop_sound_and_forget(sound);
                        } else {
                            let t = s.fsub_m(g::<f32>(ADJ).read());
                            let r = if t.fcom(x(target)).test_any(0x41) {
                                x(target)
                            } else {
                                t
                            };
                            wr::<f32>(sound, 0x14, r.to_f32());
                        }
                    }
                }
                0x412 | 0x48F | 0x499 | 0x47B if since(if ev == 0x47B { 500 } else { 300 }) => {
                    sound_stop_sound_and_forget(sound);
                    self.last_mini_game_loop_trigger_time_ms().write(0);
                }
                _ => {}
            }
        }
    }
}

#[hook]
impl AeFrontendAudioEntity {
    /// By event (jump table 0x4DEF30 / index bytes 0x4DEF4C): 0x1B..0x1E pan the sound with the play
    /// position (0..350): `SetPosition((±0.1, 0, ±(2 * pos * [0x85F104] - [0x858624])))` (x87 PC=24, x =
    /// -0.1 for 0x1B/0x1C, 0.1 for 0x1D/0x1E; z negated as `fsubr` for 0x1C/0x1E); 0x10 / 0x21 stop the
    /// sound once playing past `this[+0x90] + 1900` / `this[+0x94] + 100`. Finally the tracked sound
    /// (+0x98) ending (-1) clears it and the flag +0x7C.
    #[hook(addr = 0x4DEDA0, conv = thiscall, name = "CAEFrontendAudioEntity::UpdateParameters", expect = "83 EC 0C 55 56 57")]
    pub fn update_parameters(self, sound: AeSound, pos: u32) {
        if sound.is_null() {
            return;
        }
        let p = pos as i16;
        let ev = sound.event().read();
        match ev {
            0x1B..=0x1E if (0..=0x15E).contains(&p) => {
                let xb: u32 = if ev <= 0x1C { 0xBDCC_CCCD } else { 0x3DCC_CCCD };
                let v = crate::common::xi(i32::from(p)).fmul_m(ONE_OVER_350.get());
                let v = v.fadd(v);
                let c = g::<f32>(0x858624).read();
                let z = if ev == 0x1B || ev == 0x1D {
                    v.fsub_m(c)
                } else {
                    v.fsubr_m(c)
                };
                sound_set_position(sound.ptr().addr() as u32, xb, 0, z.to_f32().to_bits());
            }
            0x10 | 0x21 if p > 0 => {
                let (off, ms) = if ev == 0x10 { (0x90, 0x76C) } else { (0x94, 0x64) };
                if TIME_MS.get() > rd::<u32>(self.into(), off).wrapping_add(ms) {
                    sound_stop_sound_and_forget(sound.into());
                }
            }
            _ => {}
        }
        if self.amplifier_wake_up_sound().bits().read() == sound.ptr().addr() as u32 && p == -1 {
            self.amplifier_wake_up_sound().write(None);
            self.amplifier_wake_up().write(false);
        }
    }
}
use crate::bindings::cut_stop as cutscene_stop_cutscene_track;
use crate::bindings::frontend_add_audio_event;
use crate::bindings::hw_service;
use crate::bindings::ped_speech_reset;
use crate::bindings::player_vehicle_audio_settings_for_radio;
use crate::bindings::sm_service;
orig! {
    /// `CAEWeatherAudioEntity::StaticReset()` (0x5052B0)
    pub(crate) fn weather_static_reset() = cdecl 0x5052B0 => unported;
    impl AeFrontendAudioEntity {
        pub fn reset(self) = thiscall 0x4DD440 => unported;
    }
    impl AeCutsceneTrackManager {
        /// `CAECutsceneTrackManager` 0x4DC130 (beat-track preload, `(int16 track, bool)`)
        pub fn preload_beat_track(self, track: u32, b: u32) = thiscall 0x4DC130 => unported;
    }
}

#[hook]
impl AudioEngine {
    /// Sound manager service, collision entity (+0x4BC) reset, frontend (+0xB4) events 0x24 and 0x23
    /// (volume 0.0, speed 1.0) and reset, script entity (+0x2A0) reset, weather and ped speech static
    /// resets, sound manager reset, service and `PauseManually(1)`.
    #[hook(addr = 0x507C30, conv = thiscall, name = "CAudioEngine::ResetSoundEffects", expect = "56 8B F1 57 B9 B0 2C B6 00")]
    pub fn reset_sound_effects(self) {
        let sm = sound_manager();
        sm_service(sm.ptr().addr() as u32);
        self.collision_ae().reset();
        let fe = self.frontend_ae();
        frontend_add_audio_event(fe.ptr().addr() as u32, 0x24, 0, 0x3F80_0000);
        frontend_add_audio_event(fe.ptr().addr() as u32, 0x23, 0, 0x3F80_0000);
        fe.reset();
        self.script_ae().reset();
        weather_static_reset();
        ped_speech_reset();
        sm.reset();
        sm_service(sm.ptr().addr() as u32);
        sm.pause_manually(1);
    }

    /// Above the current effects fader factor the volume is limited to `factor + [0x858B4C]` (x87 PC=24);
    /// sets the fader factor to it and services the sound manager.
    #[hook(addr = 0x5078A0, conv = thiscall, name = "CAudioEngine::ServiceLoadingTune", expect = "B9 B8 F8 B5 00")]
    pub fn service_loading_tune(self, volume: u32) {
        let hw = audio_hardware();
        let f = hw.get_effects_fader_scaling_factor();
        let arg = x(f32::from_bits(volume));
        let mut out = volume;
        if !arg.fcom(f).test_any(0x41) {
            let t = f.fadd_m(g::<f32>(0x858B4C).read());
            if !t.fcom(arg).test_parity(0x05) {
                out = t.to_f32().to_bits();
            }
        }
        hw.set_effects_fader_scaling_factor(out);
        sm_service(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32);
    }

    /// Stops whatever plays on the music stream first: the radio (remembering its station at +2,
    /// `StopRadio(player vehicle settings, true)`, frontend event 0x23, then services radio and hardware
    /// until it is off), else an ambience track (`StopAmbienceTrack(true)`), else an active cutscene track
    /// (stop, then service until inactive); then tail-calls `CAECutsceneTrackManager::PreloadCutsceneTrack`
    /// with the argument words.
    #[hook(addr = 0x507E30, conv = thiscall, name = "CAudioEngine::PreloadCutsceneTrack", expect = "56 8B F1 B9 F8 B6 8C 00")]
    pub fn preload_cutscene_track(self, track: u32, wait: u32) {
        stop_music_stream_for_preload(self.into());
        cutscene_track_manager().preload_cutscene_track(track, wait);
    }
}

/// The common head of `CAudioEngine::PreloadCutsceneTrack` / `PreloadBeatTrack`.
fn stop_music_stream_for_preload(this: GPtr<u8>) {
    let audio_engine = AudioEngine::from(this);
    let radio = radio_track_manager();
    let hw = audio_hardware();
    let cut = cutscene_track_manager();
    if radio.is_radio_on() != 0 {
        let id = radio.get_current_radio_station_id();
        audio_engine.current_radio_station_id().write(id);
        let settings = GPtr::<u8>::from_addr(player_vehicle_audio_settings_for_radio() as usize);
        radio.stop_radio(VehicleAudioSettings::from(settings), 1);
        frontend_add_audio_event(GPtr::<u8>::addr(this.byte_add(0xB4)) as u32, 0x23, 0, 0x3F80_0000);
        while radio.is_radio_on() != 0 {
            let t = hw.get_track_play_time();
            radio.service(t);
            hw_service(hw.ptr().addr() as u32);
            sa_core::orig::busy_wait();
        }
    } else if ambience_track_manager().is_ambience_track_active() != 0 {
        AudioEngine::from(this).stop_ambience_track(1);
    } else {
        if cut.is_cutscene_track_active() != 0 {
            cutscene_stop_cutscene_track(cut.into());
        }
        while cut.is_cutscene_track_active() != 0 {
            let t = hw.get_track_play_time();
            cut.service(t);
            hw_service(hw.ptr().addr() as u32);
            sa_core::orig::busy_wait();
        }
    }
}

#[hook]
impl AudioEngine {
    /// Stops the music stream as `PreloadCutsceneTrack` does, then `CAECutsceneTrackManager` 0x4DC130
    /// `(track, 0)` (the argument word passed through).
    #[hook(addr = 0x507F40, conv = thiscall, name = "CAudioEngine::PreloadBeatTrack", expect = "56 8B F1 B9 F8 B6 8C 00")]
    pub fn preload_beat_track(self, track: u32) {
        stop_music_stream_for_preload(self.into());
        cutscene_track_manager().preload_beat_track(track, 0);
    }
}

orig! {
    /// `CAEPoliceScannerAudioEntity::Reset()` (0x4E6E90)
    fn ps_reset_call() = cdecl 0x4E6E90 => ps_reset;
    impl AeWeaponAudioEntity {
        pub fn reset(self) = thiscall 0x503490 => unported;
    }
}

#[hook]
impl AudioEngine {
    /// Services the sound manager, then stops the music stream: the radio (`StopRadio(null, true)` and
    /// service radio + hardware until off), else an ambience track (`StopAmbienceTrack(true)`,
    /// `StopSpecialMissionAmbienceTrack`), else an active cutscene track (stop, service until inactive).
    /// Then resets collision (+0x4BC), radio, ambience, frontend (+0xB4, events 0x24 / 0x23 first), script
    /// (+0x2A0), the weapon entity (+0x1E34, when set), weather, ped speech, police scanner and the sound
    /// manager (reset, service, `PauseManually(1)`), and clears +2 (0xFF), +0, +1.
    #[hook(addr = 0x507A90, conv = thiscall, name = "CAudioEngine::Reset", expect = "56 8B F1 B9 B0 2C B6 00")]
    pub fn reset(self) {
        let sm = sound_manager();
        let radio = radio_track_manager();
        let hw = audio_hardware();
        let cut = cutscene_track_manager();
        let amb = ambience_track_manager();
        sm_service(sm.ptr().addr() as u32);
        if radio.is_radio_on() != 0 {
            radio.stop_radio(VehicleAudioSettings::from(GPtr::<u8>::from_addr(0)), 1);
            while radio.is_radio_on() != 0 {
                let t = hw.get_track_play_time();
                radio.service(t);
                hw_service(hw.ptr().addr() as u32);
                sa_core::orig::busy_wait();
            }
        } else if amb.is_ambience_track_active() != 0 {
            self.stop_ambience_track(1);
            ambience_stop_special_mission_ambience_track(amb.into());
        } else if cut.is_cutscene_track_active() != 0 {
            cutscene_stop_cutscene_track(cut.into());
            while cut.is_cutscene_track_active() != 0 {
                let t = hw.get_track_play_time();
                cut.service(t);
                hw_service(hw.ptr().addr() as u32);
                sa_core::orig::busy_wait();
            }
        }
        self.collision_ae().reset();
        radio.reset();
        amb.reset();
        let fe = self.frontend_ae();
        frontend_add_audio_event(fe.ptr().addr() as u32, 0x24, 0, 0x3F80_0000);
        frontend_add_audio_event(fe.ptr().addr() as u32, 0x23, 0, 0x3F80_0000);
        fe.reset();
        self.script_ae().reset();
        let weapon = self.global_weapon_ae().get();
        if !weapon.is_null() {
            AeWeaponAudioEntity::from(weapon).reset();
        }
        weather_static_reset();
        ped_speech_reset();
        ps_reset_call();
        sm.reset();
        sm_service(sm.ptr().addr() as u32);
        sm.pause_manually(1);
        self.current_radio_station_id().write(0xFF);
        self.playing_mission_complete_track().write(false);
        self.stopping_mission_complete_track().write(false);
    }
}

use sa_core::bindings::stricmp as crt_stricmp;

/// `CAudioZones::SwitchAudioZone(const char* name, bool enable)` (0x508320): sets bit 0 of the flags word
/// (+0xA) of every audio box (0xB6EBA8, 0x1C bytes, count 0xB6DCC8) and then every audio sphere (0xB6DCD0,
/// 0x18 bytes, count 0xB6DCC4) whose name equals `name` (`_stricmp`), to `enable & 1`. Counts are re-read
/// each iteration.
#[hook(addr = 0x508320, conv = cdecl, name = "CAudioZones::SwitchAudioZone", expect = "A1 C8 DC B6 00")]
pub fn audio_zones_switch_audio_zone(name: u32, enable: u32) {
    let bit = (enable as u8 & 1) as u16;
    for (count, base, stride) in [
        (0xB6DCC8usize, 0xB6EBA8usize, 0x1Cusize),
        (0xB6DCC4, 0xB6DCD0, 0x18),
    ] {
        let mut i = 0usize;
        while (i as i32) < g::<i32>(count).read() {
            let zone = base + i * stride;
            if crt_stricmp(GPtr::from_addr(name as usize), GPtr::from_addr((zone as u32) as usize)) == 0 {
                let f = g::<u16>(zone + 0xA);
                f.write((f.read() & 0xFFFE) | bit);
            }
            i += 1;
        }
    }
}

/// `FUN_004dc670` (0x4DC670, a `CVector ==` helper, cdecl): 1 when the three components of `*a` and `*b`
/// compare equal (x87 `fcomp`, so -0.0 == 0.0 and NaN != NaN), else 0 (full EAX).
#[hook(addr = 0x4DC670, conv = cdecl, name = "FUN_004dc670", expect = "8B 4C 24 04 D9 01")]
pub fn vector_equal(a: GPtr<u8>, b: GPtr<u8>) -> u32 {
    for off in [0isize, 4, 8] {
        if x(rd::<f32>(a, off)).fcom(x(rd::<f32>(b, off))).test_parity(0x44) {
            return 0;
        }
    }
    1
}

/// `FUN_004e3350` (0x4E3350, a ped-speech slot initialiser, thiscall): word +0 = 0, +4 / +8 / +0x10 = 0,
/// words +0xC / +0xE / +0x14 / +0x16 = -1, bytes +0x19 / +0x1A / +0x18 = 0 (store order of the bytes).
/// Returns the original's EAX (0); EDX = -1 is not modelled (both callers overwrite it).
#[hook(addr = 0x4E3350, conv = thiscall, name = "FUN_004e3350", expect = "33 C0 83 CA FF")]
pub fn ped_speech_slot_init(this: AePedSpeechSlot) -> u32 {
    this.status().write(0);
    this.audio_entity().write(None);
    this.sound().write(None);
    this.sound_id().write(-1);
    this.sound_bank_id().write(0xFFFF);
    this.start_playback_time().write(0);
    this.g_ctx().write(0xFFFF);
    this.ped_audio_type().write(0xFFFF);
    this.is_reserved_for_ped_conversation().write(false);
    this.is_reserved_for_player_conversation().write(false);
    this.force_audible().write(false);
    0
}

#[hook]
impl AeCutsceneTrackManager {
    /// Track id +0xC (sign-extended), +0x14 = 0, status +8 = 0; with `wait` services itself (track play
    /// time) and the hardware until the status is 2.
    #[hook(addr = 0x4DC0E0, conv = thiscall, name = "CAECutsceneTrackManager::PreloadCutsceneTrack", expect = "56 8B F1 0F BF 4C 24 08")]
    pub fn preload_cutscene_track(self, track: u32, wait: u32) {
        self.track_id().write(i32::from(track as i16) as u32);
        self.f14().write(0);
        self.status().write(0);
        if wait as u8 == 0 {
            return;
        }
        let hw = audio_hardware();
        loop {
            let t = hw.get_track_play_time();
            self.service(t);
            hw_service(hw.ptr().addr() as u32);
            if (self.status().read() as u32) == 2 {
                break;
            }
            // the stream thread loads the track meanwhile (phase B's deterministic mode steps it here)
            sa_core::orig::busy_wait();
        }
    }
}

use crate::bindings::env_get_doppler as env_get_doppler_relative_frequency;

#[hook]
impl AeScriptAudioEntity {
    /// catalogue `-1`. `ProcessMissionAudioEvent(event, (-1000, -1000, -1000), physical, a, b)` with a
    /// local position, the argument words passed through.
    #[hook(addr = 0x4EE960, conv = thiscall, name = "CAEScriptAudioEntity::ReportMissionAudioEvent-1", expect = "83 EC 0C 8B 44 24 1C")]
    pub fn script_report_mission_audio_event_physical(self, event: u32, physical: u32, a: u32, b: u32) {
        let mut pos = [0xC47A_0000u32; 3];
        let p = GPtr::from_raw(pos.as_mut_ptr().cast::<u8>());
        self.process_mission_audio_event(event, p, physical, a, b);
    }
}

/// `CAESound::GetRelativePlaybackFrequencyWithDoppler()` (0x4EF400, ST0): the speed (+0x64) for
/// relative (frontend) sounds, else `GetDopplerRelativeFrequency(+0x4C, +0x48, +0x44, +0x40, +0x50) *
/// speed` (x87 PC=24; the floats pass through `fld`/`fstp`).
#[hook(addr = 0x4EF400, conv = thiscall, name = "CAESound::GetRelativePlaybackFrequencyWithDoppler", expect = "56 8B F1 F6 46 56 01")]
pub fn sound_get_relative_playback_frequency_with_doppler(this: GPtr<u8>) -> f32 {
    let audio_engine = AudioEngine::from(this);
    if rd::<u8>(this, 0x56) & 1 != 0 {
        return x(rd::<f32>(this, 0x64)).to_f32();
    }
    let fb = |off: isize| x(rd::<f32>(this, off)).to_f32().to_bits();
    let d = env_get_doppler_relative_frequency(
        fb(0x4C),
        fb(0x48),
        audio_engine.beat_info().beat_window().at(7).key().read(),
        audio_engine.beat_info().beat_window().at(7).time().read(),
        fb(0x50),
    ) as f32;
    x(d).fmul_m(rd::<f32>(this, 0x64)).to_f32()
}

use sa_world::bindings::get_remap_index as vehicle_get_remap_index;
use sa_core::bindings::find_player_ped as world_find_player_ped;
use sa_stream::bindings::find_player_wanted as world_find_player_wanted;
use sa_world::bindings::find_smallest_zone_for_position as zones_find_smallest_zone_for_position;
use sa_world::bindings::get_task_jet_pack as ped_intelligence_get_task_jet_pack;
use sa_world::bindings::get_task_swim as ped_intelligence_get_task_swim;
orig! {
    /// `CAEPoliceScannerAudioEntity::PlayPoliceScannerDialogue(int16* a, int16* b)` (0x4E6ED0)
    fn ps_play_police_scanner_dialogue_call(this: GPtr<u8>, a: u32, b: u32) = thiscall 0x4E6ED0 => ps_play_police_scanner_dialogue;
}

/// `CAEPoliceScannerAudioEntity::AddAudioEvent(eAudioEvents, eCrimeType, const CVector&)` (0x4E71E0): for
/// event 0xA4 and crime types 2..22 builds two 10-entry (bank, sound) int16 lists (initialised to -1) and
/// plays them as a scanner dialogue. List A: an intro (0x96, `[0x8C8160 + 2 * GetRandomNumberInRange(0,
/// 3)]`), the crime (0x97, `[0x8C8168 + 2 * crime]`), then for the smallest zone at the position whose
/// 8-byte label matches one of the 194 entries of 0x8C8198 (with a sound in 0x8C87A8 >= 0): when
/// 0x8C8930 flags it, north/south (0x95, 2 / 3) and east/west/centre (0x95, 1 / 4 / 0, skipped after a
/// north/south word) from the zone box (x87 PC=24: centre = min + size * [0x858B8C], margin = size *
/// [0x858C84]), and the zone name (0x93, `[0x8C87A8]`); unknown zones end the event. List B describes the
/// player whose wanted record (+0x21C) is this entity: in a vehicle with a known model class (+0x1D4,
/// 0..45, `[0x8C89F8] >= 0`): (0x96, 7), (0x96, 1 or 3 by class), a colour from the remap index or the
/// paint byte +0x434 (0x94, ...) when 0x8C8A54 allows, and the model (0x98, ...); on foot: swimming (2) or
/// not jetpacking (4) as (0x96, 7) ... (0x96, n).
#[hook(addr = 0x4E71E0, conv = thiscall, name = "CAEPoliceScannerAudioEntity::AddAudioEvent", expect = "83 EC 30 8B 44 24 34")]
pub fn ps_add_audio_event(this: GPtr<u8>, event: u32, crime: u32, pos: Vector) {
    let mut a = [0xFFFFu16; 10];
    let mut b = [0xFFFFu16; 10];
    if event != 0xA4 {
        return;
    }
    let crime = crime as i32;
    if crime <= 1 || crime >= 0x17 {
        return;
    }
    a[0] = 0x96;
    let r = crate::common::ae_random_int(0, 3);
    let intro = g::<u16>((0x8C8160 + r * 2) as u32 as usize).read();
    let crime_word = g::<u16>((0x8C8168 + crime * 2) as usize).read();
    a[1] = intro;
    a[2] = 0x97;
    a[3] = crime_word;
    let zone = GPtr::<u8>::addr(zones_find_smallest_zone_for_position(pos.ptr().cast(), 1)) as u32;
    if zone == 0 {
        return;
    }
    let z = g::<u8>(zone as usize);
    let (l0, l1) = (rd::<u32>(z, 8), rd::<u32>(z, 0xC));
    let Some(idx) = (0..0xC2usize).find(|&i| {
        g::<u32>(0x8C8198 + i * 8).read() == l0
            && g::<u32>(0x8C819C + i * 8).read() == l1
            && g::<i16>(0x8C87A8 + i * 2).read() >= 0
    }) else {
        return;
    };
    if g::<u8>(0x8C8930 + idx).read() != 0 {
        let x1 = i32::from(rd::<i16>(z, 0x10));
        let y1 = i32::from(rd::<i16>(z, 0x12));
        let w = i32::from(rd::<i16>(z, 0x16)) - x1;
        let h = i32::from(rd::<i16>(z, 0x18)) - y1;
        let k = g::<f32>(0x858B8C).read();
        let k2 = g::<f32>(0x858C84).read();
        let xi = crate::common::xi;
        let cx = xi(w).fmul_m(k).fadd(xi(x1)).to_f32();
        let cy = x(k).fmul(xi(h)).fadd(xi(y1)).to_f32();
        let qx = xi(w).fmul_m(k2).to_f32();
        let hk = xi(h).fmul_m(k2);
        let py = x(pos.y().read());
        let mut ns = false;
        if !py.fcom(x(cy).fadd(hk)).test_any(0x41) {
            a[5] = 2;
            ns = true;
        } else if !py.fcom(x(cy).fsub(hk)).test_parity(0x05) {
            a[5] = 3;
            ns = true;
        }
        if ns {
            a[4] = 0x95;
        }
        let px = pos.x().read();
        if !x(qx).fadd_m(cx).fcom(x(px)).test_parity(0x05) {
            a[7] = 1;
            a[6] = 0x95;
        } else if !x(cx).fsub_m(qx).fcom(x(px)).test_any(0x41) {
            a[7] = 4;
            a[6] = 0x95;
        } else if !ns {
            a[7] = 0;
            a[6] = 0x95;
        }
    }
    a[8] = 0x93;
    a[9] = g::<u16>(0x8C87A8 + idx * 2).read();
    let mut ped = 0u32;
    for i in 0..2 {
        if (GPtr::<u8>::addr(world_find_player_wanted(i)) as u32).wrapping_add(0x21C) == this.addr() as u32 {
            ped = GPtr::<u8>::addr(world_find_player_ped(i)) as u32;
        }
    }
    if ped != 0 {
        let p = g::<u8>(ped as usize);
        if rd::<u32>(p, 0x46C) & 0x100 != 0 {
            let veh = rd::<GPtr<u8>>(p, 0x58C);
            if !veh.is_null() {
                let class = i32::from(rd::<i8>(veh, 0x1D4));
                if (0..0x2E).contains(&class) && g::<i16>(0x8C89F8 + class as usize * 2).read() >= 0 {
                    let c = class as usize;
                    b[0] = 0x96;
                    b[1] = 7;
                    b[2] = 0x96;
                    b[3] = if matches!(class, 0x19 | 0x1D | 0x1E | 0x25 | 0x29 | 0x22) {
                        3
                    } else {
                        1
                    };
                    if g::<u8>(0x8C8A54 + c).read() != 0 {
                        if vehicle_get_remap_index(veh) as i32 != -1 {
                            b[7] = 4;
                            b[6] = 0x94;
                        } else {
                            let paint = rd::<u8>(veh, 0x434);
                            if paint != 0 && paint < 0x7F {
                                let colour = g::<i16>(0x8C8A88 + usize::from(paint) * 2).read();
                                if colour >= 0 {
                                    b[7] = colour as u16;
                                    b[6] = 0x94;
                                }
                            }
                        }
                    }
                    b[8] = 0x98;
                    b[9] = g::<u16>(0x8C89F8 + c * 2).read();
                }
            }
        } else {
            let intel = rd::<u32>(p, 0x47C);
            let foot = if GPtr::<u8>::addr(ped_intelligence_get_task_swim(GPtr::from_addr(intel as usize))) as u32 != 0 {
                Some(2)
            } else if GPtr::<u8>::addr(ped_intelligence_get_task_jet_pack(GPtr::from_addr(intel as usize))) as u32 == 0 {
                Some(4)
            } else {
                None
            };
            if let Some(n) = foot {
                b[9] = n;
                b[0] = 0x96;
                b[1] = 7;
                b[8] = 0x96;
            }
        }
    }
    let pa = GPtr::from_raw(a.as_mut_ptr().cast::<u8>()).addr() as u32;
    let pb = GPtr::from_raw(b.as_mut_ptr().cast::<u8>()).addr() as u32;
    ps_play_police_scanner_dialogue_call(this, pa, pb);
}

use crate::bindings::sm_request_new_sound;
use sa_world::bindings::sound_dtor;
use crate::bindings::sound_initialise;

/// `CAEPoliceScannerAudioEntity::PlayLoadedDialogue()` (0x4E6F60): picks the first loaded slot (state 3)
/// at or after the first playing one (state 5; from slot 0 when none) and plays it: a stack `CAESound`
/// (only its entity pointer +8 pre-cleared, then `Initialise(slot + 33, sound id of the list pair, this,
/// (0, 1, 0), volume = (int8) [[0xBD00F8] + 0xA4] + [0xB61CF8], 1, 1, 1, 0, 0, 0, 0)`, +0x10 = (float) slot
/// index, event +0xC = 0xA4, flags +0x56 = 0x107), `RequestNewSound` into 0xB61D00; a granted sound marks
/// the slot 5 and the state 7. Without a loaded slot: reports events 0x31 (`[0xB61D54]` + offset) and
/// 0x30; a second list already used (0xB61D04) finishes the dialogue, else switches to list B (0xB61D20),
/// re-preps the slots, clears 0xB61D0C, sets 0xB61D08 = now + `[0x8C8148]` and the state 2. The stack sound
/// is destroyed (`~CAESound`) on every path. Its bytes not written by `Initialise` are zero here and
/// stack leftovers in the original (copied by `RequestNewSound`).
#[hook(addr = 0x4E6F60, conv = thiscall, name = "CAEPoliceScannerAudioEntity::PlayLoadedDialogue", expect = "6A FF 68 78 C0 83 00", peek = 0x80)]
pub fn ps_play_loaded_dialogue_port(this: GPtr<u8>) {
    // the original's `CAESound` local (entry ESP - 0x80) is uninitialised: its stack residue (`peek`)
    let mut buf = crate::port3_lead::stack_local::<0x1D>(0x4E6F60, -0x80);
    let sound = AeSound::from(GPtr::from_raw(buf.as_mut_ptr().cast::<u8>()));
    sound.physical_entity().clear();
    let slot_state = |i: usize| g::<u16>(PS_SLOTS + i * 2).read();
    let start = (0..5usize).find(|&i| slot_state(i) == 5).unwrap_or(0);
    let loaded = (start..5usize).find(|&i| slot_state(i) == 3);
    if let Some(i) = loaded {
        let v = i32::from(rd::<i8>(g::<u8>(AUDIO_EVENT_VOLUMES.get() as usize), 0xA4));
        let vol = crate::common::xi(v)
            .fadd_m(g::<f32>(PS_CF8).read())
            .to_f32()
            .to_bits();
        let list = PS_CURRENT_SLOTS.get();
        let sfx = u32::from(g::<u16>(list as usize + i * 4 + 2).read());
        sound_initialise(
            sound.into(),
            i as u32 + 0x21,
            sfx,
            this.addr() as u32,
            0,
            0x3F80_0000,
            0,
            vol,
            0x3F80_0000,
            0x3F80_0000,
            0x3F80_0000,
            0,
            0,
            0,
            0,
        );
        sound.client_variable().write(crate::common::xi(i as i32).to_f32());
        sound.flags().write(AeSoundFlags::from_bits_retain(0x107));
        sound.event().write(0xA4);
        let got = sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, sound.ptr().addr() as u32);
        PS_SOUND.set(got);
        if got != 0 {
            g::<u16>(PS_SLOTS + i * 2).write(5);
            g::<u16>(PS_PLAYBACK_STATE).write(7);
        }
    } else {
        let engine = audio_engine();
        let v = x(UNKNOWN_B61D54.get())
            .fadd_m(g::<f32>(PS_CF8).read())
            .to_f32();
        engine_report_frontend_audio_event(engine.into(), 0x31, f32::from_bits(v.to_bits()), f32::from_bits(0x3F80_0000));
        engine_report_frontend_audio_event(engine.into(), 0x30, f32::from_bits(0), f32::from_bits(0x3F80_0000));
        if SECTION_PLAYING.get() != 0 {
            ps_finished_playing_call();
        } else {
            PS_CURRENT_SLOTS.set(PS_LIST_B as u32);
            SECTION_PLAYING.set(1);
            for k in 0..5usize {
                let e = g::<i16>(PS_LIST_B + k * 4);
                let neg = e.read() < 0 || e.byte_add(2).read() < 0;
                g::<u16>(PS_SLOTS + k * 2).write(u16::from(neg));
            }
            let t = TIME_MS.get().wrapping_add(UNKNOWN_8C8148.get());
            PLAYBACK_START_TIME.set(0);
            ABORT_PLAYBACK_TIME.set(t);
            g::<u16>(PS_PLAYBACK_STATE).write(2);
        }
    }
    sound_dtor(sound.into());
}
use crate::bindings::sound_register_with_physical_entity;
use crate::bindings::vector_equal as vector_equal_call;

#[hook]
impl AeScriptAudioEntity {
    /// When the bank is loaded in the slot, (re)initialises the entity's own sound (+8) at the physical's
    /// position, else at `pos`, or frontend-relative at (0, 1, 0) when `pos` is unset (-1000 bitwise) or
    /// (0, 0, 0) (`FUN_004dc670`); volume = `(int8) [[0xBD00F8] + event] + volumeDelta` (x87 PC=24); then
    /// play time (+0x64 = sound +0x5C) = `playTime`, flags word +0x5E = 0x26, `SetFlags(1, relative)`, with
    /// a physical `SetFlags(0x80, 1)` + `RegisterWithPhysicalEntity`, event (+0x14) = `(uint16) event` and
    /// `RequestNewSound`. The volume reuses the original's second argument slot (not modelled).
    #[allow(clippy::too_many_arguments)]
    #[hook(addr = 0x4EC550, conv = thiscall, name = "CAEScriptAudioEntity::PlayResidentSoundEvent", expect = "83 EC 10 8B 44 24 14")]
    pub fn play_resident_sound_event(self, slot: u32, bank: u32, sfx: u32, event: u32, pos: Vector, physical: u32, vol_delta: u32, speed: u32, play_time: u32, max_dist: u32) {
        if audio_hardware().is_sound_bank_loaded(bank, slot) == 0 {
            return;
        }
        let ev = event as u16;
        let base = i32::from(rd::<i8>(g::<u8>(AUDIO_EVENT_VOLUMES.get() as usize), ev as isize));
        let vol = crate::common::xi(base)
            .fadd_m(f32::from_bits(vol_delta))
            .to_f32()
            .to_bits();
        let mut relative = 0u32;
        let (px, py, pz);
        if physical != 0 {
            let e = g::<u8>(physical as usize);
            let m = rd::<u32>(e, 0x14);
            let p = Vector::from(if m != 0 {
                g::<u8>(m as usize + 0x30)
            } else {
                e.byte_add(4)
            });
            (px, py, pz) = (p.x().read().to_bits(), p.y().read().to_bits(), p.z().read().to_bits());
        } else {
            let unset = (0..3).all(|k| rd::<u32>(pos.into(), k * 4) == 0xC47A_0000);
            let mut zero = [0u32; 3];
            let at_origin =
                !unset && vector_equal_call(pos.into(), GPtr::from_raw(zero.as_mut_ptr().cast::<u8>())) as u8 != 0;
            if unset || at_origin {
                (px, py, pz) = (0, 0x3F80_0000, 0);
                relative = 1;
            } else {
                (px, py, pz) = (pos.x().read().to_bits(), pos.y().read().to_bits(), pos.z().read().to_bits());
            }
        }
        let sound = self.temp_sound();
        sound_initialise(
            sound.into(),
            slot,
            sfx,
            self.ptr().addr() as u32,
            px,
            py,
            pz,
            vol,
            max_dist,
            speed,
            0x3F80_0000,
            0,
            0,
            0,
            0,
        );
        self.temp_sound().play_time().write(play_time as u16 as i16);
        self.temp_sound().flags().write(AeSoundFlags::from_bits_retain(0x26));
        sound_set_flags(sound.into(), 1, relative);
        if physical != 0 {
            sound_set_flags(sound.into(), 0x80, 1);
            sound_register_with_physical_entity(sound.into(), GPtr::from_addr(physical as usize));
        }
        self.temp_sound().event().write(u32::from(ev) as i32);
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, sound.ptr().addr() as u32);
    }

    /// For mission slots 2..3 (and, with `skipIfPlaying`, no sound of this event playing for the entity)
    /// whose bank (+0xA8 of the slot record) is loaded in bank slot `slot + 26`: (re)initialises the
    /// entity's sound (+8) like `PlayResidentSoundEvent`, with these position rules: the physical's
    /// position; else `pos` compared (`FUN_004dc670`) with (-1000, -1000, -1000) and (0, 0, 0) (relative at
    /// (0, 1, 0)), then (-1, 0, 0) and (1, 0, 0) (relative at `pos`), else `pos`; flags word +0x5E = 6. The
    /// original reuses its argument slots for the volume, bank slot and event (not modelled).
    #[allow(clippy::too_many_arguments)]
    #[hook(addr = 0x4EC6D0, conv = thiscall, name = "CAEScriptAudioEntity::PlayMissionBankSound", expect = "83 EC 10 53 8A 5C 24 28")]
    pub fn play_mission_bank_sound(self, event: u32, pos: Vector, physical: u32, sfx: u32, slot: u32, skip_if_playing: u32, vol_delta: u32, max_dist: u32, speed: u32) {
        let sl = slot as u8;
        if !(2..4).contains(&sl) {
            return;
        }
        if skip_if_playing as u8 != 0
            && sound_manager().are_sounds_of_this_event_playing_for_this_entity(event, self.ptr().addr() as u32) != 0
        {
            return;
        }
        let bank_slot = u32::from(sl) + 0x1A;
        let bank = u32::from(rd::<u16>(self.into(), isize::from(sl) * 32 + 0xA8));
        if audio_hardware().is_sound_bank_loaded(bank, bank_slot) == 0 {
            return;
        }
        let ev = event as u16;
        let base = i32::from(rd::<i8>(g::<u8>(AUDIO_EVENT_VOLUMES.get() as usize), ev as isize));
        let vol = crate::common::xi(base)
            .fadd_m(f32::from_bits(vol_delta))
            .to_f32()
            .to_bits();
        let mut relative = 0u32;
        let (px, py, pz);
        if physical != 0 {
            let e = g::<u8>(physical as usize);
            let m = rd::<u32>(e, 0x14);
            let p = Vector::from(if m != 0 {
                g::<u8>(m as usize + 0x30)
            } else {
                e.byte_add(4)
            });
            (px, py, pz) = (p.x().read().to_bits(), p.y().read().to_bits(), p.z().read().to_bits());
        } else {
            let mut v = [0u32; 3];
            let vp = GPtr::from_raw(v.as_mut_ptr().cast::<u8>());
            let mut is = |vals: [u32; 3]| {
                v = vals;
                vector_equal_call(pos.into(), vp) as u8 != 0
            };
            let own = (pos.x().read().to_bits(), pos.y().read().to_bits(), pos.z().read().to_bits());
            if is([0xC47A_0000; 3]) || is([0; 3]) {
                (px, py, pz) = (0, 0x3F80_0000, 0);
                relative = 1;
            } else if is([0xBF80_0000, 0, 0]) || is([0x3F80_0000, 0, 0]) {
                (px, py, pz) = (pos.x().read().to_bits(), pos.y().read().to_bits(), pos.z().read().to_bits());
                relative = 1;
            } else {
                (px, py, pz) = own;
            }
        }
        let sound = self.temp_sound();
        sound_initialise(
            sound.into(),
            bank_slot,
            sfx,
            self.ptr().addr() as u32,
            px,
            py,
            pz,
            vol,
            max_dist,
            speed,
            0x3F80_0000,
            0,
            0,
            0,
            0,
        );
        self.temp_sound().flags().write(AeSoundFlags::from_bits_retain(6));
        sound_set_flags(sound.into(), 1, relative);
        if physical != 0 {
            sound_set_flags(sound.into(), 0x80, 1);
            sound_register_with_physical_entity(sound.into(), GPtr::from_addr(physical as usize));
        }
        self.temp_sound().event().write(u32::from(ev) as i32);
        sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, sound.ptr().addr() as u32);
    }
}

use sa_world::bindings::stats_get_full_favorite_radio_station_list;

#[hook]
impl AeRadioTrackManager {
    /// Clears the flags, copies the 14 favourite-station listen times
    /// (`CStats::GetFullFavoriteRadioStationList`) to +0x18, resets per station (in this order) the music
    /// (0xB62B40, 5), ident (0xB62980, 8), advert (0xB620C0, 40) and DJ banter (0xB61D78, 15) histories to
    /// -1, the station record (+0x100 + 0x2C * station: +0xC/+0x10/+0x14 = -1, day/hour bytes = 0xFF, three
    /// (length 0, track -1, type 6) entries) and the retune byte (+8 + station); then picks a random
    /// station `GetRandomNumberInRange(1, 13)` (+0xAD), clears the queue (+0x88 ids -1, +0xB4 types 6,
    /// +0xBB indices -1) and the current settings and copies them to the previous settings (+0xC4, 15
    /// dwords); finally the special banter state (0xB62C73 = 3, 0xB62C72 = -1) and the statistics bytes (as
    /// `ResetStatistics`).
    #[hook(addr = 0x4E7F80, conv = thiscall, name = "CAERadioTrackManager::Reset", expect = "83 EC 10 53 55")]
    pub fn reset(self) {
        self.initialised().write(false);
        self.display_station_name().write(false);
        let fav = stats_get_full_favorite_radio_station_list();
        for i in 0..14isize {
            wr::<u32>(self.into(), 0x18 + i * 4, rd::<u32>(fav, i * 4));
        }
        let fill = |base: usize, n: usize| {
            for j in 0..n {
                g::<u32>(base + j * 4).write(0xFFFF_FFFF);
            }
        };
        for k in 0..14usize {
            fill(0xB62B40 + k * 0x14, 5);
            fill(0xB62980 + k * 0x20, 8);
            fill(0xB620C0 + k * 0xA0, 40);
            fill(0xB61D78 + k * 0x3C, 15);
            let r = 0x100 + k as isize * 0x2C;
            wr::<i32>(self.into(), r + 0xC, -1);
            wr::<i32>(self.into(), r + 0x10, -1);
            wr::<u8>(self.into(), r + 0x27, 0xFF);
            wr::<u8>(self.into(), r + 0x28, 0xFF);
            wr::<i32>(self.into(), r + 0x14, -1);
            for j in 0..3isize {
                wr::<u32>(self.into(), r + 4 * j, 0);
                wr::<i32>(self.into(), r + 0x18 + 4 * j, -1);
                wr::<u8>(self.into(), r + 0x24 + j, 6);
            }
            wr::<u8>(self.into(), 8 + k as isize, 0);
        }
        let st = crate::common::ae_random_int(1, 13);
        self.requested_settings().station_id().write(st as u8);
        self.requested_settings().bass_setting().write(0);
        self.requested_settings().track_flags().write(2);
        for i in 0..5isize {
            wr::<u8>(self.into(), 0xBB + i, 0xFF);
            wr::<i32>(self.into(), 0x88 + 4 * i, -1);
            wr::<u8>(self.into(), 0xB4 + i, 6);
        }
        self.requested_settings().curr_track_id().write(-1);
        self.requested_settings().prev_track_id().write(-1);
        self.requested_settings().play_time().write(0);
        self.requested_settings().track_length_ms().write(0);
        self.requested_settings().curr_track_type().write(6);
        self.requested_settings().curr_track_idx().write(-1);
        self.requested_settings().prev_track_type().write(6);
        self.requested_settings().prev_track_idx().write(-1);
        for off in [0x6C, 0x70, 0x50, 0x54, 0x58] {
            wr::<u32>(self.into(), off, 0);
        }
        self.prev().write(0);
        self.play_begin_time().write(0);
        self.retune_started_time().write(0);
        self.enabled_in_pause_mode().write(false);
        self.saved_game_clock_days().write(0xFF);
        self.saved_game_clock_hours().write(0xFF);
        self.radio_auto_select().write(true);
        self.bass_enhance().write(true);
        for i in 0..15isize {
            wr::<u32>(self.into(), 0xC4 + i * 4, rd::<u32>(self.into(), 0x88 + i * 4));
        }
        self.saved_radio_station_id().write(-1);
        self.radio_station_menu_request().write(-1);
        self.radio_station_script_request().write(-1);
        g::<u8>(0xB62C73).write(3);
        g::<u8>(0xB62C72).write(0xFF);
        self.pause_mode().write(false);
        self.retune_just_started().write(false);
        self.radio_ducked_volume().write(0.0);
        self.radio_duck_fade_rate().write(0.0);
        for a in (0xB62C5B..=0xB62C71usize).rev() {
            g::<u8>(a).write(0);
        }
        STATS_LAST_HIT_GAME_CLOCK_DAYS.set(0xFF);
        STATS_LAST_HIT_GAME_CLOCK_HOURS.set(0xFF);
        g::<u8>(0xB62C58).write(0xFF);
    }
}
use sa_input::bindings::get_pad as pad_get_pad;
orig! {
    /// `FUN_004e7f20` (0x4E7F20, a `CPad` query used for the user-track skip)
    fn pad_query_4e7f20(pad: GPtr<u8>) -> u8 = thiscall 0x4E7F20 => unported;
    impl AeRadioTrackManager {
        pub fn check_for_track_concatenation(self) = thiscall 0x4EA930 => unported;
    }
}

#[hook]
impl AeRadioTrackManager {
    /// Stores the play time (+0xE0; the previous one at 0x8CBA68), track length (+0xE4) and playing track
    /// (+0xD8); runs the mission-stat and retune checks (or the pause variant); handles a pending start (+0
    /// set in mode 7: for station 13 the player vehicle's radio type, else unless an ambience track plays:
    /// mode 0 and `IsVehicleRadioActive`); then by mode +0x68 (jump table 0x4EBF10): 0 starts the queued
    /// track (bass, `PlayTrack`), mode 1; 1 waits for the start (-2: event 0x23, `StartTrackPlayback`, time
    /// stamps, mode 2) or a failure (-8: the user-track station refills its queue with an advert and a user
    /// track, mode 0); 2 plays: user-track rotation for station 12 at -6, history adds by track type for a
    /// newly playing current/next track, the user-track skip (pad query 0x4E7F20: `StopRadio`, recursive
    /// `Service` until off, `StartRadio`) and every frame `CheckForPause`, `UpdateRadioVolumes`,
    /// `CheckForTrackConcatenation` and event 0x23; 3 and 5 stop the track (mode 6); 4 goes to 5; 6 waits
    /// for the stop (-6 / -8: mode 7; -7 / -2: `StopTrack` again).
    #[hook(addr = 0x4EB9A0, conv = thiscall, name = "CAERadioTrackManager::Service", expect = "55 8B E9 8B 85 E0 00 00 00")]
    pub fn service(self, play_time: i32) {
        let hw = audio_hardware();
        let engine = audio_engine();
        let old = self.active_settings().play_time().read() as u32;
        self.active_settings().play_time().write(play_time);
        UNKNOWN_8CBA68.set(old);
        self.active_settings().track_length_ms().write(hw.get_track_length_ms() as i32);
        self.active_settings().curr_track_id().write(hw.get_playing_track_id() as i32);
        if !game_paused() {
            self.check_for_mission_stats_changes();
            self.check_for_station_retune();
        } else {
            self.check_for_station_retune_during_pause();
        }
        let copy_settings = || {
            for i in 0..15isize {
                wr::<u32>(self.into(), 0xC4 + i * 4, rd::<u32>(self.into(), 0x88 + i * 4));
            }
        };
        if self.initialised().read() && (self.mode().read() as u32) == 7 {
            if self.requested_settings().station_id().read() == 13 {
                copy_settings();
                let s = GPtr::from_addr(player_vehicle_audio_settings_for_radio() as usize);
                if !s.is_null() {
                    let t = rd::<u8>(s, 0x1B);
                    if t == 0 || t == 3 || t == 2 {
                        self.display_station_name().write(true);
                    }
                }
                self.initialised().write(false);
            } else if engine.is_ambience_track_active() == 0 {
                copy_settings();
                self.mode().write(0);
                if AeRadioTrackManager::is_vehicle_radio_active() != 0 {
                    self.display_station_name().write(true);
                }
                self.initialised().write(false);
            }
        }
        let one = 0x3F80_0000;
        match self.mode().read() as u32 {
            0 => {
                if self.active_settings().play_time().read() < 0 {
                    self.active_settings().play_time().write(0);
                }
                let bass = if self.bass_enhance().read() {
                    u32::from(self.active_settings().bass_setting().read())
                } else {
                    0
                };
                hw.set_bass_setting(bass, self.active_settings().bass_gain().read());
                let user_next = u32::from(self.active_settings().track_types().at(1).read() == 7);
                let user = u32::from(self.active_settings().track_types().at(0).read() == 7);
                let flags = u32::from(self.active_settings().track_flags().read() as u8);
                hw.play_track(self.active_settings().track_queue().at(0).read() as u32, self.active_settings().track_queue().at(1).read() as u32, self.active_settings().play_time().read() as u32, flags, user, user_next);
                self.mode().write(1);
            }
            1 => {
                let e0 = self.active_settings().play_time().read();
                if e0 == -2 {
                    engine_report_frontend_audio_event(engine.into(), 0x23, f32::from_bits(0), f32::from_bits(one));
                    self.start_track_playback();
                    let idx = isize::from(self.active_settings().station_id().read() as i8);
                    self.play_begin_time().write(TIME_MS.get());
                    wr::<u32>(self.into(), idx * 0x2C + 0x10C, TIME_MS_PAUSE_MODE.get());
                    self.mode().write(2);
                } else if e0 == -8 {
                    let d8 = self.active_settings().curr_track_id().read() as u32;
                    let c8 = self.active_settings().track_queue().at(1).read() as u32;
                    if d8 == c8 || (d8 == self.active_settings().track_queue().at(0).read() as u32 && c8 == 0xFFFF_FFFF) {
                        let a = self.choose_advert_index(12);
                        self.active_settings().track_queue().at(0).write(a as i32);
                        self.active_settings().track_types().at(0).write(1);
                        let u = user_radio_track_manager().select_user_track_index();
                        self.active_settings().track_queue().at(1).write(u as i32);
                        self.active_settings().track_types().at(1).write(7);
                        self.active_settings().track_indices().at(1).write(rd::<u8>(self.into(), 0xC8) as i8);
                        self.mode().write(0);
                    }
                }
            }
            2 => {
                if self.active_settings().station_id().read() == 12 && self.active_settings().play_time().read() == -6 {
                    let c8 = self.active_settings().track_queue().at(1).read() as u32;
                    if hw.get_active_track_id() == self.active_settings().track_queue().at(0).read() as u32 && c8 != 0xFFFF_FFFF {
                        let cl = self.active_settings().track_indices().at(1).read() as u8;
                        self.active_settings().track_queue().at(0).write(c8 as i32);
                        let al = self.active_settings().track_types().at(1).read();
                        self.active_settings().track_indices().at(0).write(cl as i8);
                        self.active_settings().track_types().at(0).write(al);
                    } else {
                        let u = user_radio_track_manager().select_user_track_index();
                        self.active_settings().track_queue().at(0).write(u as i32);
                        self.active_settings().track_types().at(0).write(7);
                        self.active_settings().track_indices().at(0).write(rd::<u8>(self.into(), 0xC4) as i8);
                    }
                    let u = user_radio_track_manager().select_user_track_index();
                    self.active_settings().track_queue().at(1).write(u as i32);
                    self.active_settings().track_types().at(1).write(7);
                    self.active_settings().track_indices().at(1).write(rd::<u8>(self.into(), 0xC8) as i8);
                    self.mode().write(0);
                }
                let st = || u32::from(self.active_settings().station_id().read());
                let add_by_type = |ty: u8, id: u32, music: u8| match ty {
                    3 | 4 | 5 | 7 => self.add_music_track_index_to_history(st(), u32::from(music)),
                    0 => self.add_ident_index_to_history(st(), id),
                    1 => self.add_advert_index_to_history(st(), id),
                    2 => self.add_dj_banter_index_to_history(st(), id),
                    _ => {}
                };
                let c4 = self.active_settings().track_queue().at(0).read() as u32;
                let d8 = self.active_settings().curr_track_id().read() as u32;
                if c4 == d8 {
                    add_by_type(self.active_settings().track_types().at(0).read(), c4, self.active_settings().track_indices().at(0).read() as u8);
                    self.active_settings().curr_track_type().write(self.active_settings().track_types().at(0).read());
                    self.active_settings().curr_track_idx().write((self.active_settings().track_indices().at(0).read() as u8) as i8);
                } else if (self.active_settings().prev_track_id().read() as u32) == d8 {
                    add_by_type(self.active_settings().prev_track_type().read(), d8, self.active_settings().prev_track_idx().read() as u8);
                    self.active_settings().curr_track_type().write(self.active_settings().prev_track_type().read());
                    self.active_settings().curr_track_idx().write((self.active_settings().prev_track_idx().read() as u8) as i8);
                }
                if self.active_settings().station_id().read() == 12
                    && (self.active_settings().track_types().at(0).read() == 7 || user_radio_track_manager().get_user_track_play_mode() == 0)
                    && pad_query_4e7f20(pad_get_pad(0)) != 0
                {
                    self.stop_radio(VehicleAudioSettings::from(GPtr::<u8>::from_addr(0)), 1);
                    while !(self.mode().read() as u32 == 7
                        && !self.initialised().read()
                        && (self.stations_listed().read() as u32) == 0
                        && (self.stations_list_down().read() as u32) == 0)
                    {
                        let t = hw.get_track_play_time();
                        self.service(t);
                        hw_service(hw.ptr().addr() as u32);
                        sa_core::orig::busy_wait();
                    }
                    let gain = self.active_settings().bass_gain().read().to_bits();
                    let bass = u32::from(self.active_settings().bass_setting().read());
                    self.start_radio_manual_port(st(), bass, gain, 1);
                }
                self.check_for_pause();
                self.update_radio_volumes();
                self.check_for_track_concatenation();
                engine_report_frontend_audio_event(engine.into(), 0x23, f32::from_bits(0), f32::from_bits(one));
            }
            3 | 5 => {
                hw.stop_track();
                self.mode().write(6);
            }
            4 => self.mode().write(5),
            6 => match self.active_settings().play_time().read() {
                -6 | -8 => self.mode().write(7),
                -7 | -2 => hw.stop_track(),
                _ => {}
            },
            _ => {}
        }
    }
}

#[hook]
impl AeScriptAudioEntity {
    /// For a slot < 4 with a bank (+0xA8) and sound (+0xAC) that report loaded (status 1): a stack
    /// `CAESound` (entity pointer +8 pre-cleared) is initialised in bank slot `slot + 26` with the slot's
    /// sound, at the attached entity's position, else at the record's position (+0x90) or frontend-relative
    /// (0, 1, 0) when that is unset (-1000) or (0, 0, 0) (`FUN_004dc670`); volume -100 for event 0xFFFF,
    /// else the int8 at `[0xBD00F8] + event` (slots 0..1: frontend flags 0x100 / 0x200 / 0x800 set, and a
    /// volume equal to `[0x85F3C4]` becomes 6.0); max distance 2.0, speed 1.0; flags word +0x56 = 0xE,
    /// `SetFlags(1, relative)`, the three frontend flags; `RequestNewSound` stored at the record's +0xA0;
    /// then `~CAESound`. The sound's bytes not written by `Initialise` are zero here and stack leftovers in
    /// the original (copied by `RequestNewSound`).
    #[hook(addr = 0x4EC270, conv = thiscall, name = "CAEScriptAudioEntity::PlayLoadedMissionAudio", expect = "6A FF 68 B8 C0 83 00", peek = 0x80)]
    pub fn play_loaded_mission_audio(self, slot: u32) {
        // the original's `CAESound` local (entry ESP - 0x80) is uninitialised: its stack residue (`peek`)
        let mut buf = crate::port3_lead::stack_local::<0x1D>(0x4EC270, -0x80);
        let sound = AeSound::from(GPtr::from_raw(buf.as_mut_ptr().cast::<u8>()));
        sound.physical_entity().clear();
        let sl = slot as u8;
        let play = sl < 4 && {
            let rec = self.ptr().byte_add(isize::from(sl) * 32);
            rd::<i32>(rec, 0xA8) >= 0
                && rd::<i32>(rec, 0xAC) >= 0
                && self.get_mission_audio_loading_status(sl) == 1
        };
        if play {
            let rec = self.ptr().byte_add(isize::from(sl) * 32);
            let ev = rd::<u32>(rec, 0xA4);
            let mut frontend = 0u32;
            let vol = if ev == 0xFFFF {
                0xC2C8_0000
            } else {
                let v = crate::common::xi(i32::from(rd::<i8>(
                    g::<u8>(AUDIO_EVENT_VOLUMES.get() as usize),
                    ev as isize,
                )))
                .to_f32();
                if sl < 2 {
                    frontend = 1;
                    if x(v).fcom(x(MINUS_ONE_HUNDRED_TWENTY_EIGHT.get())).test_parity(0x44) {
                        v.to_bits()
                    } else {
                        0x40C0_0000
                    }
                } else {
                    v.to_bits()
                }
            };
            let mut relative = 0u32;
            let (px, py, pz);
            let ent = rd::<u32>(rec, 0x9C);
            if ent != 0 {
                let e = g::<u8>(ent as usize);
                let m = rd::<u32>(e, 0x14);
                let p = Vector::from(if m != 0 {
                    g::<u8>(m as usize + 0x30)
                } else {
                    e.byte_add(4)
                });
                (px, py, pz) = (p.x().read().to_bits(), p.y().read().to_bits(), p.z().read().to_bits());
            } else {
                let pos = Vector::from(rec.byte_add(0x90));
                let mut v = [0u32; 3];
                let vp = GPtr::from_raw(v.as_mut_ptr().cast::<u8>());
                let mut is = |vals: [u32; 3]| {
                    v = vals;
                    vector_equal_call(pos.into(), vp) as u8 != 0
                };
                if is([0xC47A_0000; 3]) || is([0; 3]) {
                    (px, py, pz) = (0, 0x3F80_0000, 0);
                    relative = 1;
                } else {
                    (px, py, pz) = (pos.x().read().to_bits(), pos.y().read().to_bits(), pos.z().read().to_bits());
                }
            }
            let sfx = u32::from(rd::<u16>(rec, 0xAC));
            sound_initialise(
                sound.into(),
                u32::from(sl) + 0x1A,
                sfx,
                self.ptr().addr() as u32,
                px,
                py,
                pz,
                vol,
                0x4000_0000,
                0x3F80_0000,
                0x3F80_0000,
                0,
                0,
                0,
                0,
            );
            sound.flags().write(AeSoundFlags::from_bits_retain(0xE));
            sound_set_flags(sound.into(), 1, relative);
            sound_set_flags(sound.into(), 0x100, frontend);
            sound_set_flags(sound.into(), 0x200, frontend);
            sound_set_flags(sound.into(), 0x800, frontend);
            let got = sm_request_new_sound(GPtr::<u8>::addr(GPtr::from(sound_manager())) as u32, sound.ptr().addr() as u32);
            wr::<u32>(rec, 0xA0, got);
        }
        sound_dtor(sound.into());
    }
}

/// `CAEAudioHardware::GetNumAvailableChannels()` (0x4D8810): the word +0x8C (AX only; the upper half of
/// EAX is the caller's).
/// AX-only result (the upper EAX is the caller's leftover on some paths): hooked by PORT-AUDIO-3 through an
/// `sa_core::abi::Ax` wrapper in `port3_lead.rs`.
pub fn hw_get_num_available_channels(this: GPtr<u8>) -> u16 {
    rd::<u16>(this, 0x8C)
}

/// Appends a load request at the queue tail (+0x668, 50 records of 0x20 bytes from +0x24): bank (+0x3C),
/// slot (+0x3E), sound (+0x40), slot buffer (+0x24 = `*this + slot * 0x12D4`), the bank lookup's pak byte
/// (+0x42), offset (+0x28) and, for whole banks, size (+0x2C), status 1 (+0x38); the tail index is re-read
/// before every store as the bytes do; then count +0x666 += 1 and tail = (tail + 1) % 50.
fn mp3_queue_request(this: GPtr<u8>, bank: u32, slot: u32, sound: u16, lookup: u32, with_size: bool) {
    let audio_engine = AudioEngine::from(this);
    let q = || isize::from(audio_engine.collision_ae().collision_sound_id_history().at(152).read()) * 32;
    let lk = g::<u8>(lookup as usize);
    wr::<u16>(this, q() + 0x3C, bank as u16);
    wr::<u16>(this, q() + 0x3E, slot as u16);
    wr::<u16>(this, q() + 0x40, sound);
    let buf = rd::<u32>(this, 0).wrapping_add(i32::from(slot as i16).wrapping_mul(0x12D4) as u32);
    wr::<u32>(this, q() + 0x24, buf);
    wr::<u8>(this, q() + 0x42, rd::<u8>(lk, 0));
    wr::<u32>(this, q() + 0x28, rd::<u32>(lk, 4));
    if with_size {
        wr::<u32>(this, q() + 0x2C, rd::<u32>(lk, 8));
    }
    wr::<u32>(this, q() + 0x38, 1);
    let tail = i32::from(audio_engine.collision_ae().collision_sound_id_history().at(152).read());
    audio_engine.collision_ae().collision_sound_id_history().at(151).write(((audio_engine.collision_ae().collision_sound_id_history().at(151).read() as u16).wrapping_add(1)) as i16);
    audio_engine.collision_ae().collision_sound_id_history().at(152).write((((tail + 1) % 50) as u16) as i16);
}

#[hook]
impl AeMp3BankLoader {
    /// When initialised, the bank (zero-extended) is within the bank count (+0xE, int16), the slot within
    /// 0..=slot count (+0xC), the bank is not already in the slot and no queued request (+0x3C bank
    /// sign-extended, +0x3E slot) matches: queues a whole-bank request (sound -1, with size).
    #[hook(addr = 0x4E0670, conv = thiscall, name = "CAEMP3BankLoader::LoadSoundBank", expect = "56 8B F1 8A 46 14")]
    pub fn load_sound_bank(self, bank: u32, slot: u32) {
        if !self.is_initialised().read() {
            return;
        }
        let b = i32::from(bank as u16);
        if b > i32::from(self.bank_lkup_cnt().read() as i16) {
            return;
        }
        let s = slot as i16;
        if s < 0 || s > (self.bank_slot_cnt().read() as i16) {
            return;
        }
        if self.is_sound_bank_loaded(bank, slot) != 0 {
            return;
        }
        for i in 0..50isize {
            if i32::from(rd::<i16>(self.into(), 0x3C + i * 32)) == b && rd::<i16>(self.into(), 0x3E + i * 32) == s {
                return;
            }
        }
        let lookup = AeBankLoader::from(self.ptr()).get_bank_lookup(bank);
        mp3_queue_request(self.into(), bank, slot, 0xFFFF, lookup, true);
    }

    /// As `LoadSoundBank` for a single sound (< 400, unsigned): skipped when already loaded or queued
    /// (request sound and bank sign-extended against the zero-extended arguments, slot words equal); the
    /// request carries the sound and no size. The duplicate scan reuses the original's first argument slot
    /// (not modelled).
    #[hook(addr = 0x4E07A0, conv = thiscall, name = "CAEMP3BankLoader::LoadSound", expect = "56 8B F1 8A 46 14")]
    pub fn load_sound(self, bank: u32, sound: u32, slot: u32) {
        if !self.is_initialised().read() {
            return;
        }
        if sound as u16 >= 0x190 {
            return;
        }
        let b = i32::from(bank as u16);
        if b > i32::from(self.bank_lkup_cnt().read() as i16) {
            return;
        }
        let s = slot as i16;
        if s < 0 || s > (self.bank_slot_cnt().read() as i16) {
            return;
        }
        if self.is_sound_loaded(bank, sound, slot) != 0 {
            return;
        }
        let snd = i32::from(sound as u16);
        for i in 0..50isize {
            let r = 0x3C + i * 32;
            if i32::from(rd::<i16>(self.into(), r + 4)) == snd
                && i32::from(rd::<i16>(self.into(), r)) == b
                && rd::<i16>(self.into(), r + 2) == s
            {
                return;
            }
        }
        let lookup = AeBankLoader::from(self.ptr()).get_bank_lookup(bank);
        mp3_queue_request(self.into(), bank, slot, sound as u16, lookup, false);
    }

    /// Null unless initialised, the slot holds a bank (+0x10 != -1) and the sound is loaded (below the
    /// sound count +0x12, or equal to the single loaded sound `this[+0x66C + 2 * slot]` when the count is
    /// -1). The size is the next entry's offset (index `(sound + 1) % 400`) minus this one's (+0x14 of the
    /// 12-byte entry), or for the last sound (and for a sound >= 400 not below count - 1) the bank size
    /// from the lookup (`[this+4] + 12 * bank + 8`) minus the offset; the sample rate is the entry's word
    /// +0x1C; the result is the entry offset + the slot's buffer (+0) + the loader's base (+0x1C).
    #[hook(addr = 0x4E0280, conv = thiscall, name = "CAEMP3BankLoader::GetSoundBuffer", expect = "8A 41 14 84 C0")]
    pub fn get_sound_buffer(self, sound: u32, slot: u32, size: GPtr<u32>, rate: GPtr<u16>) -> u32 {
        if !self.is_initialised().read() {
            return 0;
        }
        let base = self.bank_slots().get();
        let rec_off = i32::from(slot as i16).wrapping_mul(0x12D4) as isize;
        let rec = base.ptr().byte_add(rec_off);
        if rd::<u16>(rec, 0x10) == 0xFFFF {
            return 0;
        }
        let count = rd::<i16>(rec, 0x12);
        let s = sound as u16;
        let si = i32::from(s);
        if count != -1 {
            if i32::from(count) <= si {
                return 0;
            }
        } else if i32::from(rd::<i16>(self.into(), 0x66C + isize::from(slot as i16) * 2)) != si {
            return 0;
        }
        let entry = rec_off + si as isize * 12;
        let use_next = if s < 0x190 && count == -1 {
            true
        } else {
            si < i32::from(count) - 1
        };
        if use_next {
            let next = (si + 1) % 400;
            let v =
                rd::<u32>(base.into(), rec_off + next as isize * 12 + 0x14).wrapping_sub(rd::<u32>(base.into(), entry + 0x14));
            size.write(v);
        } else {
            let bank = i32::from(rd::<i16>(rec, 0x10));
            let lookups = self.bank_lkups().read();
            let v = rd::<u32>(lookups, (bank * 12 + 8) as isize).wrapping_sub(rd::<u32>(base.into(), entry + 0x14));
            size.write(v);
        }
        let base2 = self.bank_slots().get();
        rate.write(rd::<u16>(base2.into(), entry + 0x1C));
        let base3 = self.bank_slots().get();
        rd::<u32>(base3.into(), entry + 0x14)
            .wrapping_add(rd::<u32>(base3.into(), rec_off))
            .wrapping_add(self.buffer().bits().read())
    }
}

use crate::bindings::convert_from_bytes_to_ms_call as util_convert_from_bytes_to_ms;

#[hook]
impl AeMp3BankLoader {
    /// For the 300 virtual channels (bank slot words at `settings`, sound ids 600 bytes further): -1 / -1
    /// for an empty channel, an empty slot (+0x10 == -1) or a sound outside a counted bank (sound >= count
    /// +0x12 with count >= 0); else the length in ms (`ConvertFromBytesToMS(next offset - offset, rate,
    /// 1)`, the bank size from the lookup for the last sound `count - 1`) and the loop time (-1 for loop
    /// offset +0x18 == -1, else `ConvertFromBytesToMS(2 * loop, rate, 1)`) as words. The second entry read
    /// re-reads the channel's slot and sound.
    #[hook(addr = 0x4E0450, conv = thiscall, name = "CAEMP3BankLoader::UpdateVirtualChannels", expect = "8B 44 24 08 53")]
    pub fn update_virtual_channels(self, settings: GPtr<u8>, lengths: GPtr<u8>, loops: GPtr<u8>) {
        for i in 0..300isize {
            let a = rd::<i16>(settings, i * 2);
            let b = rd::<i16>(settings, 0x258 + i * 2);
            let mut out = None;
            if a >= 0 && b >= 0 {
                let base = self.bank_slots().get();
                let rec_off = i32::from(a).wrapping_mul(0x12D4) as isize;
                let bank = rd::<u16>(base.into(), rec_off + 0x10);
                let count = rd::<i16>(base.into(), rec_off + 0x12);
                if bank != 0xFFFF && (b < count || count < 0) {
                    let entry = base.ptr().byte_add(rec_off + isize::from(b) * 12);
                    let end = if i32::from(b) == i32::from(count) - 1 {
                        let lookups = self.bank_lkups().read();
                        rd::<u32>(lookups, isize::from(bank as i16) * 12 + 8)
                    } else {
                        rd::<u32>(entry, 0x20)
                    };
                    let bytes = end.wrapping_sub(rd::<u32>(entry, 0x14));
                    let len = util_convert_from_bytes_to_ms(bytes, u32::from(rd::<u16>(entry, 0x1C)), 1);
                    let b2 = isize::from(rd::<i16>(settings, 0x258 + i * 2));
                    let a2 = i32::from(rd::<i16>(settings, i * 2));
                    let base2 = self.bank_slots().get();
                    let entry2 = base2.ptr().byte_add(a2.wrapping_mul(0x12D4) as isize + b2 * 12);
                    let lp = rd::<u32>(entry2, 0x18);
                    let loop_ms = if lp == 0xFFFF_FFFF {
                        0xFFFF_FFFF
                    } else {
                        util_convert_from_bytes_to_ms(lp.wrapping_add(lp), u32::from(rd::<u16>(entry2, 0x1C)), 1)
                    };
                    out = Some((len as u16, loop_ms as u16));
                }
            }
            let (l, p) = out.unwrap_or((0xFFFF, 0xFFFF));
            wr::<u16>(lengths, i * 2, l);
            wr::<u16>(loops, i * 2, p);
        }
    }
}

#[hook]
impl AeBankLoader {
    /// Running offsets of the bank slots: slot i (0x12D4 bytes each at `*this`) gets the sum of the sizes
    /// (+4) of the slots before it at +0; the slot count (+0xC, int16) and `*this` are re-read every
    /// iteration.
    #[hook(addr = 0x4DFBA0, conv = thiscall, name = "CAEBankLoader::CalculateBankSlotsInfosOffsets", expect = "56 57 33 FF 33 F6")]
    pub fn calculate_bank_slots_infos_offsets(self) {
        let mut off: u32 = 0;
        let mut i: i32 = 0;
        while i < i32::from(self.bank_slot_cnt().read() as i16) {
            let rec = (i * 0x12D4) as isize;
            wr::<u32>(self.bank_slots().get().into(), rec, off);
            off = off.wrapping_add(rd::<u32>(self.bank_slots().get().into(), rec + 4));
            i += 1;
        }
    }
}

/// `FUN_004dfb60` (0x4DFB60, `CAEMP3BankLoader` request-queue reset): the 50 requests get bank / slot /
/// sound words -1 and their +0 / +0x14 dwords 0 (records at +0x24); then +0x664, +0x666, +0x668 = 0.
/// Not hooked: its only caller (`CAEMP3BankLoader::Initialise`, 0x4E08F0) calls `LoadBankSlotFile` next
/// without reloading ECX, relying on this function leaving ECX = `this`.
pub fn mp3_reset_requests(this: GPtr<u8>) {
    let audio_engine = AudioEngine::from(this);
    for i in 0..50isize {
        let r = 0x3E + i * 32;
        wr::<u16>(this, r - 2, 0xFFFF);
        wr::<u16>(this, r, 0xFFFF);
        wr::<u16>(this, r + 2, 0xFFFF);
        wr::<u32>(this, r - 0x1A, 0);
        wr::<u32>(this, r - 6, 0);
    }
    audio_engine.collision_ae().collision_sound_id_history().at(150).write(0);
    audio_engine.collision_ae().collision_sound_id_history().at(151).write(0);
    audio_engine.collision_ae().collision_sound_id_history().at(152).write(0);
}

#[hook]
impl AeSoundManager {
    /// Every sound in use (word +0x50 of the 0x74-byte records from +0xC) with this event (+4,
    /// sign-extended), entity (-4) and physical (+0) has flag 4 of byte +0x4E cleared, the stop request
    /// +0x60 = 1 and its entity cleared; a physical is released (`CleanUpOldReference`) and cleared.
    #[hook(addr = 0x4EFBF0, conv = thiscall, name = "CAESoundManager::CancelSoundsOfThisEventPlayingForThisEntityAndPhysical", expect = "51 56 8D 71 0C")]
    pub fn cancel_sounds_of_this_event_playing_for_this_entity_and_physical(self, event: u32, entity: u32, physical: u32) {
        let ev = i32::from(event as i16) as u32;
        let mut s = self.virtually_playing_sound_list().at(0).physical_entity().ptr();
        for _ in 0..300 {
            if rd::<u16>(s, 0x50) != 0
                && rd::<u32>(s, 4) == ev
                && rd::<u32>(s, -4) == entity
                && rd::<u32>(s, 0) == physical
            {
                let p = rd::<GPtr<u8>>(s, 0);
                wr::<u8>(s, 0x4E, rd::<u8>(s, 0x4E) & 0xFB);
                wr::<u16>(s, 0x60, 1);
                wr::<u32>(s, -4, 0);
                if !p.is_null() {
                    entity_clean_up_old_reference(p.into(), s.cast::<u8>());
                    wr::<u32>(s, 0, 0);
                }
            }
            s = s.byte_add(0x74);
        }
    }
}

use sa_core::bindings::crt_free_8214bd as crt_free;
orig! {
    /// `CAEMP3TrackLoader::Deconstructor` (0x4E0940)
    fn track_loader_dtor(this: GPtr<u8>) = thiscall 0x4E0940 => unported;
    impl AeGlobalWeaponAudioEntity {
        pub fn destructor(self) = thiscall 0x506C50 => unported;
    }
}

/// `FUN_00506dc0` (0x506DC0): the scalar deleting destructor of `CAEGlobalWeaponAudioEntity`: destructor
/// 0x506C50, `operator delete(this)` when bit 0 of the flags is set; returns `this`.
#[hook(addr = 0x506DC0, conv = thiscall, name = "FUN_00506dc0", expect = "56 8B F1 E8 88 FE FF FF")]
pub fn global_weapon_deleting_dtor(this: GPtr<u8>, flags: u32) -> u32 {
    AeGlobalWeaponAudioEntity::from(this).destructor();
    if flags as u8 & 1 != 0 {
        crt_free(this);
    }
    this.addr() as u32
}

/// `FUN_004d8670` (0x4D8670): the scalar deleting destructor of `CAEMP3BankLoader` (destructor 0x4DFB20).
#[hook(addr = 0x4D8670, conv = thiscall, name = "FUN_004d8670", expect = "56 8B F1 E8 A8 74 00 00")]
pub fn bank_loader_deleting_dtor(this: GPtr<u8>, flags: u32) -> u32 {
    AeBankLoader::from(this).deconstructor();
    if flags as u8 & 1 != 0 {
        crt_free(this);
    }
    this.addr() as u32
}

/// `FUN_004d8690` (0x4D8690): the scalar deleting destructor of `CAEMP3TrackLoader` (destructor 0x4E0940).
#[hook(addr = 0x4D8690, conv = thiscall, name = "FUN_004d8690", expect = "56 8B F1 E8 A8 82 00 00")]
pub fn track_loader_deleting_dtor(this: GPtr<u8>, flags: u32) -> u32 {
    track_loader_dtor(this);
    if flags as u8 & 1 != 0 {
        crt_free(this);
    }
    this.addr() as u32
}

#[hook]
impl AeAudioHardware {
    /// For 1 <= `num` <= the free channel count (+0x8C): the first channel slot (words at +0x90, walked by
    /// their sizes below 64) with size 0 gets `num`, the free count drops by `num` and the slot's first
    /// channel index is returned; else -1. AX only (the upper half of EAX is the caller's or the walk
    /// index's).
    #[hook(addr = 0x5B9340, conv = thiscall, name = "CAEAudioHardware::AllocateChannels", expect = "56 66 8B 74 24 08")]
    pub fn allocate_channels(self, num: u32) -> u16 {
        let n = num as u16;
        if n > self.num_available_channels().read() || n < 1 {
            return 0xFFFF;
        }
        let mut i: i32 = 0;
        loop {
            let size = i32::from(rd::<u16>(self.into(), 0x90 + i as isize * 2));
            if size <= 0 {
                wr::<u16>(self.into(), 0x90 + i as isize * 2, n);
                self.num_available_channels().write(self.num_available_channels().read().wrapping_sub(n));
                return i as u16;
            }
            i += size;
            if i >= 0x40 {
                return 0xFFFF;
            }
        }
    }
}

use sa_core::bindings::eh_vector_dtor;

#[hook]
impl AeSoundManager {
    /// Destroys the virtual-channel array (+0x87F4: `eh vector destructor iterator(arr, 2, count at arr -
    /// 4, 0x4EF070)`, then frees the block at arr - 4), frees +0x87F8 and +0x87FC and clears the three
    /// pointers.
    #[hook(addr = 0x4EFAA0, conv = thiscall, name = "CAESoundManager::Terminate", expect = "56 8B F1 8B 86 F4 87 00 00")]
    pub fn terminate(self) {
        let arr = self.physically_playing_sound_list().bits().read();
        if arr != 0 {
            let block = arr.wrapping_sub(4);
            let count = g::<u32>(block as usize).read();
            eh_vector_dtor(GPtr::from_addr(arr as usize), 2, count, 0x4EF070);
            crt_free(GPtr::from_addr(block as usize));
        }
        crt_free(self.channel_position().read());
        crt_free(self.prioritised_sound_list().read());
        self.physically_playing_sound_list().clear();
        self.channel_position().clear();
        self.prioritised_sound_list().clear();
    }
}

orig! {
    /// `CAEStreamThread::CAEStreamThread()` (0x4F11D0)
    fn stream_thread_ctor(this: GPtr<u8>) = thiscall 0x4F11D0 => unported;
}

#[hook]
impl AeAudioHardware {
    /// Constructs the stream thread (+0xE14), then for the 64 channels: slot size word +0x90 = 0, volume
    /// +0x110 = -1000.0, flags word +6 = 0 (per channel, in this order); for the 300 virtual channels:
    /// words +0x430 and +0x688 = -1; the six scaling factors +0x410..+0x424 = 1.0; free channel count +0x8C
    /// = 0, +0xDA8 / +1 / +0 = 0, +5 = 0xFF, +0x88 = -10000. Returns `this` (EDX = -1 is not modelled; the
    /// static initialiser ignores it).
    #[hook(addr = 0x4D83E0, conv = thiscall, name = "CAEAudioHardware::Constructor", expect = "53 56 8B F1 8D 8E 14 0E 00 00")]
    pub fn constructor(self) -> u32 {
        stream_thread_ctor(self.stream_thread().into());
        for i in 0..64isize {
            wr::<u16>(self.into(), 0x90 + i * 2, 0);
            wr::<u32>(self.into(), 0x110 + i * 4, 0xC47A_0000);
            wr::<u16>(self.into(), 6 + i * 2, 0);
        }
        for i in 0..300isize {
            wr::<u16>(self.into(), 0x430 + i * 2, 0xFFFF);
            wr::<u16>(self.into(), 0x688 + i * 2, 0xFFFF);
        }
        for off in [0x410, 0x414, 0x418, 0x41C, 0x420, 0x424] {
            wr::<u32>(self.into(), off, 0x3F80_0000);
        }
        self.num_available_channels().write(0);
        wr::<u8>(self.into(), 0xDA8, 0);
        self.disable_effects_loading().write(false);
        self.initialised().write(false);
        self.reverb_environment().write(0xFF);
        self.reverb_depth().write(-10000);
        self.ptr().addr() as u32
    }
}

/// `FUN_004defe0` (0x4DEFE0, a `CAEFrontendAudioEntity` helper choosing a random ambient pick): with
/// `GetRandomNumberInRange(0, 1)` (0x4D9C10): 0 -> `*a = rand(4, 14)`, `*b = 30`, `*c = rand(90, 350)`;
/// 1 -> `*a = rand(2, 4)`, `*b = 22`, `*c = rand(500, 1200)` (`this` unused). Returns the original's EAX
/// (the last draw, or the first draw - 1 when it is neither 0 nor 1).
#[hook(addr = 0x4DEFE0, conv = thiscall, name = "FUN_004defe0", expect = "6A 01 6A 00 E8 27 AC FF FF")]
pub fn frontend_random_pick(_this: GPtr<u8>, a: GPtr<u32>, b: GPtr<u32>, c: GPtr<u32>) -> u32 {
    let r = crate::common::ae_random_int(0, 1);
    match r {
        0 => {
            a.write(crate::common::ae_random_int(4, 14) as u32);
            b.write(0x1E);
            let v = crate::common::ae_random_int(90, 350) as u32;
            c.write(v);
            v
        }
        1 => {
            a.write(crate::common::ae_random_int(2, 4) as u32);
            b.write(0x16);
            let v = crate::common::ae_random_int(500, 1200) as u32;
            c.write(v);
            v
        }
        _ => r.wrapping_sub(1) as u32,
    }
}


#[hook]
impl AudioEngine {
    /// The inline-constructed frontend entity (+0xB4: vtable 0x862E54, +0xC4 = 0, its sounds' entity
    /// pointers +0x160 / +0x208 = 0, words +0x1D8 / +0x280 = 0, vtables 0x85F438 at +0x150 / +0x1F8, +0x1F0
    /// / +0x1F4 / +0x298 / +0x29C = 0), the script entity (+0x2A0, its constructor), the collision entity
    /// (+0x4BC: vtable 0x862E64, +0x4CC = 0), the pedless speech entity (+0x1E38, its constructor) and
    /// +0x1F60 / +0x1FCC / +0x1FD0 / +0x1FD4 = 0, +0x1F50 = vtable 0x85998C, in the bytes' order. The
    /// original's SEH frame (unwind state) is not modelled. Returns `this`.
    #[hook(addr = 0x507670, conv = thiscall, name = "CAudioEngine::Constructor", expect = "6A FF 68 5A C6 83 00")]
    pub fn constructor(self) -> u32 {
        self.frontend_ae().temp_sound().physical_entity().clear();
        self.frontend_ae().vtable().write(0x862E54);
        self.frontend_ae().obj_retune().temp_sound().physical_entity().clear();
        self.frontend_ae().obj_retune().is_in_use().write(0);
        self.frontend_ae().obj_retune().sounds().at(0).write(None);
        self.frontend_ae().obj_retune().sounds().at(1).write(None);
        self.frontend_ae().obj_retune().vtable().write(0x85F438);
        self.frontend_ae().obj_retune_paused().temp_sound().physical_entity().clear();
        self.frontend_ae().obj_retune_paused().vtable().write(0x85F438);
        self.frontend_ae().obj_retune_paused().is_in_use().write(0);
        self.frontend_ae().obj_retune_paused().sounds().at(0).write(None);
        self.frontend_ae().obj_retune_paused().sounds().at(1).write(None);
        self.script_ae().constructor();
        self.collision_ae().temp_sound().physical_entity().clear();
        self.collision_ae().vtable().write(0x862E64);
        self.pedless_speech_ae().constructor();
        self.door_ae().temp_sound().physical_entity().clear();
        self.door_ae().time().write(0);
        self.door_ae().moving_door_time().write(0);
        self.door_ae().field84().write(0);
        self.door_ae().vtable().write(0x85998C);
        self.ptr().addr() as u32
    }
}

use sa_core::bindings::audio_engine_service as engine_service;
use sa_core::bindings::crt_new as crt_operator_new;
use sa_world::bindings::weapon_audio_initialise as weapon_initialise;
use crate::views::{
    AeAmbienceTrackManager, AeAudioHardware, AeBankLoader, AeCutsceneTrackManager, AeFrontendAudioEntity,
    AeGlobalWeaponAudioEntity, AeMp3BankLoader, AePedSpeechSlot, AeRadioTrackManager, AeScriptAudioEntity,
    AeSoundManager, AeUserRadioTrackManager, AeWeaponAudioEntity, AudioEngine, VehicleAudioSettings,
};
use sa_ped::views::{AeSound, AeSoundFlags};
use sa_core::views::Vector;
use sa_core::view::View;
use crate::data::{ABORT_PLAYBACK_TIME, AUDIO_EVENT_VOLUMES, ONE_TWO_HUNDREDTH_860AE0, ONE_TWO_HUNDREDTH_862DE4, ONE_TWO_HUNDREDTH_862E08, ONE_TWO_HUNDREDTH_862E20, ONE_TWO_HUNDREDTH_862E48, ONE_TWO_HUNDREDTH_868B34, ZERO_POINT_FOUR, ZERO_POINT_FIVE_SIX, ZERO_POINT_SEVEN_ONE, ZERO_POINT_EIGHT_8AE67C, ZERO_POINT_NINE_TWO_FIVE, ELEVEN, ONE_POINT_TWO_FIVE, ONE_POINT_TWO_FIVE_8CBC84, ONE_POINT_TWO_8AE680, ONE_POINT_SIX_8AE690, ONE_8AE68C, ONE_8CBC60, TWO_8AE610, TWO_8CBC88, THREE_POINT_SIX_860AE4, THREE_POINT_SIX_862E0C, THREE_POINT_SIX_862E24, THREE_POINT_SIX_862E4C, THREE_POINT_SIX_868B38, THREE_POINT_SIX_86CF0C, FIFTY_860AE8, FIFTY_862E10, FIFTY_862E28, FIFTY_862E50, FIFTY_868B3C, SIX, NINE, MINUS_ONE, MINUS_ONE_HUNDRED, MINUS_ONE_HUNDRED_8AE600, MINUS_FIFTEEN, MINUS_SEVENTEEN, MINUS_TWO, MINUS_THREE, MINUS_FIVE, MINUS_SIX_8C8158, MINUS_EIGHT_8CBF74, MINUS_NINE_8CBFC8, MENU_RADIO_MODE, MENU_USER_TRACK_INDEX, PE_VOL_BASE_3, PE_VOL_BASE_4, PLAYBACK_START_TIME, SECTION_PLAYING, SLOT_STATE, SPECIAL_DJ_BANTER_INDEX, SPECIAL_DJ_BANTER_PENDING, STATS_CITIES_PASSED, STATS_LAST_HIT_GAME_CLOCK_DAYS, STATS_LAST_HIT_GAME_CLOCK_HOURS, UNKNOWN_8C8140, UNKNOWN_8C8144, UNKNOWN_8C8148, UNKNOWN_8C814C, UNKNOWN_8C8154, UNKNOWN_8C815C, UNKNOWN_8C8B88, UNKNOWN_8C8B8C, UNKNOWN_8CBA68, UNKNOWN_B5F880, UNKNOWN_B5F884, UNKNOWN_B5F888, UNKNOWN_B5F88C, UNKNOWN_B5F890, UNKNOWN_B5F894, UNKNOWN_B5F89C, UNKNOWN_B5F8A0, UNKNOWN_B5F8A4, UNKNOWN_B5F8A8, UNKNOWN_B5F8AC, UNKNOWN_B5F8B0, UNKNOWN_B61290, UNKNOWN_B61294, UNKNOWN_B61298, UNKNOWN_B6129C, UNKNOWN_B612A0, UNKNOWN_B612A4, UNKNOWN_B612A8, UNKNOWN_B612AC, UNKNOWN_B612B0, UNKNOWN_B612B4, UNKNOWN_B612B8, UNKNOWN_B612BC, UNKNOWN_B612C0, UNKNOWN_B612C4, UNKNOWN_B612C8, UNKNOWN_B612CC, UNKNOWN_B612D0, UNKNOWN_B612D4, UNKNOWN_B612E8, UNKNOWN_B61300, UNKNOWN_B61304, UNKNOWN_B61308, UNKNOWN_B6130C, UNKNOWN_B61310, UNKNOWN_B61314, UNKNOWN_B6136C, UNKNOWN_B61370, UNKNOWN_B61374, UNKNOWN_B61378, UNKNOWN_B6137C, UNKNOWN_B61380, UNKNOWN_B6138C, UNKNOWN_B61390, UNKNOWN_B61394, UNKNOWN_B61398, UNKNOWN_B6139C, UNKNOWN_B613A0, UNKNOWN_B613A4, UNKNOWN_B613A8, UNKNOWN_B613AC, UNKNOWN_B613B4, UNKNOWN_B613B8, UNKNOWN_B613C4, UNKNOWN_B613C8, UNKNOWN_B61C1C, UNKNOWN_B61C20, UNKNOWN_B61C24, UNKNOWN_B61C28, UNKNOWN_B61C2C, UNKNOWN_B61C30, UNKNOWN_B61CE0, UNKNOWN_B61CE4, UNKNOWN_B61CE8, UNKNOWN_B61CEC, UNKNOWN_B61CF0, UNKNOWN_B61CF4, UNKNOWN_B61D54, UNKNOWN_B61D58, UNKNOWN_B61D5C, UNKNOWN_B61D60, UNKNOWN_B61D64, UNKNOWN_B61D68, UNKNOWN_B61D6C, UNKNOWN_B61D74, UNKNOWN_B62C74, UNKNOWN_B62C78, UNKNOWN_B62C7C, UNKNOWN_B62C80, UNKNOWN_B62C84, UNKNOWN_B62C88, UNKNOWN_B62C8C, UNKNOWN_B62C90, UNKNOWN_B62C94, UNKNOWN_B62C98, UNKNOWN_B62C9C, UNKNOWN_B62CA0, UNKNOWN_B62CA8, UNKNOWN_B6B96C, UNKNOWN_B6B9D4, UNKNOWN_B6BA00, UNKNOWN_B6BA08, UNKNOWN_B6BA0C, UNKNOWN_B6BA10, UNKNOWN_B6BA14, UNKNOWN_B6BA18, UNKNOWN_B6BA1C, UNKNOWN_B6BA30, UNKNOWN_B6BA34, UNKNOWN_B6BA48, UNKNOWN_B6BA4C, UNKNOWN_B6BA60, UNKNOWN_B6BA7C, UNKNOWN_B6BA8C, UNKNOWN_B6BA98, UNKNOWN_B6BADC, UNKNOWN_B6BAE0, UNKNOWN_B6BAE4, UNKNOWN_B6BAE8, UNKNOWN_B6BAEC, UNKNOWN_B6BAF0, UNKNOWN_B6BAF4, UNKNOWN_B6BB00, UNKNOWN_B6BB04, UNKNOWN_B6BB08, UNKNOWN_B6BB0C, UNKNOWN_B6BB10, UNKNOWN_B6BB14, UNKNOWN_B6BC78, UNKNOWN_B6BC7C, UNKNOWN_B6BC80, UNKNOWN_B6BC84, UNKNOWN_B6BC88, UNKNOWN_B6BC8C, UNKNOWN_BD00E0, UNKNOWN_BD00E4, UNKNOWN_BD00E8, UNKNOWN_BD00EC, UNKNOWN_BD00F0, UNKNOWN_BD00F4, UNKNOWN_C0B1D8, USER_TRACKS_WORD};
use sa_core::rdata::{ONE_OVER_350, ONE_OVER_200_85EEC0, ONE_OVER_200_85F060, ONE_OVER_200_85F084, ONE_OVER_200_85F090, ONE_OVER_200_85F0B0, ONE_OVER_200_85F0F4, ONE_OVER_200_85F108, ONE_OVER_200_85F178, ONE_OVER_200_85F1CC, ONE_OVER_200_85F258, ONE_OVER_200_85F350, ONE_OVER_200_85F364, ONE_OVER_200_85F36C, ONE_OVER_200_85F39C, ONE_OVER_200_85F3B8, ONE_OVER_200_85F3C8, ONE_OVER_200_85F43C, THREE_AND_THREE_FIFTHS_85EEC4, THREE_AND_THREE_FIFTHS_85F064, THREE_AND_THREE_FIFTHS_85F088, THREE_AND_THREE_FIFTHS_85F094, THREE_AND_THREE_FIFTHS_85F0B4, THREE_AND_THREE_FIFTHS_85F10C, THREE_AND_THREE_FIFTHS_85F17C, THREE_AND_THREE_FIFTHS_85F1D0, THREE_AND_THREE_FIFTHS_85F25C, THREE_AND_THREE_FIFTHS_85F354, THREE_AND_THREE_FIFTHS_85F35C, THREE_AND_THREE_FIFTHS_85F394, THREE_AND_THREE_FIFTHS_85F3BC, FIFTY_85EEC8, FIFTY_85F068, FIFTY_85F08C, FIFTY_85F098, FIFTY_85F0B8, FIFTY_85F110, FIFTY_85F180, FIFTY_85F1D4, FIFTY_85F260, FIFTY_85F358, FIFTY_85F360, FIFTY_85F398, FIFTY_85F3C0, MINUS_ONE_HUNDRED_TWENTY_EIGHT};
use crate::entities::{
    PS_CONTROLLING, PS_CURRENT_SLOTS, PS_NEXT_DIALOGUE_TIME, PS_SCANNER_DISABLED, PS_SOUND,
    PS_STOPPING_SCANNER,
};
use crate::vehicle::PLAYER_ATTACHED_FOR_RADIO;
use sa_core::timer::{TIME_MS, TIME_MS_PAUSE_MODE};
use sa_core::light::CLOCK_HOURS;
orig! {
    /// `CAEGlobalWeaponAudioEntity::Constructor` (0x5075B0; returns `this`)
    fn global_weapon_ctor(this: u32) -> u32 = thiscall 0x5075B0 => unported;
    /// `FUN_00506b20` (0x506B20, `CAEFrontendAudioEntity` destructor)
    fn frontend_dtor(this: GPtr<u8>) = thiscall 0x506B20 => unported;
    /// `FUN_00506ba0` (0x506BA0, `CAEScriptAudioEntity` destructor)
    fn script_entity_dtor(this: GPtr<u8>) = thiscall 0x506BA0 => unported;
}

/// The (bank, bank slot) pairs `CAudioEngine::InitialisePostLoading` waits for, in the bytes' order.
const POST_LOADING_BANKS: [(u32, u32); 12] = [
    (0x27, 2),
    (0x1B, 3),
    (0x8A, 0x13),
    (0, 0x29),
    (0x3B, 0),
    (0x34, 4),
    (0x8F, 5),
    (0x33, 0x1F),
    (0x69, 6),
    (0x4A, 0x11),
    (0x80, 0x20),
    (0x0D, 0x12),
];

#[hook]
impl AudioEngine {
    /// Frontend event 0x33 (volume 0.0, speed 1.0), `CAudioEngine::Service` on the singleton, collision
    /// entity post-loading init, a new `CAEGlobalWeaponAudioEntity` (`operator new(0xA8)` + constructor,
    /// null when the allocation fails) at +0x1E34 and its `Initialise`; then services the hardware until
    /// the 12 resident banks are loaded (re-checked from the first after every service). The original's SEH
    /// unwind state is not modelled.
    #[hook(addr = 0x5078F0, conv = thiscall, name = "CAudioEngine::InitialisePostLoading", expect = "6A FF 68 7B C6 83 00")]
    pub fn initialise_post_loading(self) {
        frontend_add_audio_event(GPtr::<u8>::addr(self.frontend_ae().into()) as u32, 0x33, 0, 0x3F80_0000);
        engine_service(GPtr::from(audio_engine()));
        self.collision_ae().initialise_post_loading();
        let mem = GPtr::<u8>::addr(crt_operator_new(0xA8)) as u32;
        let weapon = if mem != 0 { global_weapon_ctor(mem) } else { 0 };
        self.global_weapon_ae().bits().write(weapon);
        weapon_initialise(GPtr::from_addr(weapon as usize));
        let hw = audio_hardware();
        while !POST_LOADING_BANKS
            .iter()
            .all(|&(bank, slot)| hw.is_sound_bank_loaded(bank, slot) != 0)
        {
            hw_service(hw.ptr().addr() as u32);
            sa_core::orig::busy_wait();
        }
    }

    /// Resets the vtables of the members to `CAEAudioEntity`'s (0x859988) and destroys their sounds in
    /// reverse construction order: +0x1F50 (sound +0x1F58), pedless speech +0x1E38 (sound +0x1E40),
    /// collision +0x4BC (sound +0x4C4), then the script (+0x2A0, 0x506BA0) and frontend (+0xB4, 0x506B20)
    /// entity destructors. The SEH unwind state is not modelled.
    #[hook(addr = 0x506CD0, conv = thiscall, name = "CAudioEngine::Destructor", expect = "6A FF 68 F8 C5 83 00")]
    pub fn destructor(self) {
        self.door_ae().vtable().write(0x859988);
        sound_dtor(self.door_ae().temp_sound().into());
        self.pedless_speech_ae().vtable().write(0x859988);
        sound_dtor(self.pedless_speech_ae().temp_sound().into());
        self.collision_ae().vtable().write(0x859988);
        sound_dtor(self.collision_ae().temp_sound().into());
        script_entity_dtor(self.script_ae().into());
        frontend_dtor(self.frontend_ae().into());
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_AUDIO_ENGINE_INITIALISE_POST_LOADING,
    HOOK_AUDIO_ENGINE_DESTRUCTOR,
    HOOK_FRONTEND_RANDOM_PICK,
    HOOK_AUDIO_ENGINE_CONSTRUCTOR,
    HOOK_AE_AUDIO_HARDWARE_CONSTRUCTOR,
    HOOK_AE_AUDIO_HARDWARE_ALLOCATE_CHANNELS,
    HOOK_AE_SOUND_MANAGER_TERMINATE,
    HOOK_GLOBAL_WEAPON_DELETING_DTOR,
    HOOK_BANK_LOADER_DELETING_DTOR,
    HOOK_TRACK_LOADER_DELETING_DTOR,
    HOOK_AE_SOUND_MANAGER_CANCEL_SOUNDS_OF_THIS_EVENT_PLAYING_FOR_THIS_ENTITY_AND_PHYSICAL,
    HOOK_AE_BANK_LOADER_CALCULATE_BANK_SLOTS_INFOS_OFFSETS,
    HOOK_AE_MP3_BANK_LOADER_UPDATE_VIRTUAL_CHANNELS,
    HOOK_AE_MP3_BANK_LOADER_GET_SOUND_BUFFER,
    HOOK_AE_MP3_BANK_LOADER_LOAD_SOUND_BANK,
    HOOK_AE_MP3_BANK_LOADER_LOAD_SOUND,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_PLAY_LOADED_MISSION_AUDIO,
    HOOK_AE_RADIO_TRACK_MANAGER_SERVICE,
    HOOK_AE_RADIO_TRACK_MANAGER_RESET,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_PLAY_MISSION_BANK_SOUND,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_PLAY_RESIDENT_SOUND_EVENT,
    HOOK_PS_PLAY_LOADED_DIALOGUE_PORT,
    HOOK_PS_ADD_AUDIO_EVENT,
    HOOK_VECTOR_EQUAL,
    HOOK_PED_SPEECH_SLOT_INIT,
    HOOK_AE_CUTSCENE_TRACK_MANAGER_PRELOAD_CUTSCENE_TRACK,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_SCRIPT_REPORT_MISSION_AUDIO_EVENT_PHYSICAL,
    HOOK_SOUND_GET_RELATIVE_PLAYBACK_FREQUENCY_WITH_DOPPLER,
    HOOK_AUDIO_ZONES_SWITCH_AUDIO_ZONE,
    HOOK_AUDIO_ENGINE_PRELOAD_BEAT_TRACK,
    HOOK_AUDIO_ENGINE_RESET,
    HOOK_AUDIO_ENGINE_RESET_SOUND_EFFECTS,
    HOOK_AUDIO_ENGINE_SERVICE_LOADING_TUNE,
    HOOK_AUDIO_ENGINE_PRELOAD_CUTSCENE_TRACK,
    HOOK_AE_FRONTEND_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_UPDATE_PARAMETERS,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_PRELOAD_MISSION_AUDIO,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_SERVICE,
    HOOK_AE_RADIO_TRACK_MANAGER_CHOOSE_TALK_RADIO_SHOW,
    HOOK_AE_RADIO_TRACK_MANAGER_TRACK_RADIO_STATION,
    HOOK_AE_RADIO_TRACK_MANAGER_CHECK_FOR_MISSION_STATS_CHANGES,
    HOOK_PS_SERVICE,
    HOOK_PS_LOAD_SLOTS,
    HOOK_AE_RADIO_TRACK_MANAGER_CHOOSE_DJ_BANTER_INDEX,
    HOOK_AE_RADIO_TRACK_MANAGER_CHOOSE_ADVERT_INDEX,
    HOOK_AE_RADIO_TRACK_MANAGER_STOP_RADIO,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_GET_MISSION_AUDIO_POSITION,
    HOOK_SOUND_UNREGISTER_WITH_PHYSICAL_ENTITY,
    HOOK_SOUND_UPDATE_PLAY_TIME,
    HOOK_SOUND_CALCULATE_FREQUENCY,
    HOOK_SOUND_UPDATE_FREQUENCY,
    HOOK_SOUND_GET_RELATIVE_POSITION,
    HOOK_AE_CUTSCENE_TRACK_MANAGER_INITIALISE,
    HOOK_AE_RADIO_TRACK_MANAGER_CHECK_FOR_STATION_RETUNE_DURING_PAUSE,
    HOOK_PS_PREP_SLOTS,
    HOOK_PS_FINISHED_PLAYING_SCANNER_DIALOGUE,
    HOOK_PS_POPULATE_SCANNER_DIALOGUE_LISTS,
    HOOK_PS_RESET,
    HOOK_PS_PLAY_POLICE_SCANNER_DIALOGUE,
    HOOK_PS_UPDATE_PARAMETERS,
    HOOK_AE_BANK_LOADER_GET_BANK_LOOKUP,
    HOOK_AE_MP3_BANK_LOADER_GET_SOUND_HEADROOM,
    HOOK_AE_MP3_BANK_LOADER_IS_SOUND_BANK_LOADED,
    HOOK_AE_MP3_BANK_LOADER_GET_LOOP_OFFSET,
    HOOK_AE_MP3_BANK_LOADER_IS_SOUND_LOADED,
    HOOK_AE_MP3_BANK_LOADER_GET_BANK_SLOT_BUFFER,
    HOOK_AE_USER_RADIO_TRACK_MANAGER_SELECT_USER_TRACK_INDEX,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_GET_MISSION_AUDIO_LOADING_STATUS,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_CLEAR_MISSION_AUDIO,
    HOOK_AE_SCRIPT_AUDIO_ENTITY_RESET,
    HOOK_AE_SOUND_MANAGER_RESET,
    HOOK_AE_RADIO_TRACK_MANAGER_ADD_IDENT_INDEX_TO_HISTORY,
    HOOK_AE_RADIO_TRACK_MANAGER_ADD_ADVERT_INDEX_TO_HISTORY,
    HOOK_AE_RADIO_TRACK_MANAGER_ADD_DJ_BANTER_INDEX_TO_HISTORY,
    HOOK_AE_MP3_BANK_LOADER_GET_SOUND_BANK_LOADING_STATUS,
    HOOK_AE_MP3_BANK_LOADER_GET_SOUND_LOADING_STATUS,
    HOOK_AE_AMBIENCE_TRACK_MANAGER_RESET,
    HOOK_AE_CUTSCENE_TRACK_MANAGER_PAUSE_TRACK,
    HOOK_AE_CUTSCENE_TRACK_MANAGER_CHECK_FOR_PAUSE,
    HOOK_AE_FRONTEND_AUDIO_ENTITY_IS_RADIO_TUNE_SOUND_ACTIVE,
    HOOK_AE_RADIO_TRACK_MANAGER_GET_CURRENT_RADIO_STATION_ID,
    HOOK_AE_RADIO_TRACK_MANAGER_INITIALISE_RADIO_STATION_ID,
    HOOK_AE_RADIO_TRACK_MANAGER_RETUNE_RADIO,
    HOOK_AE_RADIO_TRACK_MANAGER_RESET_STATISTICS,
    HOOK_PS_DISABLE_SCANNER,
    HOOK_PS_CAN_WE_PLAY_NEW_SCANNER_DIALOGUE,
    HOOK_INIT_G_B5F880,
    HOOK_INIT_G_B5F884,
    HOOK_INIT_G_B5F888,
    HOOK_INIT_G_B5F88C,
    HOOK_INIT_G_B5F890,
    HOOK_INIT_G_B5F894,
    HOOK_INIT_84C1A0,
    HOOK_INIT_G_B5F89C,
    HOOK_INIT_G_B5F8A0,
    HOOK_INIT_G_B5F8A4,
    HOOK_INIT_G_B5F8A8,
    HOOK_INIT_G_B5F8AC,
    HOOK_INIT_G_B5F8B0,
    HOOK_INIT_G_B61290,
    HOOK_INIT_G_B61294,
    HOOK_INIT_G_B61298,
    HOOK_INIT_G_B6129C,
    HOOK_INIT_G_B612A0,
    HOOK_INIT_G_B612A4,
    HOOK_INIT_G_B612A8,
    HOOK_INIT_G_B612AC,
    HOOK_INIT_G_B612B0,
    HOOK_INIT_G_B612B4,
    HOOK_INIT_G_B612B8,
    HOOK_INIT_G_B612BC,
    HOOK_INIT_G_B612C0,
    HOOK_INIT_G_B612C4,
    HOOK_INIT_G_B612C8,
    HOOK_INIT_G_B612CC,
    HOOK_INIT_G_B612D0,
    HOOK_INIT_G_B612D4,
    HOOK_INIT_84C4F0,
    HOOK_INIT_G_B612E8,
    HOOK_INIT_G_B61300,
    HOOK_INIT_G_B61304,
    HOOK_INIT_G_B61308,
    HOOK_INIT_G_B6130C,
    HOOK_INIT_G_B61310,
    HOOK_INIT_G_B61314,
    HOOK_INIT_G_B6136C,
    HOOK_INIT_G_B61370,
    HOOK_INIT_G_B61374,
    HOOK_INIT_G_B61378,
    HOOK_INIT_G_B6137C,
    HOOK_INIT_G_B61380,
    HOOK_INIT_G_B6138C,
    HOOK_INIT_G_B61390,
    HOOK_INIT_G_B61394,
    HOOK_INIT_G_B61398,
    HOOK_INIT_G_B6139C,
    HOOK_INIT_G_B613A0,
    HOOK_INIT_G_B613A4,
    HOOK_INIT_G_B613A8,
    HOOK_INIT_G_B613AC,
    HOOK_INIT_G_B613B4,
    HOOK_INIT_G_B613B8,
    HOOK_INIT_G_B613C4,
    HOOK_INIT_G_B613C8,
    HOOK_INIT_G_B61C1C,
    HOOK_INIT_G_B61C20,
    HOOK_INIT_G_B61C24,
    HOOK_INIT_G_B61C28,
    HOOK_INIT_G_B61C2C,
    HOOK_INIT_G_B61C30,
    HOOK_INIT_G_B61CE0,
    HOOK_INIT_G_B61CE4,
    HOOK_INIT_G_B61CE8,
    HOOK_INIT_G_B61CEC,
    HOOK_INIT_G_B61CF0,
    HOOK_INIT_G_B61CF4,
    HOOK_INIT_G_B61D58,
    HOOK_INIT_G_B61D5C,
    HOOK_INIT_G_B61D60,
    HOOK_INIT_G_B61D64,
    HOOK_INIT_G_B61D68,
    HOOK_INIT_G_B61D6C,
    HOOK_INIT_G_B61D74,
    HOOK_INIT_G_B62C74,
    HOOK_INIT_G_B62C78,
    HOOK_INIT_G_B62C7C,
    HOOK_INIT_G_B62C80,
    HOOK_INIT_G_B62C84,
    HOOK_INIT_G_B62C88,
    HOOK_INIT_84CC30,
    HOOK_INIT_G_B62C8C,
    HOOK_INIT_G_B62C90,
    HOOK_INIT_G_B62C94,
    HOOK_INIT_G_B62C98,
    HOOK_INIT_G_B62C9C,
    HOOK_INIT_G_B62CA0,
    HOOK_INIT_G_B62CA8,
    HOOK_INIT_G_B6B96C,
    HOOK_INIT_84CD60,
    HOOK_INIT_G_B6BA08,
    HOOK_INIT_G_B6BA0C,
    HOOK_INIT_G_B6BA10,
    HOOK_INIT_G_B6BA14,
    HOOK_INIT_G_B6BA18,
    HOOK_INIT_G_B6BA1C,
    HOOK_INIT_G_B6BA30,
    HOOK_INIT_G_B6BA34,
    HOOK_INIT_G_B6BA48,
    HOOK_INIT_G_B6BA4C,
    HOOK_INIT_G_B6BA60,
    HOOK_INIT_G_B6BA7C,
    HOOK_INIT_G_B6BA8C,
    HOOK_INIT_G_B6BA98,
    HOOK_INIT_G_B6BADC,
    HOOK_INIT_G_B6BAE0,
    HOOK_INIT_G_B6BAE4,
    HOOK_INIT_G_B6BAE8,
    HOOK_INIT_G_B6BAEC,
    HOOK_INIT_G_B6BAF0,
    HOOK_INIT_G_B6BAF4,
    HOOK_INIT_G_B6BB00,
    HOOK_INIT_G_B6BB04,
    HOOK_INIT_G_B6BB08,
    HOOK_INIT_G_B6BB0C,
    HOOK_INIT_G_B6BB10,
    HOOK_INIT_G_B6BB14,
    HOOK_INIT_G_B6BC78,
    HOOK_INIT_G_B6BC7C,
    HOOK_INIT_G_B6BC80,
    HOOK_INIT_G_B6BC84,
    HOOK_INIT_G_B6BC88,
    HOOK_INIT_G_B6BC8C,
    HOOK_INIT_G_BD00E0,
    HOOK_INIT_G_BD00E4,
    HOOK_INIT_G_BD00E8,
    HOOK_INIT_G_BD00EC,
    HOOK_INIT_G_BD00F0,
    HOOK_INIT_G_BD00F4,
    HOOK_INIT_G_C0B1D8,
];

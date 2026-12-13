//! VEH static initialisers, second pass: the 109 `__init_g_*` functions classified as
//! vehicle code. Every one is `fld m32; (fmul|fdiv|fdivr m32)+; fstp m32; ret` (generated from the
//! 1.0 US bytes; same shape as `statics.rs`). Every operand is read from memory
//! at run time (`.rdata` constants and `.data` values alike), so the order of the initialisers does not
//! matter; arithmetic goes through the x87 model (PC = 24).

use sa_core::abi::HookReg;
use sa_core::hook;

use crate::common::g;

use sa_core::field::gx as ld;
use sa_core::rdata::ONE_SIXTEENTH;
use sa_core::rdata::ONE;
use sa_math::x87::X87;
use sa_core::rdata::HUNDRED;
use sa_core::rdata::TEN;
use sa_core::rdata::ZERO_POINT_277778;
use sa_core::rdata::FIVE_THOUSANDTHS;
use sa_core::rdata::FIFTY_AT_859B00;
use sa_core::rdata::FIFTY_AT_859BC8;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_86EC24;
use sa_core::rdata::THREE_POINT_6;
use sa_core::rdata::FIFTY_AT_86EC2C;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_86F0EC;
use sa_core::rdata::THREE_POINT_6_AT_86F0F0;
use sa_core::rdata::FIFTY_AT_86F0F4;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_870F44;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_870F4C;
use sa_core::rdata::THREE_POINT_6_AT_870F50;
use sa_core::rdata::FIFTY_AT_870F54;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_870FC0;
use sa_core::rdata::THREE_POINT_6_AT_870FC4;
use sa_core::rdata::FIFTY_AT_870FC8;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_871274;
use sa_core::rdata::THREE_POINT_6_AT_871278;
use sa_core::rdata::FIFTY_AT_87127C;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_8714B0;
use sa_core::rdata::THREE_POINT_6_AT_8714B4;
use sa_core::rdata::FIFTY_AT_8714B8;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_871648;
use sa_core::rdata::THREE_POINT_6_AT_87164C;
use sa_core::rdata::FIFTY_AT_871650;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_871668;
use sa_core::rdata::THREE_POINT_6_AT_87166C;
use sa_core::rdata::FIFTY_AT_871670;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_8717C8;
use sa_core::rdata::THREE_POINT_6_AT_8717CC;
use sa_core::rdata::FIFTY_AT_8717D0;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_8718F4;
use sa_core::rdata::THREE_POINT_6_AT_8718F8;
use sa_core::rdata::FIFTY_AT_8718FC;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_871AB0;
use sa_core::rdata::THREE_POINT_6_AT_871AB4;
use sa_core::rdata::FIFTY_AT_871AB8;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_871C04;
use sa_core::rdata::THREE_POINT_6_AT_871C08;
use sa_core::rdata::FIFTY_AT_871C0C;
use sa_core::rdata::THREE_POINT_6_AT_871D44;
use sa_core::rdata::FIFTY_AT_871D48;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_871D88;
use sa_core::rdata::THREE_POINT_6_AT_871D8C;
use sa_core::rdata::FIFTY_AT_871D90;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_871FEC;
use sa_core::rdata::THREE_POINT_6_AT_871FF0;
use sa_core::rdata::FIFTY_AT_871FF4;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_8722EC;
use sa_core::rdata::THREE_POINT_6_AT_8722F0;
use sa_core::rdata::FIFTY_AT_8722F4;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_8722F8;
use sa_core::rdata::THREE_POINT_6_AT_8722FC;
use sa_core::rdata::FIFTY_AT_872300;
use sa_core::rdata::THREE_POINT_6_AT_872340;
use crate::rdata::FIFTY_872344;
use sa_core::rdata::FIVE_THOUSANDTHS_AT_87234C;

fn st(a: usize, v: sa_math::x87::X87) {
    g::<f32>(a).write(v.to_f32());
}

#[hook(addr = 0x84A240, conv = cdecl, name = "__init_g_97d648", expect = "D9 05 F8 9A 85 00")]
pub fn init_g_97d648() {
    st(0x97D648, X87::from_f32(FIVE_THOUSANDTHS.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x84A2C0, conv = cdecl, name = "__init_g_97d658", expect = "D9 05 54 D6 97 00")]
pub fn init_g_97d658() {
    st(0x97D658, ld(0x97D654).fmul_m(TEN.get()));
}

#[hook(addr = 0x84A2E0, conv = cdecl, name = "__init_g_97d65c", expect = "D9 05 30 86 85 00")]
pub fn init_g_97d65c() {
    st(0x97D65C, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_859B00.get()));
}

#[hook(addr = 0x84A320, conv = cdecl, name = "__init_g_97f638", expect = "D9 05 24 86 85 00")]
pub fn init_g_97f638() {
    st(0x97F638, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_859BC8.get()));
}

#[hook(addr = 0x84A380, conv = cdecl, name = "__init_g_97f644", expect = "D9 05 40 F6 97 00")]
pub fn init_g_97f644() {
    st(0x97F644, ld(0x97F640).fmul_m(TEN.get()));
}

#[hook(addr = 0x84A3A0, conv = cdecl, name = "__init_g_97f648", expect = "D9 05 30 86 85 00")]
pub fn init_g_97f648() {
    st(0x97F648, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_859BC8.get()));
}

#[hook(addr = 0x852200, conv = cdecl, name = "__init_g_c18c08", expect = "D9 05 24 EC 86 00")]
pub fn init_g_c18c08() {
    st(0xC18C08, X87::from_f32(FIVE_THOUSANDTHS_AT_86EC24.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x852220, conv = cdecl, name = "__init_g_c18c0c", expect = "D9 05 24 86 85 00")]
pub fn init_g_c18c0c() {
    st(0xC18C0C, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_86EC2C.get()));
}

#[hook(addr = 0x852240, conv = cdecl, name = "__init_g_c18c10", expect = "D9 05 28 86 85 00")]
pub fn init_g_c18c10() {
    st(0xC18C10, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6.get()));
}

#[hook(addr = 0x852280, conv = cdecl, name = "__init_g_c18c18", expect = "D9 05 14 8C C1 00")]
pub fn init_g_c18c18() {
    st(0xC18C18, ld(0xC18C14).fmul_m(TEN.get()));
}

#[hook(addr = 0x8522A0, conv = cdecl, name = "__init_g_c18c1c", expect = "D9 05 30 86 85 00")]
pub fn init_g_c18c1c() {
    st(0xC18C1C, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_86EC2C.get()));
}

#[hook(addr = 0x8522C0, conv = cdecl, name = "__init_g_c18c24", expect = "D9 05 EC F0 86 00")]
pub fn init_g_c18c24() {
    st(0xC18C24, X87::from_f32(FIVE_THOUSANDTHS_AT_86F0EC.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x8522E0, conv = cdecl, name = "__init_g_c18c28", expect = "D9 05 24 86 85 00")]
pub fn init_g_c18c28() {
    st(0xC18C28, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_86F0F4.get()));
}

#[hook(addr = 0x852300, conv = cdecl, name = "__init_g_c18c2c", expect = "D9 05 28 86 85 00")]
pub fn init_g_c18c2c() {
    st(0xC18C2C, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_86F0F0.get()));
}

#[hook(addr = 0x852340, conv = cdecl, name = "__init_g_c18c34", expect = "D9 05 30 8C C1 00")]
pub fn init_g_c18c34() {
    st(0xC18C34, ld(0xC18C30).fmul_m(TEN.get()));
}

#[hook(addr = 0x852360, conv = cdecl, name = "__init_g_c18c38", expect = "D9 05 30 86 85 00")]
pub fn init_g_c18c38() {
    st(0xC18C38, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_86F0F4.get()));
}

#[hook(addr = 0x853360, conv = cdecl, name = "__init_g_c1aeb0", expect = "D9 05 44 0F 87 00")]
pub fn init_g_c1aeb0() {
    st(0xC1AEB0, X87::from_f32(FIVE_THOUSANDTHS_AT_870F44.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x8533A0, conv = cdecl, name = "__init_g_c1b328", expect = "D9 05 4C 0F 87 00")]
pub fn init_g_c1b328() {
    st(0xC1B328, X87::from_f32(FIVE_THOUSANDTHS_AT_870F4C.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x8533C0, conv = cdecl, name = "__init_g_c1b32c", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1b32c() {
    st(0xC1B32C, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_870F54.get()));
}

#[hook(addr = 0x8533E0, conv = cdecl, name = "__init_g_c1b330", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1b330() {
    st(0xC1B330, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_870F50.get()));
}

#[hook(addr = 0x853420, conv = cdecl, name = "__init_g_c1b338", expect = "D9 05 34 B3 C1 00")]
pub fn init_g_c1b338() {
    st(0xC1B338, ld(0xC1B334).fmul_m(TEN.get()));
}

#[hook(addr = 0x853440, conv = cdecl, name = "__init_g_c1b33c", expect = "D9 05 30 86 85 00")]
pub fn init_g_c1b33c() {
    st(0xC1B33C, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_870F54.get()));
}

#[hook(addr = 0x853480, conv = cdecl, name = "__init_g_c1bfdc", expect = "D9 05 C0 0F 87 00")]
pub fn init_g_c1bfdc() {
    st(0xC1BFDC, X87::from_f32(FIVE_THOUSANDTHS_AT_870FC0.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x8534A0, conv = cdecl, name = "__init_g_c1bfe0", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1bfe0() {
    st(0xC1BFE0, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_870FC8.get()));
}

#[hook(addr = 0x8534C0, conv = cdecl, name = "__init_g_c1bfe4", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1bfe4() {
    st(0xC1BFE4, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_870FC4.get()));
}

#[hook(addr = 0x853520, conv = cdecl, name = "__init_g_c1bff0", expect = "D9 05 30 86 85 00")]
pub fn init_g_c1bff0() {
    st(0xC1BFF0, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_870FC8.get()));
}

#[hook(addr = 0x853580, conv = cdecl, name = "__init_g_c1c808", expect = "D9 05 74 12 87 00")]
pub fn init_g_c1c808() {
    st(0xC1C808, X87::from_f32(FIVE_THOUSANDTHS_AT_871274.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x8535A0, conv = cdecl, name = "__init_g_c1c80c", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1c80c() {
    st(0xC1C80C, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_87127C.get()));
}

#[hook(addr = 0x8535C0, conv = cdecl, name = "__init_g_c1c810", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1c810() {
    st(0xC1C810, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_871278.get()));
}

#[hook(addr = 0x853640, conv = cdecl, name = "__init_g_c1c824", expect = "D9 05 B0 14 87 00")]
pub fn init_g_c1c824() {
    st(0xC1C824, X87::from_f32(FIVE_THOUSANDTHS_AT_8714B0.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x853660, conv = cdecl, name = "__init_g_c1c828", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1c828() {
    st(0xC1C828, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_8714B8.get()));
}

#[hook(addr = 0x853680, conv = cdecl, name = "__init_g_c1c82c", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1c82c() {
    st(0xC1C82C, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_8714B4.get()));
}

#[hook(addr = 0x8536C0, conv = cdecl, name = "__init_g_c1c834", expect = "D9 05 30 C8 C1 00")]
pub fn init_g_c1c834() {
    st(0xC1C834, ld(0xC1C830).fmul_m(TEN.get()));
}

#[hook(addr = 0x8536E0, conv = cdecl, name = "__init_g_c1c838", expect = "D9 05 30 86 85 00")]
pub fn init_g_c1c838() {
    st(0xC1C838, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_8714B8.get()));
}

#[hook(addr = 0x8537C0, conv = cdecl, name = "__init_g_c1c878", expect = "D9 05 48 16 87 00")]
pub fn init_g_c1c878() {
    st(0xC1C878, X87::from_f32(FIVE_THOUSANDTHS_AT_871648.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x8537E0, conv = cdecl, name = "__init_g_c1c87c", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1c87c() {
    st(0xC1C87C, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_871650.get()));
}

#[hook(addr = 0x853800, conv = cdecl, name = "__init_g_c1c880", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1c880() {
    st(0xC1C880, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_87164C.get()));
}

#[hook(addr = 0x853840, conv = cdecl, name = "__init_g_c1c888", expect = "D9 05 84 C8 C1 00")]
pub fn init_g_c1c888() {
    st(0xC1C888, ld(0xC1C884).fmul_m(TEN.get()));
}

#[hook(addr = 0x853860, conv = cdecl, name = "__init_g_c1c88c", expect = "D9 05 30 86 85 00")]
pub fn init_g_c1c88c() {
    st(0xC1C88C, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_871650.get()));
}

#[hook(addr = 0x8538A0, conv = cdecl, name = "__init_g_c1c974", expect = "D9 05 68 16 87 00")]
pub fn init_g_c1c974() {
    st(0xC1C974, X87::from_f32(FIVE_THOUSANDTHS_AT_871668.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x8538C0, conv = cdecl, name = "__init_g_c1c978", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1c978() {
    st(0xC1C978, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_871670.get()));
}

#[hook(addr = 0x8538E0, conv = cdecl, name = "__init_g_c1c97c", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1c97c() {
    st(0xC1C97C, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_87166C.get()));
}

#[hook(addr = 0x853920, conv = cdecl, name = "__init_g_c1c984", expect = "D9 05 80 C9 C1 00")]
pub fn init_g_c1c984() {
    st(0xC1C984, ld(0xC1C980).fmul_m(TEN.get()));
}

#[hook(addr = 0x853940, conv = cdecl, name = "__init_g_c1c988", expect = "D9 05 30 86 85 00")]
pub fn init_g_c1c988() {
    st(0xC1C988, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_871670.get()));
}

#[hook(addr = 0x853960, conv = cdecl, name = "__init_g_c1cac0", expect = "D9 05 C8 17 87 00")]
pub fn init_g_c1cac0() {
    st(0xC1CAC0, X87::from_f32(FIVE_THOUSANDTHS_AT_8717C8.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x853980, conv = cdecl, name = "__init_g_c1cac4", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1cac4() {
    st(0xC1CAC4, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_8717D0.get()));
}

#[hook(addr = 0x8539A0, conv = cdecl, name = "__init_g_c1cac8", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1cac8() {
    st(0xC1CAC8, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_8717CC.get()));
}

#[hook(addr = 0x8539E0, conv = cdecl, name = "__init_g_c1cad0", expect = "D9 05 CC CA C1 00")]
pub fn init_g_c1cad0() {
    st(0xC1CAD0, ld(0xC1CACC).fmul_m(TEN.get()));
}

#[hook(addr = 0x853A00, conv = cdecl, name = "__init_g_c1cad4", expect = "D9 05 30 86 85 00")]
pub fn init_g_c1cad4() {
    st(0xC1CAD4, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_8717D0.get()));
}

#[hook(addr = 0x853A20, conv = cdecl, name = "__init_g_c1cae4", expect = "D9 05 F4 18 87 00")]
pub fn init_g_c1cae4() {
    st(0xC1CAE4, X87::from_f32(FIVE_THOUSANDTHS_AT_8718F4.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x853A40, conv = cdecl, name = "__init_g_c1cae8", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1cae8() {
    st(0xC1CAE8, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_8718FC.get()));
}

#[hook(addr = 0x853A60, conv = cdecl, name = "__init_g_c1caec", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1caec() {
    st(0xC1CAEC, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_8718F8.get()));
}

#[hook(addr = 0x853AA0, conv = cdecl, name = "__init_g_c1caf4", expect = "D9 05 F0 CA C1 00")]
pub fn init_g_c1caf4() {
    st(0xC1CAF4, ld(0xC1CAF0).fmul_m(TEN.get()));
}

#[hook(addr = 0x853AC0, conv = cdecl, name = "__init_g_c1caf8", expect = "D9 05 30 86 85 00")]
pub fn init_g_c1caf8() {
    st(0xC1CAF8, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_8718FC.get()));
}

#[hook(addr = 0x853AE0, conv = cdecl, name = "__init_g_c1cb00", expect = "D9 05 B0 1A 87 00")]
pub fn init_g_c1cb00() {
    st(0xC1CB00, X87::from_f32(FIVE_THOUSANDTHS_AT_871AB0.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x853B00, conv = cdecl, name = "__init_g_c1cb04", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1cb04() {
    st(0xC1CB04, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_871AB8.get()));
}

#[hook(addr = 0x853B20, conv = cdecl, name = "__init_g_c1cb08", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1cb08() {
    st(0xC1CB08, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_871AB4.get()));
}

#[hook(addr = 0x853B60, conv = cdecl, name = "__init_g_c1cb10", expect = "D9 05 0C CB C1 00")]
pub fn init_g_c1cb10() {
    st(0xC1CB10, ld(0xC1CB0C).fmul_m(TEN.get()));
}

#[hook(addr = 0x853B80, conv = cdecl, name = "__init_g_c1cb14", expect = "D9 05 30 86 85 00")]
pub fn init_g_c1cb14() {
    st(0xC1CB14, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_871AB8.get()));
}

#[hook(addr = 0x853BA0, conv = cdecl, name = "__init_g_c1cb18", expect = "D9 05 04 1C 87 00")]
pub fn init_g_c1cb18() {
    st(0xC1CB18, X87::from_f32(FIVE_THOUSANDTHS_AT_871C04.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x853BC0, conv = cdecl, name = "__init_g_c1cb1c", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1cb1c() {
    st(0xC1CB1C, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_871C0C.get()));
}

#[hook(addr = 0x853BE0, conv = cdecl, name = "__init_g_c1cb20", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1cb20() {
    st(0xC1CB20, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_871C08.get()));
}

#[hook(addr = 0x853C40, conv = cdecl, name = "__init_g_c1cb2c", expect = "D9 05 30 86 85 00")]
pub fn init_g_c1cb2c() {
    st(0xC1CB2C, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_871C0C.get()));
}

#[hook(addr = 0x853C60, conv = cdecl, name = "__init_g_c1cb44", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1cb44() {
    st(0xC1CB44, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_871D48.get()));
}

#[hook(addr = 0x853C80, conv = cdecl, name = "__init_g_c1cb48", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1cb48() {
    st(0xC1CB48, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_871D44.get()));
}

#[hook(addr = 0x853CC0, conv = cdecl, name = "__init_g_c1cb50", expect = "D9 05 4C CB C1 00")]
pub fn init_g_c1cb50() {
    st(0xC1CB50, ld(0xC1CB4C).fmul_m(TEN.get()));
}

#[hook(addr = 0x853D00, conv = cdecl, name = "__init_g_c1cc5c", expect = "D9 05 88 1D 87 00")]
pub fn init_g_c1cc5c() {
    st(0xC1CC5C, X87::from_f32(FIVE_THOUSANDTHS_AT_871D88.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x853D20, conv = cdecl, name = "__init_g_c1cc60", expect = "D9 05 24 86 85 00")]
pub fn init_g_c1cc60() {
    st(0xC1CC60, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_871D90.get()));
}

#[hook(addr = 0x853D40, conv = cdecl, name = "__init_g_c1cc64", expect = "D9 05 28 86 85 00")]
pub fn init_g_c1cc64() {
    st(0xC1CC64, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_871D8C.get()));
}

#[hook(addr = 0x853D80, conv = cdecl, name = "__init_g_c1cc6c", expect = "D9 05 68 CC C1 00")]
pub fn init_g_c1cc6c() {
    st(0xC1CC6C, ld(0xC1CC68).fmul_m(TEN.get()));
}

#[hook(addr = 0x853DA0, conv = cdecl, name = "__init_g_c1cc70", expect = "D9 05 30 86 85 00")]
pub fn init_g_c1cc70() {
    st(0xC1CC70, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_871D90.get()));
}

#[hook(addr = 0x853F30, conv = cdecl, name = "__init_g_c228f4", expect = "D9 05 EC 1F 87 00")]
pub fn init_g_c228f4() {
    st(0xC228F4, X87::from_f32(FIVE_THOUSANDTHS_AT_871FEC.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x853F50, conv = cdecl, name = "__init_g_c228f8", expect = "D9 05 24 86 85 00")]
pub fn init_g_c228f8() {
    st(0xC228F8, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_871FF4.get()));
}

#[hook(addr = 0x853F70, conv = cdecl, name = "__init_g_c228fc", expect = "D9 05 28 86 85 00")]
pub fn init_g_c228fc() {
    st(0xC228FC, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_871FF0.get()));
}

#[hook(addr = 0x853FB0, conv = cdecl, name = "__init_g_c22904", expect = "D9 05 00 29 C2 00")]
pub fn init_g_c22904() {
    st(0xC22904, ld(0xC22900).fmul_m(TEN.get()));
}

#[hook(addr = 0x853FD0, conv = cdecl, name = "__init_g_c22908", expect = "D9 05 30 86 85 00")]
pub fn init_g_c22908() {
    st(0xC22908, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_871FF4.get()));
}

#[hook(addr = 0x854190, conv = cdecl, name = "__init_g_c2b978", expect = "D9 05 EC 22 87 00")]
pub fn init_g_c2b978() {
    st(0xC2B978, X87::from_f32(FIVE_THOUSANDTHS_AT_8722EC.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x8541B0, conv = cdecl, name = "__init_g_c2b97c", expect = "D9 05 24 86 85 00")]
pub fn init_g_c2b97c() {
    st(0xC2B97C, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_8722F4.get()));
}

#[hook(addr = 0x8541D0, conv = cdecl, name = "__init_g_c2b980", expect = "D9 05 28 86 85 00")]
pub fn init_g_c2b980() {
    st(0xC2B980, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_8722F0.get()));
}

#[hook(addr = 0x854210, conv = cdecl, name = "__init_g_c2b988", expect = "D9 05 84 B9 C2 00")]
pub fn init_g_c2b988() {
    st(0xC2B988, ld(0xC2B984).fmul_m(TEN.get()));
}

#[hook(addr = 0x854230, conv = cdecl, name = "__init_g_c2b98c", expect = "D9 05 30 86 85 00")]
pub fn init_g_c2b98c() {
    st(0xC2B98C, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_8722F4.get()));
}

#[hook(addr = 0x854250, conv = cdecl, name = "__init_g_c2b990", expect = "D9 05 F8 22 87 00")]
pub fn init_g_c2b990() {
    st(0xC2B990, X87::from_f32(FIVE_THOUSANDTHS_AT_8722F8.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x854270, conv = cdecl, name = "__init_g_c2b994", expect = "D9 05 24 86 85 00")]
pub fn init_g_c2b994() {
    st(0xC2B994, X87::from_f32(ONE.get()).fdiv_m(FIFTY_AT_872300.get()));
}

#[hook(addr = 0x854290, conv = cdecl, name = "__init_g_c2b998", expect = "D9 05 28 86 85 00")]
pub fn init_g_c2b998() {
    st(0xC2B998, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_8722FC.get()));
}

#[hook(addr = 0x8542D0, conv = cdecl, name = "__init_g_c2b9a0", expect = "D9 05 9C B9 C2 00")]
pub fn init_g_c2b9a0() {
    st(0xC2B9A0, ld(0xC2B99C).fmul_m(TEN.get()));
}

#[hook(addr = 0x8542F0, conv = cdecl, name = "__init_g_c2b9a4", expect = "D9 05 30 86 85 00")]
pub fn init_g_c2b9a4() {
    st(0xC2B9A4, X87::from_f32(ZERO_POINT_277778.get()).fdiv_m(FIFTY_AT_872300.get()));
}

#[hook(addr = 0x854310, conv = cdecl, name = "__init_g_c2b9ac", expect = "D9 05 24 86 85 00")]
pub fn init_g_c2b9ac() {
    st(0xC2B9AC, X87::from_f32(ONE.get()).fdiv_m(FIFTY_872344.get()));
}

#[hook(addr = 0x854330, conv = cdecl, name = "__init_g_c2b9b0", expect = "D9 05 28 86 85 00")]
pub fn init_g_c2b9b0() {
    st(0xC2B9B0, X87::from_f32(HUNDRED.get()).fdiv_m(THREE_POINT_6_AT_872340.get()));
}

#[hook(addr = 0x854370, conv = cdecl, name = "__init_g_c2b9b8", expect = "D9 05 B4 B9 C2 00")]
pub fn init_g_c2b9b8() {
    st(0xC2B9B8, ld(0xC2B9B4).fmul_m(TEN.get()));
}

#[hook(addr = 0x8543B0, conv = cdecl, name = "__init_g_c2b9c0", expect = "D9 05 4C 23 87 00")]
pub fn init_g_c2b9c0() {
    st(0xC2B9C0, X87::from_f32(FIVE_THOUSANDTHS_AT_87234C.get()).fmul_m(ONE_SIXTEENTH.get()));
}

#[hook(addr = 0x84A2A0, conv = cdecl, name = "__init_g_97d654", expect = "D9 05 00 9B 85 00")]
pub fn init_g_97d654() {
    st(0x97D654, X87::from_f32(FIFTY_AT_859B00.get()).fmul_m(FIFTY_AT_859B00.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x84A360, conv = cdecl, name = "__init_g_97f640", expect = "D9 05 C8 9B 85 00")]
pub fn init_g_97f640() {
    st(0x97F640, X87::from_f32(FIFTY_AT_859BC8.get()).fmul_m(FIFTY_AT_859BC8.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x852260, conv = cdecl, name = "__init_g_c18c14", expect = "D9 05 2C EC 86 00")]
pub fn init_g_c18c14() {
    st(0xC18C14, X87::from_f32(FIFTY_AT_86EC2C.get()).fmul_m(FIFTY_AT_86EC2C.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x852320, conv = cdecl, name = "__init_g_c18c30", expect = "D9 05 F4 F0 86 00")]
pub fn init_g_c18c30() {
    st(0xC18C30, X87::from_f32(FIFTY_AT_86F0F4.get()).fmul_m(FIFTY_AT_86F0F4.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x853400, conv = cdecl, name = "__init_g_c1b334", expect = "D9 05 54 0F 87 00")]
pub fn init_g_c1b334() {
    st(0xC1B334, X87::from_f32(FIFTY_AT_870F54.get()).fmul_m(FIFTY_AT_870F54.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x8534E0, conv = cdecl, name = "__init_g_c1bfe8", expect = "D9 05 C8 0F 87 00")]
pub fn init_g_c1bfe8() {
    st(0xC1BFE8, X87::from_f32(FIFTY_AT_870FC8.get()).fmul_m(FIFTY_AT_870FC8.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x8535E0, conv = cdecl, name = "__init_g_c1c814", expect = "D9 05 7C 12 87 00")]
pub fn init_g_c1c814() {
    st(0xC1C814, X87::from_f32(FIFTY_AT_87127C.get()).fmul_m(FIFTY_AT_87127C.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x8536A0, conv = cdecl, name = "__init_g_c1c830", expect = "D9 05 B8 14 87 00")]
pub fn init_g_c1c830() {
    st(0xC1C830, X87::from_f32(FIFTY_AT_8714B8.get()).fmul_m(FIFTY_AT_8714B8.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x853820, conv = cdecl, name = "__init_g_c1c884", expect = "D9 05 50 16 87 00")]
pub fn init_g_c1c884() {
    st(0xC1C884, X87::from_f32(FIFTY_AT_871650.get()).fmul_m(FIFTY_AT_871650.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x853900, conv = cdecl, name = "__init_g_c1c980", expect = "D9 05 70 16 87 00")]
pub fn init_g_c1c980() {
    st(0xC1C980, X87::from_f32(FIFTY_AT_871670.get()).fmul_m(FIFTY_AT_871670.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x8539C0, conv = cdecl, name = "__init_g_c1cacc", expect = "D9 05 D0 17 87 00")]
pub fn init_g_c1cacc() {
    st(0xC1CACC, X87::from_f32(FIFTY_AT_8717D0.get()).fmul_m(FIFTY_AT_8717D0.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x853A80, conv = cdecl, name = "__init_g_c1caf0", expect = "D9 05 FC 18 87 00")]
pub fn init_g_c1caf0() {
    st(0xC1CAF0, X87::from_f32(FIFTY_AT_8718FC.get()).fmul_m(FIFTY_AT_8718FC.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x853B40, conv = cdecl, name = "__init_g_c1cb0c", expect = "D9 05 B8 1A 87 00")]
pub fn init_g_c1cb0c() {
    st(0xC1CB0C, X87::from_f32(FIFTY_AT_871AB8.get()).fmul_m(FIFTY_AT_871AB8.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x853C00, conv = cdecl, name = "__init_g_c1cb24", expect = "D9 05 0C 1C 87 00")]
pub fn init_g_c1cb24() {
    st(0xC1CB24, X87::from_f32(FIFTY_AT_871C0C.get()).fmul_m(FIFTY_AT_871C0C.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x853CA0, conv = cdecl, name = "__init_g_c1cb4c", expect = "D9 05 48 1D 87 00")]
pub fn init_g_c1cb4c() {
    st(0xC1CB4C, X87::from_f32(FIFTY_AT_871D48.get()).fmul_m(FIFTY_AT_871D48.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x853D60, conv = cdecl, name = "__init_g_c1cc68", expect = "D9 05 90 1D 87 00")]
pub fn init_g_c1cc68() {
    st(0xC1CC68, X87::from_f32(FIFTY_AT_871D90.get()).fmul_m(FIFTY_AT_871D90.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x853F90, conv = cdecl, name = "__init_g_c22900", expect = "D9 05 F4 1F 87 00")]
pub fn init_g_c22900() {
    st(0xC22900, X87::from_f32(FIFTY_AT_871FF4.get()).fmul_m(FIFTY_AT_871FF4.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x8541F0, conv = cdecl, name = "__init_g_c2b984", expect = "D9 05 F4 22 87 00")]
pub fn init_g_c2b984() {
    st(0xC2B984, X87::from_f32(FIFTY_AT_8722F4.get()).fmul_m(FIFTY_AT_8722F4.get()).fdivr_m(ONE.get()));
}

#[hook(addr = 0x8542B0, conv = cdecl, name = "__init_g_c2b99c", expect = "D9 05 00 23 87 00")]
pub fn init_g_c2b99c() {
    st(0xC2B99C, X87::from_f32(FIFTY_AT_872300.get()).fmul_m(FIFTY_AT_872300.get()).fdivr_m(ONE.get()));
}

pub const HOOKS: &[HookReg] = &[
    HOOK_INIT_G_97D648,
    HOOK_INIT_G_97D658,
    HOOK_INIT_G_97D65C,
    HOOK_INIT_G_97F638,
    HOOK_INIT_G_97F644,
    HOOK_INIT_G_97F648,
    HOOK_INIT_G_C18C08,
    HOOK_INIT_G_C18C0C,
    HOOK_INIT_G_C18C10,
    HOOK_INIT_G_C18C18,
    HOOK_INIT_G_C18C1C,
    HOOK_INIT_G_C18C24,
    HOOK_INIT_G_C18C28,
    HOOK_INIT_G_C18C2C,
    HOOK_INIT_G_C18C34,
    HOOK_INIT_G_C18C38,
    HOOK_INIT_G_C1AEB0,
    HOOK_INIT_G_C1B328,
    HOOK_INIT_G_C1B32C,
    HOOK_INIT_G_C1B330,
    HOOK_INIT_G_C1B338,
    HOOK_INIT_G_C1B33C,
    HOOK_INIT_G_C1BFDC,
    HOOK_INIT_G_C1BFE0,
    HOOK_INIT_G_C1BFE4,
    HOOK_INIT_G_C1BFF0,
    HOOK_INIT_G_C1C808,
    HOOK_INIT_G_C1C80C,
    HOOK_INIT_G_C1C810,
    HOOK_INIT_G_C1C824,
    HOOK_INIT_G_C1C828,
    HOOK_INIT_G_C1C82C,
    HOOK_INIT_G_C1C834,
    HOOK_INIT_G_C1C838,
    HOOK_INIT_G_C1C878,
    HOOK_INIT_G_C1C87C,
    HOOK_INIT_G_C1C880,
    HOOK_INIT_G_C1C888,
    HOOK_INIT_G_C1C88C,
    HOOK_INIT_G_C1C974,
    HOOK_INIT_G_C1C978,
    HOOK_INIT_G_C1C97C,
    HOOK_INIT_G_C1C984,
    HOOK_INIT_G_C1C988,
    HOOK_INIT_G_C1CAC0,
    HOOK_INIT_G_C1CAC4,
    HOOK_INIT_G_C1CAC8,
    HOOK_INIT_G_C1CAD0,
    HOOK_INIT_G_C1CAD4,
    HOOK_INIT_G_C1CAE4,
    HOOK_INIT_G_C1CAE8,
    HOOK_INIT_G_C1CAEC,
    HOOK_INIT_G_C1CAF4,
    HOOK_INIT_G_C1CAF8,
    HOOK_INIT_G_C1CB00,
    HOOK_INIT_G_C1CB04,
    HOOK_INIT_G_C1CB08,
    HOOK_INIT_G_C1CB10,
    HOOK_INIT_G_C1CB14,
    HOOK_INIT_G_C1CB18,
    HOOK_INIT_G_C1CB1C,
    HOOK_INIT_G_C1CB20,
    HOOK_INIT_G_C1CB2C,
    HOOK_INIT_G_C1CB44,
    HOOK_INIT_G_C1CB48,
    HOOK_INIT_G_C1CB50,
    HOOK_INIT_G_C1CC5C,
    HOOK_INIT_G_C1CC60,
    HOOK_INIT_G_C1CC64,
    HOOK_INIT_G_C1CC6C,
    HOOK_INIT_G_C1CC70,
    HOOK_INIT_G_C228F4,
    HOOK_INIT_G_C228F8,
    HOOK_INIT_G_C228FC,
    HOOK_INIT_G_C22904,
    HOOK_INIT_G_C22908,
    HOOK_INIT_G_C2B978,
    HOOK_INIT_G_C2B97C,
    HOOK_INIT_G_C2B980,
    HOOK_INIT_G_C2B988,
    HOOK_INIT_G_C2B98C,
    HOOK_INIT_G_C2B990,
    HOOK_INIT_G_C2B994,
    HOOK_INIT_G_C2B998,
    HOOK_INIT_G_C2B9A0,
    HOOK_INIT_G_C2B9A4,
    HOOK_INIT_G_C2B9AC,
    HOOK_INIT_G_C2B9B0,
    HOOK_INIT_G_C2B9B8,
    HOOK_INIT_G_C2B9C0,
    HOOK_INIT_G_97D654,
    HOOK_INIT_G_97F640,
    HOOK_INIT_G_C18C14,
    HOOK_INIT_G_C18C30,
    HOOK_INIT_G_C1B334,
    HOOK_INIT_G_C1BFE8,
    HOOK_INIT_G_C1C814,
    HOOK_INIT_G_C1C830,
    HOOK_INIT_G_C1C884,
    HOOK_INIT_G_C1C980,
    HOOK_INIT_G_C1CACC,
    HOOK_INIT_G_C1CAF0,
    HOOK_INIT_G_C1CB0C,
    HOOK_INIT_G_C1CB24,
    HOOK_INIT_G_C1CB4C,
    HOOK_INIT_G_C1CC68,
    HOOK_INIT_G_C22900,
    HOOK_INIT_G_C2B984,
    HOOK_INIT_G_C2B99C,
];

/// This module's globals (the destinations are file statics owned by other VEH sources; written
/// through `g`).
pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];

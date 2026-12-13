//! `cHandlingDataMgr`. Ported from the 1.0 US bytes;
//! gta-reversed and docs/re/specs/VEH as reading aids.

use crate::views::HandlingData;
use sa_world::views::HandlingFlags;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{g, jne_mask, jp5, rd, wr, x, xi};
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::FOUR_FIFTHS;
use sa_core::rdata::FIFTY_SEVEN_POINT_295776;
use sa_core::rdata::ONE;
use sa_core::rdata::ONE_HUNDREDTH;
use sa_core::rdata::MINUS_THREE_TENTHS;
use sa_core::rdata::ONE_AND_ONE_FIFTH;
use sa_core::rdata::MINUS_ONE_FIFTH;
use sa_core::rdata::MINUS_QUARTER;
use sa_core::rdata::TWO_THOUSAND;
use sa_core::rdata::FIVE_SIXTHS;
use sa_core::rdata::THOUSAND_AT_872348;

orig! {
    pub fn transmission_ctor(t: GPtr<u8>) -> GPtr<u8> = thiscall 0x6D0450 => unported;
    pub fn init_gear_ratios(t: GPtr<u8>) = thiscall 0x6D0460 => unported;
}

const CI_ASIN: usize = 0x821E70;

use sa_core::field::gf as k;

fn kq(addr: usize) -> X87 {
    X87::from_f64_exact(g::<f64>(addr).read())
}

/// Kept.
#[hook(addr = 0x8543D0, conv = cdecl, name = "__init_gHandlingDataMgr", expect = "56 57 BE 08 BA C2 00")]
pub fn init_g_handling_data_mgr() {
    for i in 0..0xD2usize {
        transmission_ctor(GPtr::from_addr(0xC2BA08 + 0xE0 * i));
    }
    for i in 0..0x3189usize {
        g::<u32>(0xC2B9C8 + 4 * i).write(0);
    }
}

#[hook(addr = 0x6F5240, conv = thiscall, name = "cHandlingDataMgr::ConvertBikeDataToWorldUnits", expect = "56 8B 74 24 08", this = "cHandlingDataMgr")]
pub fn convert_bike_data_to_world_units(_mgr: GPtr<u8>, data: GPtr<u8>) {
    let m = FIFTY_SEVEN_POINT_295776.get();
    let asin = |v: f32| X87::from_f64_exact(sa_core::orig::x87_unary(CI_ASIN, x(v).to_f64()));
    wr::<f32>(data, 0x14, asin(rd::<f32>(data, 0x14)).fmul_m(m).to_f32());
    wr::<f32>(data, 0x18, x(rd::<f32>(data, 0x18)).fmul_m(m).to_f32());
    wr::<f32>(data, 0x2C, asin(rd::<f32>(data, 0x2C)).fmul_m(m).to_f32());
    wr::<f32>(data, 0x30, asin(rd::<f32>(data, 0x30)).fmul_m(m).to_f32());
}

/// All values at register precision as the original keeps them on the FPU stack.
#[hook(addr = 0x6F5080, conv = thiscall, name = "cHandlingDataMgr::ConvertDataToGameUnits", expect = "51 8B 4C 24 08", this = "cHandlingDataMgr")]
pub fn convert_data_to_game_units(_mgr: GPtr<u8>, d: GPtr<u8>) {
    let s7c = x(k(0xC2B9B4)).fmul_m(rd::<f32>(d, 0x7C));
    let gears = i32::from(rd::<u8>(d, 0x20));
    wr::<f32>(d, 0x7C, s7c.to_f32());
    let s84 = x(k(0xC2B9BC)).fmul_m(rd::<f32>(d, 0x84));
    let t = s84.to_f32();
    wr::<f32>(d, 0x84, t);
    wr::<f32>(d, 0x94, x(k(0xC2B9B4)).fmul_m(rd::<f32>(d, 0x94)).to_f32());
    let inv = x(ONE.get()).fdiv_m(rd::<f32>(d, 4));
    wr::<f32>(d, 8, inv.to_f32());
    let v24 = x(rd::<f32>(d, 4)).fmul_m(FOUR_FIFTHS.get()).fdiv(xi(gears));
    wr::<f32>(d, 0x24, v24.to_f32());
    let vc8 = inv.fmul_m(rd::<f32>(d, 0xC8)).fmul_m(TWO_THOUSAND.get());
    wr::<f32>(d, 0xC8, vc8.to_f32());

    let zero = x(ZERO.get());
    let one = ONE.get();
    let mut v = s84;
    loop {
        if jne_mask(v, zero, 0x41) {
            break;
        }
        v = v.fsub(kq(0x85A308));
        let w = s7c.fmul(kq(0x872350));
        let r = if !jp5(x(rd::<f32>(d, 0x10)), x(ONE_HUNDREDTH.get())) {
            v.fmul(v)
                .fmul_m(rd::<f32>(d, 0x10))
                .fadd_m(one)
                .fdivr_m(one)
                .fsub_m(one)
                .fmul(v)
                .fchs()
        } else {
            x(rd::<f32>(d, 0x10))
                .fdiv_m(THOUSAND_AT_872348.get())
                .fmul_m(HALF.get())
                .fmul(v)
                .fmul(v)
        };
        // fcomp w, r; continue while w < r (jnp)
        if jp5(w, r) {
            break;
        }
    }

    let id = rd::<i32>(d, 0);
    // The value left for `+0x8C` (None: `+0x8C` already written, skip the store).
    let y: Option<X87> = if id == 0x26 {
        wr::<f32>(d, 0x88, t);
        Some(x(t).fchs())
    } else if HandlingData::from(d).handling_flags().read().contains(HandlingFlags::USE_MAXSP_LIMIT) {
        let a = x(t).fmul_m(FIVE_SIXTHS.get());
        wr::<f32>(d, 0x88, a.to_f32());
        Some(clamp_8c(a.fmul_m(MINUS_QUARTER.get())))
    } else if (0xA2..=0xAE).contains(&id) {
        wr::<f32>(d, 0x88, v.to_f32());
        wr::<u32>(d, 0x8C, 0xBD4C_CCCD);
        wr::<f32>(d, 0x84, v.fmul_m(ONE_AND_ONE_FIFTH.get()).to_f32());
        None
    } else {
        wr::<f32>(d, 0x88, v.to_f32());
        wr::<f32>(d, 0x84, v.fmul_m(ONE_AND_ONE_FIFTH.get()).to_f32());
        Some(clamp_8c(x(rd::<f32>(d, 0x88)).fmul_m(MINUS_THREE_TENTHS.get())))
    };
    if let Some(y) = y {
        wr::<f32>(d, 0x8C, y.to_f32());
    }
    let f = if rd::<u8>(d, 0x74) == 0x34 {
        k(0x858C84)
    } else {
        HALF.get()
    };
    wr::<f32>(d, 0x7C, s7c.fmul_m(f).to_f32());
    init_gear_ratios(d.byte_add(0x2C));
}

fn clamp_8c(y: X87) -> X87 {
    let m = x(MINUS_ONE_FIFTH.get());
    if jp5(m, y) { y } else { m }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_INIT_G_HANDLING_DATA_MGR,
    HOOK_CONVERT_BIKE_DATA_TO_WORLD_UNITS,
    HOOK_CONVERT_DATA_TO_GAME_UNITS,
];

pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];

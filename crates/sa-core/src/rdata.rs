//! Floating-point constants of the original's shared `.rdata` pool (0x858000..): the compiler merges equal
//! literals of every translation unit into one, so each is named here once, in words, by its value. A module
//! gives the ones it uses a name for what they mean there (`const DOOR_OPEN_SPEED: Global<f32> =
//! rdata::ONE_HUNDREDTH;`) and reads that; a value whose meaning is plain at the use (`ONE`, `ZERO`, `HALF` in
//! arithmetic) is read directly. Code that loads one (`fld`, `fmul`, `fcomp` with a memory operand) reads it
//! through these, as the original does; only immediates become Rust literals.

crate::globals! {
    list GLOBALS;
    pub static ONE @ 0x858624: f32 = 1.0;
    pub static HUNDRED @ 0x858628: f32 = 100.0;
    pub static TEN @ 0x85862C: f32 = 10.0;
    pub static ONE_TENTH @ 0x858B1C: f32 = 0.1;
    pub static ONE_FIFTIETH @ 0x858B38: f32 = 0.02;
    pub static THREE @ 0x858B3C: f32 = 3.0;
    pub static ZERO @ 0x858B50: f32 = 0.0;
    pub static FIVE_HUNDRED @ 0x858B58: f32 = 500.0;
    pub static ONE_TWENTIETH @ 0x858C28: f32 = 0.05;
    pub static MINUS_ONE @ 0x858C1C: f32 = -1.0;
    pub static THOUSAND @ 0x858C4C: f32 = 1000.0;
    pub static ONE_HUNDREDTH @ 0x858C58: f32 = 0.01;
    pub static QUARTER @ 0x858C84: f32 = 0.25;
    pub static PI @ 0x858CB8: f32 = core::f32::consts::PI;
    pub static TWO_PI @ 0x858CBC: f32 = core::f32::consts::TAU;
    pub static ONE_FIFTH @ 0x858CC4: f32 = 0.2;
    pub static MINUS_FOUR_FIFTHS @ 0x858C9C: f32 = -0.8;
    pub static THREE_QUARTERS @ 0x858F34: f32 = 0.75;
    pub static MINUS_ONE_TENTH @ 0x858EF4: f32 = -0.1;
    pub static HALF_PI @ 0x858FE4: f32 = core::f32::consts::FRAC_PI_2;
    pub static HALF @ 0x858B8C: f32 = 0.5;
    pub static MINUS_PI @ 0x858CC0: f32 = -core::f32::consts::PI;
    pub static FIVE @ 0x858C80: f32 = 5.0;
    pub static TWENTY @ 0x858BA4: f32 = 20.0;
    pub static MINUS_THREE @ 0x859024: f32 = -3.0;
    pub static ONE_OVER_32768 @ 0x858B14: f32 = 1.0 / 32768.0;
    pub static TWO_TO_THE_32 @ 0x858C54: f32 = 4_294_967_296.0;
    pub static MINUS_ONE_TWENTIETH @ 0x85901C: f32 = -0.05;
    pub static THREE_TENTHS @ 0x858C24: f32 = 0.3;
    pub static SIXTY @ 0x858B34: f32 = 60.0;
    pub static F32_1 @ 0x858624: f32 = 1.0;
    pub static F32_100 @ 0x858628: f32 = 100.0;
    pub static F32_10 @ 0x85862C: f32 = 10.0;
    pub static F32_900 @ 0x858978: f32 = 900.0;
    pub static F32_40 @ 0x858A10: f32 = 40.0;
    pub static F32_0 @ 0x858B50: f32 = 0.0;
    pub static F32_0_5 @ 0x858B8C: f32 = 0.5;
    pub static F32_4 @ 0x858B90: f32 = 4.0;
    pub static F32_20 @ 0x858BA4: f32 = 20.0;
    pub static F32_0_9 @ 0x858C20: f32 = 0.9;
    pub static F32_0_125 @ 0x858C48: f32 = 0.125;
    pub static F32_0_8 @ 0x858C98: f32 = 0.8;
    pub static F32_2 @ 0x858CA0: f32 = 2.0;
    pub static F32_0_2 @ 0x858CC4: f32 = 0.2;
    pub static F32_12 @ 0x858CCC: f32 = 12.0;
    pub static F32_0_4 @ 0x858EE8: f32 = 0.4;
    pub static F32_0_75 @ 0x858F34: f32 = 0.75;
    pub static F32_950 @ 0x858F4C: f32 = 950.0;
    pub static F32_25 @ 0x858FE8: f32 = 25.0;
    pub static F32_8 @ 0x859000: f32 = 8.0;
    pub static F32_90 @ 0x85991C: f32 = 90.0;
    pub static F32_99999_9 @ 0x85999C: f32 = 99999.9;
    pub static F32_0_011 @ 0x8599A8: f32 = 0.011;
    pub static F32_0_0011 @ 0x8599AC: f32 = 0.0011;
    pub static F32_0_013 @ 0x8599B0: f32 = 0.013;
    pub static F32_0_0013 @ 0x8599B4: f32 = 0.0013;
    pub static F32_3600 @ 0x8599B8: f32 = 3600.0;
    pub static F32_4225 @ 0x8599BC: f32 = 4225.0;
    pub static F32_12_25 @ 0x8599C8: f32 = 12.25;
    pub static F32_4900 @ 0x8599CC: f32 = 4900.0;
    pub static F32_16 @ 0x8599D0: f32 = 16.0;
    pub static F32_225 @ 0x8599D4: f32 = 225.0;
    pub static F32_289 @ 0x8599D8: f32 = 289.0;
    pub static F32_1_25 @ 0x8595F0: f32 = 1.25;
    pub static F32_MINUS_1000 @ 0x859948: f32 = -1000.0;
    pub static F32_1_OVER_255 @ 0x859A3C: f32 = 1.0 / 255.0;
    pub static F32_970 @ 0x859A40: f32 = 970.0;
    pub static F32_64 @ 0x859A44: f32 = 64.0;
    pub static F32_MINUS_1658 @ 0x859B04: f32 = -1658.0;
    pub static F32_1479 @ 0x859B08: f32 = 1479.0;
    pub static F32_5_5 @ 0x859B4C: f32 = 5.5;
    pub static F32_99998 @ 0x863C08: f32 = 99998.0;
}

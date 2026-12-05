//! Floating-point constants of the original's shared `.rdata` pool (0x858000..): the compiler merges equal
//! literals of every translation unit into one, so they are named by value. Code that loads one (`fld`, `fmul`,
//! `fcomp` with a memory operand) reads it here, as the original does; only immediates become Rust literals.

crate::globals! {
    list GLOBALS;
    pub static ONE @ 0x858624: f32 = 1.0;
    pub static HUNDRED @ 0x858628: f32 = 100.0;
    pub static TEN @ 0x85862C: f32 = 10.0;
    pub static POINT_ONE @ 0x858B1C: f32 = 0.1;
    pub static POINT_ZERO_TWO @ 0x858B38: f32 = 0.02;
    pub static THREE @ 0x858B3C: f32 = 3.0;
    pub static ZERO @ 0x858B50: f32 = 0.0;
    pub static FIVE_HUNDRED @ 0x858B58: f32 = 500.0;
    pub static POINT_ZERO_FIVE @ 0x858C28: f32 = 0.05;
    pub static MINUS_ONE @ 0x858C1C: f32 = -1.0;
    pub static THOUSAND @ 0x858C4C: f32 = 1000.0;
    pub static POINT_ZERO_ONE @ 0x858C58: f32 = 0.01;
    pub static QUARTER @ 0x858C84: f32 = 0.25;
    pub static PI @ 0x858CB8: f32 = core::f32::consts::PI;
    pub static TWO_PI @ 0x858CBC: f32 = core::f32::consts::TAU;
    pub static POINT_TWO @ 0x858CC4: f32 = 0.2;
    pub static MINUS_POINT_EIGHT @ 0x858C9C: f32 = -0.8;
    pub static THREE_QUARTERS @ 0x858F34: f32 = 0.75;
    pub static MINUS_POINT_ONE @ 0x858EF4: f32 = -0.1;
    pub static HALF_PI @ 0x858FE4: f32 = core::f32::consts::FRAC_PI_2;
}

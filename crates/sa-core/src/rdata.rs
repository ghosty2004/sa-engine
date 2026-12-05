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
}

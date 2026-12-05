//! Pooled `.rdata` floats the camera code shares with other crates (compiler-merged constants), named
//! once by value in words; the modules alias them by meaning (`const K_HALF_PI: Global<f32> =
//! crate::rdata::HALF_PI;`). To be folded into one shared table.

sa_core::globals! {
    list GLOBALS;
    pub static ONE @ 0x858624: f32 = 1.0;
    pub static ZERO_POINT_ZERO_THREE @ 0x858B10: f32 = 0.03;
    pub static ONE_TENTH @ 0x858B1C: f32 = 0.1;
    pub static ONE_FIFTIETH @ 0x858B38: f32 = 0.02;
    pub static THREE @ 0x858B3C: f32 = 3.0;
    pub static FIFTEEN @ 0x858B48: f32 = 15.0;
    pub static ONE_HUNDRED_TWENTY_EIGHTH @ 0x858B88: f32 = 0.0078125;
    pub static HALF @ 0x858B8C: f32 = 0.5;
    pub static FOUR @ 0x858B90: f32 = 4.0;
    pub static MINUS_ONE @ 0x858C1C: f32 = -1.0;
    pub static ZERO_POINT_NINE @ 0x858C20: f32 = 0.9;
    pub static ZERO_POINT_THREE @ 0x858C24: f32 = 0.3;
    pub static ONE_TWENTIETH @ 0x858C28: f32 = 0.05;
    pub static ONE_THOUSAND @ 0x858C4C: f32 = 1e+03;
    pub static FOUR_BILLION_TWO_HUNDRED_NINETY_FOUR_MILLION_NINE_HUNDRED_SIXTY_SEVEN_THOUSAND_TWO_HUNDRED_NINETY_SIX @ 0x858C54: f32 = 4.2949673e+09;
    pub static TWO @ 0x858CA0: f32 = 2.0;
    pub static MINUS_ZERO_POINT_NINE @ 0x858CAC: f32 = -0.9;
    pub static PI @ 0x858CB8: f32 = 3.1415927;
    pub static TWO_PI @ 0x858CBC: f32 = 6.2831855;
    pub static MINUS_PI @ 0x858CC0: f32 = -3.1415927;
    pub static ONE_FIFTH @ 0x858CC4: f32 = 0.2;
    pub static ZERO_POINT_SIX @ 0x858CC8: f32 = 0.6;
    pub static ONE_THOUSANDTH @ 0x858CDC: f32 = 0.001;
    pub static SEVENTY @ 0x858CE0: f32 = 7e+01;
    pub static ONE_TWENTY_FIFTH @ 0x858CEC: f32 = 0.04;
    pub static ZERO_POINT_FOUR @ 0x858EE8: f32 = 0.4;
    pub static ONE_POINT_TWO @ 0x858F08: f32 = 1.2;
    pub static SIXTH_PI @ 0x858F20: f32 = 0.5235988;
    pub static ONE_FIVE_HUNDREDTH @ 0x858F44: f32 = 0.002;
    pub static ZERO_POINT_THREE_FIVE @ 0x858F9C: f32 = 0.35;
    pub static TWO_AND_A_HALF @ 0x858FA0: f32 = 2.5;
    pub static ONE_TEN_THOUSANDTH @ 0x858FC4: f32 = 0.0001;
    pub static HALF_PI @ 0x858FE4: f32 = 1.5707964;
    pub static MINUS_ONE_HUNDRED @ 0x859014: f32 = -1e+02;
    pub static ZERO_POINT_ZERO_EIGHT @ 0x859018: f32 = 0.08;
    pub static MINUS_ONE_TWENTIETH @ 0x85901C: f32 = -0.05;
    pub static MINUS_THREE @ 0x859024: f32 = -3.0;
    pub static DEG_TO_RAD @ 0x8595EC: f32 = 0.017453292;
    pub static MINUS_ONE_THOUSAND @ 0x859948: f32 = -1e+03;
    pub static TEN_THOUSAND @ 0x859AA4: f32 = 1e+04;
    pub static TWO_HUNDRED_FIFTY_FIVE @ 0x859AAC: f32 = 255.0;
    pub static QUARTER_PI @ 0x859AB0: f32 = 0.7853982;
    pub static ONE_FOURTEENTH @ 0x859B50: f32 = 0.071428575;
    pub static ONE_EIGHTIETH @ 0x85A5C4: f32 = 0.0125;
}

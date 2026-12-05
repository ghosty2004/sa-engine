//! Pooled `.rdata` floats the camera code shares with other crates (compiler-merged constants), named
//! once by value in words; the modules alias them by meaning (`const K_HALF_PI: Global<f32> =
//! sa_core::rdata::HALF_PI;`). To be folded into one shared table.

sa_core::globals! {
    list GLOBALS;
}

//! WORLD subsystems of the 1:1 rebuild of `gta_sa.exe` 1.0 US (PLAN §2 crate `sa-world`). So far the
//! collision subsystem COLL (PORT-COLL, `docs/arch/coll-port.md`): `CCollision`, `CCollisionData`,
//! `CColModel`, `CColTrianglePlane`, `SurfaceInfos_c`, `CColAccel`, `CTempColModels`.
//!
//! Same rules as sa-core and sa-stream (ADR-001): game state through `sa_core::globals!`/`GPtr`, calls
//! to other catalogued functions through `sa_core::orig!` with the original address, every port
//! registered with `#[hook]` and listed in its module's `HOOKS` ([`hooks::ALL`]). Memory access only
//! through sa-core's audited accessors, so this crate has no `unsafe` beyond `GameData` impls.
#![no_std]
#![deny(unsafe_code)]
// Large `orig!` blocks expand one recursive macro step per declaration.
#![recursion_limit = "1024"]

/// The `orig!` bindings this crate declares for the whole workspace (generated, ADR-003 §3.2).
pub mod globals;
pub mod bindings;
#[cfg(test)]
extern crate std;

pub use sa_core::hook;

pub mod collision;
pub mod hooks;
// PORT-WORLD part 1 (docs/arch/world-port.md)
pub mod world;
pub mod physical;
pub mod views;
pub mod byte_views;

pub mod std6_natives;
pub mod std7_natives;
pub mod std12_natives;
pub mod generated;

//! The RGBA-to-pixel converters [`crate::frontier_b::rgba_to_pixel_converter`] selects per D3D format: `conv(const
//! RwRGBA* src) -> pixel`. Those whose bytes the no-CD protection reads are natives.

use sa_core::abi::{HookReg, NativeReg};
use sa_core::mem::GPtr;
use sa_core::{hook, native};

use crate::common::rd;
use sa_core::views::RwRgba;

fn rgba(src: GPtr<u8>) -> [u32; 4] {
    [0, 1, 2, 3].map(|k| u32::from(rd::<u8>(src, k)))
}

/// `(r * 30 + g * 59 + b * 11)`: the luminance in hundredths.
fn luminance_x100(src: GPtr<u8>) -> i32 {
    let [r, g, b, _] = rgba(src);
    (r * 30 + g * 59 + b * 11) as i32
}

/// RGBA to D3DFMT_X1R5G5B5 (0x800930).
#[native(addr = 0x800930, conv = cdecl, name = "FUN_00800930")]
pub fn rgba_to_x1r5g5b5(src: GPtr<u8>) -> u32 {
    let [r, g, b, _] = rgba(src);
    ((r & 0xF8) << 7) | ((g & 0xF8) << 2) | (b >> 3)
}

/// RGBA to D3DFMT_R5G6B5 (0x800960).
#[hook(addr = 0x800960, conv = cdecl, name = "FUN_00800960", expect = "8B 4C 24 04 8A 01",
       unverified = "frontier2-data-1", route = "L2", hazards = "none")]
pub fn rgba_to_r5g6b5(src: GPtr<u8>) -> u32 {
    let [r, g, b, _] = rgba(src);
    ((r & 0xF8) << 8) | ((g & 0xFC) << 3) | (b >> 3)
}

/// RGBA to D3DFMT_A1R5G5B5 (0x800990).
#[hook(addr = 0x800990, conv = cdecl, name = "FUN_00800990", expect = "8B 4C 24 04 8A 41 03",
       unverified = "frontier2-data-1", route = "L2", hazards = "none")]
pub fn rgba_to_a1r5g5b5(src: GPtr<u8>) -> u32 {
    let [r, g, b, a] = rgba(src);
    ((a & 0x80) << 8) | ((r & 0xF8) << 7) | ((g & 0xF8) << 2) | (b >> 3)
}

/// RGBA to D3DFMT_A4R4G4B4 (0x8009D0).
#[hook(addr = 0x8009D0, conv = cdecl, name = "FUN_008009d0", expect = "8B 4C 24 04 8A 41 03",
       unverified = "frontier2-data-1", route = "L2", hazards = "none")]
pub fn rgba_to_a4r4g4b4(src: GPtr<u8>) -> u32 {
    let [r, g, b, a] = rgba(src);
    ((a & 0xF0) << 8) | ((r & 0xF0) << 4) | (g & 0xF0) | (b >> 4)
}

/// RGBA to D3DFMT_A8R3G3B2 (0x800A10).
#[hook(addr = 0x800A10, conv = cdecl, name = "FUN_00800a10", expect = "8B 4C 24 04 33 D2",
       unverified = "frontier2-data-1", route = "L2", hazards = "none")]
pub fn rgba_to_a8r3g3b2(src: GPtr<u8>) -> u32 {
    let [r, g, b, a] = rgba(src);
    (a << 8) | (r & 0xE0) | ((g & 0xE0) >> 3) | (b >> 6)
}

/// RGBA to D3DFMT_X4R4G4B4 (0x800A40): alpha 0xF.
#[hook(addr = 0x800A40, conv = cdecl, name = "FUN_00800a40", expect = "8B 4C 24 04 8A 01",
       unverified = "frontier2-data-1", route = "L2", hazards = "none")]
pub fn rgba_to_x4r4g4b4(src: GPtr<u8>) -> u32 {
    let [r, g, b, _] = rgba(src);
    0xF000 | ((r & 0xF0) << 4) | (g & 0xF0) | (b >> 4)
}

/// RGBA to D3DFMT_L6V5U5 (0x800A70).
#[native(addr = 0x800A70, conv = cdecl, name = "FUN_00800a70")]
pub fn rgba_to_l6v5u5(src: GPtr<u8>) -> u32 {
    let [r, g, b, _] = rgba(src);
    ((b & 0xFC) << 8) | ((g & 0xF8) << 2) | (r >> 3)
}

/// RGBA to D3DFMT_A8R8G8B8 (0x800B00).
#[hook(addr = 0x800B00, conv = cdecl, name = "FUN_00800b00", expect = "8B 44 24 04 33 C9",
       unverified = "frontier2-data-1", route = "L2", hazards = "none")]
pub fn rgba_to_a8r8g8b8(src: GPtr<u8>) -> u32 {
    let [r, g, b, a] = rgba(src);
    (a << 24) | (r << 16) | (g << 8) | b
}

/// RGBA to D3DFMT_A8B8G8R8 (0x800B30).
#[hook(addr = 0x800B30, conv = cdecl, name = "FUN_00800b30", expect = "8B 44 24 04 33 C9",
       unverified = "frontier2-data-1", route = "L2", hazards = "none")]
pub fn rgba_to_a8b8g8r8(src: GPtr<u8>) -> u32 {
    let [r, g, b, a] = rgba(src);
    (a << 24) | (b << 16) | (g << 8) | r
}

/// RGBA to D3DFMT_V8U8 (0x800B60).
#[native(addr = 0x800B60, conv = cdecl, name = "FUN_00800b60")]
pub fn rgba_to_v8u8(src: GPtr<u8>) -> u32 {
    let [r, g, _, _] = rgba(src);
    (g << 8) | r
}

/// RGBA to D3DFMT_L8: the luminance scaled by alpha (0x800B70).
#[hook(addr = 0x800B70, conv = cdecl, name = "FUN_00800b70", expect = "56 8B 74 24 08",
       unverified = "frontier2-data-1", route = "L2", hazards = "none")]
pub fn rgba_to_l8(src: GPtr<u8>) -> u32 {
    let l = (luminance_x100(src) / 100) as u32;
    l * u32::from(RwRgba::from(src).alpha().read()) / 255
}

/// RGBA to D3DFMT_A8L8 (0x800BD0).
#[native(addr = 0x800BD0, conv = cdecl, name = "FUN_00800bd0")]
pub fn rgba_to_a8l8(src: GPtr<u8>) -> u32 {
    (u32::from(RwRgba::from(src).alpha().read()) << 8) | (luminance_x100(src) / 100) as u32
}

/// RGBA to D3DFMT_L16: the luminance scaled by alpha, in 255ths (0x800C20).
#[native(addr = 0x800C20, conv = cdecl, name = "FUN_00800c20")]
pub fn rgba_to_l16(src: GPtr<u8>) -> u32 {
    let l = luminance_x100(src) * i32::from(RwRgba::from(src).alpha().read()) / 25_500;
    (l * 255) as u32
}

/// This module's hooks.
pub const HOOKS: &[HookReg] = &[
    HOOK_RGBA_TO_R5G6B5,
    HOOK_RGBA_TO_A1R5G5B5,
    HOOK_RGBA_TO_A4R4G4B4,
    HOOK_RGBA_TO_A8R3G3B2,
    HOOK_RGBA_TO_X4R4G4B4,
    HOOK_RGBA_TO_A8R8G8B8,
    HOOK_RGBA_TO_A8B8G8R8,
    HOOK_RGBA_TO_L8,
];

/// This module's phase B natives.
pub const NATIVES: &[NativeReg] = &[
    NATIVE_RGBA_TO_X1R5G5B5,
    NATIVE_RGBA_TO_L6V5U5,
    NATIVE_RGBA_TO_V8U8,
    NATIVE_RGBA_TO_A8L8,
    NATIVE_RGBA_TO_L16,
];

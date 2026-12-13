//! `CPickups::DoPickUpEffects(CEntity*)` (0x455720, batch `std12-world-1`): the pickup object's corona / camera
//! glint, its on-screen price / help message entry and its spin. Unreversed in gta-reversed; ported from the 1.0 US
//! bytes. Unverified (docs/verify/HOWTO.md).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use super::common::{ftol32, g, rd, wr, x, xi};

use crate::bindings::is_vision_fx_active;
use crate::bindings::pick_up_should_be_invisible;
use sa_core::bindings::text_get;
use crate::bindings::placeable_allocate_matrix as allocate_matrix;
use sa_stream::bindings::simple_transform_update_matrix;
use crate::bindings::find_string_for_text_index;
use crate::bindings::register_corona;
use crate::bindings::weapon_for_model;
use sa_core::bindings::calc_screen_coors;
orig! {
    /// `CPickups::FindPickUpForThisObject(CObject*)` (0x4551C0)
    fn find_pick_up_for_this_object(o: GPtr<u8>) -> GPtr<u8> = cdecl 0x4551C0 => unported;
}

use crate::world::mvpd_w5::mi_g as mi;

use crate::world::common::entity_pos as pos_of;
use crate::world::common::CAM_ENTITY;
use crate::world::pickups::NUM_MESSAGES;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::light::CLOCK_HOURS;
use sa_core::timer::TIME_MS;
use sa_core::views::Entity;
use sa_core::rdata::ONE;
use sa_core::rdata::ONE_OVER_32768;
use sa_core::rdata::SEVEN_TENTHS;
use sa_core::rdata::THREE_FIFTHS;
use sa_core::rdata::ONE_AND_ONE_FIFTH;
use sa_core::rdata::FOURTEEN;
use sa_core::rdata::TWO_HUNDRED_FIFTY_FIVE;
use sa_core::rdata::ZERO_POINT_0030566407;
use sa_core::rdata::ONE_FOURTEENTH;
use sa_core::rdata::THREE_POINT_7;
use sa_core::rdata::ONE_POINT_7;
use sa_core::rdata::ZERO_POINT_0007666016;
use sa_core::rdata::MINUS_FIFTY;

/// `if (!m_matrix) { AllocateMatrix(); m_placement.UpdateMatrix(m_matrix); }` before each matrix store.
fn ensure_matrix(e: GPtr<u8>) -> GPtr<u8> {
    if rd::<u32>(e, 0x14) == 0 {
        allocate_matrix(e.into());
        simple_transform_update_matrix(e.byte_add(4), rd::<GPtr<u8>>(e, 0x14));
    }
    rd::<GPtr<u8>>(e, 0x14)
}

/// `CPickups::DoPickUpEffects(CEntity* e)` (0x455720, cdecl).
///
/// Invisibility (entity flags +0x140 bit 25): for the camera pickup model (0x8CD5D8) cleared while the active camera
/// mode is 0x2E (the camera weapon), else set and, unless `[0xB70153] >= 5` without a vision effect, a corona:
/// `r = 100 - _ftol(rand * [0x859B60])`, `g = b = _ftol(r * [0x858CB0])`, size `(sin((time & 0x1FFF) * [0x859B5C]) +
/// [0x859B58]) * [0x859B54]`, far clip 100, near clip 1.5, fade speed 15. Other models: bit 25 =
/// `PickUpShouldBeInvisible()`. An invisible pickup ends here.
///
/// The weapon type for the message colour: models 0x8CD5BC, 0x8CD5C8, 0x8CD5CC, 0x8CD5EC, 0x8CD5F0 → 0x2F, 0x8CD5C0 →
/// 0x30, 0x8CD5E0 → 0x35, `WeaponForModel` for unlisted models; for 0x8CD5D0, 0x8CD5C4, 0x8CD5D4, 0x8CD5E8 and 0x8CD5E4
/// the original leaves its argument slot (the entity pointer) as the "type" and indexes the colour table with its low
/// word (kept). With flags +0x140 bits 2/3, the byte +0x13D or the word +0x13E set, the camera closer than [0x859030]
/// (2D) and fewer than 16 messages: a message entry (0x24 bytes at 0x978680) for the on-screen position
/// (`CalcScreenCoors` of the position + [0x858CB0] in z), `WeaponForModel`, the colour, alpha `_ftol((1 - d *
/// [0x859B50]) * [0x859AAC])`, flags, +0x13D, `+0x13E * 5`, and for the two property models the pickup's text.
///
/// Spin: scale from the collision box (`max(sx, sy, sz)` with sx at register precision, `[0x858F08] / m`, at least 1,
/// `(s - 1) * [0x858CC8] + 1`; 1.2 for model 0x16A), angle `(time & 0x7FF) * [0x859B0C]`: the matrix's right / forward
/// / up rows become `(c, s, 0)`, `(-s, c, 0)`, `(0, 0, scale)`.
///
/// The corona id is the original's stack address of its argument slot minus 3 (`lea eax, [esp+0x85]`); the port uses
/// the same expression on its own copy of the argument (`stack-residue`).
#[hook(addr = 0x455720, conv = cdecl, name = "CPickups::DoPickUpEffects", expect = "83 EC 28 53 55 56 8B 74 24 38",
       route = "split", hazards = "x87-transcendental,stack-residue,heap-writes",
       recs = "grove-walk", note = "corona id is a stack address; the weapon-type slot keeps the entity pointer for five models")]
pub fn do_pick_up_effects(e: GPtr<u8>) {
    let entity = Entity::from(e);
    let slot: [u32; 1] = [e.addr() as u32];
    let mut ty: u32 = slot[0];
    let pickup = find_pick_up_for_this_object(e);
    let model = i32::from(entity.model_index().read() as i16);
    const INVIS: u32 = 0x0200_0000;
    if model == mi(0x8CD5D8) {
        let cam = CAMERA_ACTIVE_CAM.get() as usize;
        if g::<u16>(0xB6F1A8 + cam * 0x238).read() == 0x2E {
            wr::<u32>(e, 0x140, rd::<u32>(e, 0x140) & !INVIS);
        } else {
            wr::<u32>(e, 0x140, rd::<u32>(e, 0x140) | INVIS);
            if CLOCK_HOURS.get() < 5 || is_vision_fx_active() != 0 {
                let r = sa_core::orig::at_site(0x455798, sa_core::crt::rand);
                let a = ftol32(xi(r & 0xFFFF).fmul_m(ONE_OVER_32768.get()).fmul_m(MINUS_FIFTY.get()));
                let red = 100 - a;
                let t = TIME_MS.get() & 0x1FFF;
                let size = xi(t as i32).fmul_m(ZERO_POINT_0007666016.get()).fsin().fadd_m(ONE_POINT_7.get()).fmul_m(THREE_POINT_7.get()).to_f32();
                let pos = pos_of(e);
                let gb = ftol32(xi(red).fmul_m(SEVEN_TENTHS.get())) as u32;
                let id = (slot.as_ptr() as u32).wrapping_sub(3);
                register_corona(id, GPtr::NULL, red as u32, gb, gb, 0xFF, pos, f32::from_bits(size.to_bits()).to_bits(), f32::from_bits(0x42C8_0000).to_bits(), 1, 0, 0, 0, 0, f32::from_bits(0).to_bits(), 0,
                    f32::from_bits(0x3FC0_0000).to_bits(), 0, f32::from_bits(0x4170_0000).to_bits(), 0, 0);
            }
        }
    } else {
        let inv = u32::from(pick_up_should_be_invisible(pickup)) << 25;
        let f = rd::<u32>(e, 0x140);
        wr::<u32>(e, 0x140, f ^ ((inv ^ f) & INVIS));
    }
    if rd::<u32>(e, 0x140) & INVIS != 0 {
        return;
    }

    if model == mi(0x8CD5BC) {
        ty = 0x2F;
    } else if model == mi(0x8CD5C0) {
        ty = 0x30;
    } else if [0x8CD5D0, 0x8CD5C4, 0x8CD5D4].iter().any(|&a| model == mi(a)) {
    } else if [0x8CD5C8, 0x8CD5CC].iter().any(|&a| model == mi(a)) {
        ty = 0x2F;
    } else if model == mi(0x8CD5E8) {
    } else if model == mi(0x8CD5EC) {
        ty = 0x2F;
    } else if model == mi(0x8CD5E0) {
        ty = 0x35;
    } else if model == mi(0x8CD5E4) {
    } else if model == mi(0x8CD5F0) {
        ty = 0x2F;
    } else {
        ty = weapon_for_model(model) as u32;
    }

    let flags = rd::<u32>(e, 0x140);
    if flags & 0xC != 0 || rd::<u8>(e, 0x13D) != 0 || rd::<u16>(e, 0x13E) != 0 {
        message(e, model, ty);
    }
    spin(e);
}

/// The message entry of [`do_pick_up_effects`] (0x455964..0x455C07).
fn message(e: GPtr<u8>, model: i32, ty: u32) {
    let cm = CAM_ENTITY.get();
    let c = if cm.is_null() { GPtr::<u8>::from_addr(0xB6F02C) } else { cm.byte_add(0x30) };
    let p = pos_of(e);
    let dy = x(rd::<f32>(c, 4)).fsub_m(rd::<f32>(p, 4));
    let dx = x(rd::<f32>(c, 0)).fsub_m(rd::<f32>(p, 0));
    let d = dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt();
    let df = d.to_f32();
    if d.fcom(x(FOURTEEN.get())).test_parity(0x05) {
        return;
    }
    let n = NUM_MESSAGES.ptr();
    if n.read() >= 0x10 {
        return;
    }
    let p = pos_of(e);
    let mut inp = [rd::<f32>(p, 0), rd::<f32>(p, 4), x(rd::<f32>(p, 8)).fadd_m(SEVEN_TENTHS.get()).to_f32()];
    let mut out = [0f32; 3];
    let mut w = [0f32; 1];
    let mut h = [0f32; 1];
    let ok = calc_screen_coors(
        GPtr::<u8>::cast::<f32>(GPtr::from_raw(inp.as_mut_ptr()).cast()),
        GPtr::<u8>::cast::<f32>(GPtr::from_raw(out.as_mut_ptr()).cast()),
        GPtr::<u8>::cast::<f32>(GPtr::from_raw(w.as_mut_ptr()).cast()),
        GPtr::<u8>::cast::<f32>(GPtr::from_raw(h.as_mut_ptr()).cast()),
        1,
        1,
    );
    if ok == 0 {
        return;
    }
    let m = GPtr::<u8>::from_addr(0x978680 + usize::from(n.read()) * 0x24);
    wr::<f32>(m, 0, out[0]);
    wr::<f32>(m, 4, out[1]);
    wr::<f32>(m, 0xC, w[0]);
    wr::<f32>(m, 0x10, h[0]);
    let m = GPtr::<u8>::from_addr(0x978680 + usize::from(n.read()) * 0x24);
    wr::<u32>(m, 8, weapon_for_model(model) as u32);
    let col = GPtr::<u8>::from_addr((0x8A5FB0u32.wrapping_add((i32::from(ty as i16) << 3) as u32)) as usize);
    wr::<u8>(m, 0x14, rd::<u8>(col, 0));
    wr::<u8>(m, 0x15, rd::<u8>(col, 1));
    wr::<u8>(m, 0x16, rd::<u8>(col, 2));
    let a = ftol32(x(df).fmul_m(ONE_FOURTEENTH.get()).fsubr_m(ONE.get()).fmul_m(TWO_HUNDRED_FIFTY_FIVE.get()));
    wr::<u8>(m, 0x17, a as u8);
    let fl = rd::<u8>(m, 0x18);
    wr::<u8>(m, 0x18, if rd::<u32>(e, 0x140) & 8 != 0 { fl | 1 } else { fl & 0xFE });
    wr::<u8>(m, 0x19, rd::<u8>(e, 0x13D));
    wr::<u32>(m, 0x1C, u32::from(rd::<u16>(e, 0x13E)) * 5);
    let property = |m: GPtr<u8>| {
        let pk = find_pick_up_for_this_object(e);
        let key = find_string_for_text_index(u32::from((rd::<u8>(pk, 0x1D) >> 4) & 7) as i32);
        wr::<u32>(m, 0x20, text_get(GPtr::from_addr(0xC1B340), key).addr() as u32);
    };
    let bit1 = if model == mi(0x8CD5E8) {
        property(GPtr::<u8>::from_addr(0x978680 + usize::from(n.read()) * 0x24));
        false
    } else if model == mi(0x8CD5EC) {
        property(GPtr::<u8>::from_addr(0x978680 + usize::from(n.read()) * 0x24));
        true
    } else {
        wr::<u32>(m, 0x20, 0);
        false
    };
    let m = GPtr::<u8>::from_addr(0x978680 + usize::from(n.read()) * 0x24);
    let fl = rd::<u8>(m, 0x18);
    n.write(n.read().wrapping_add(1));
    wr::<u8>(m, 0x18, if bit1 { fl | 2 } else { fl & 0xFD });
}

/// The spin of [`do_pick_up_effects`] (0x455C07..).
fn spin(e: GPtr<u8>) {
    let model = rd::<i16>(e, 0x22);
    let mi = sa_core::pools::MODEL_INFO_PTRS.ptr().cast::<GPtr<u8>>().wrapping_index(i32::from(model)).read();
    let bb = rd::<GPtr<u8>>(mi, 0x14);
    let sx = x(rd::<f32>(bb, 0xC)).fsub_m(rd::<f32>(bb, 0));
    let sy = x(rd::<f32>(bb, 0x10)).fsub_m(rd::<f32>(bb, 4)).to_f32();
    let sz = x(rd::<f32>(bb, 0x14)).fsub_m(rd::<f32>(bb, 8)).to_f32();
    let max_yz = || if !x(sy).fcom(x(sz)).test_any(0x41) { x(sy) } else { x(sz) };
    let m = if sx.fcom(max_yz()).test_any(0x41) { max_yz() } else { sx };
    let mut q = m.fdivr_m(ONE_AND_ONE_FIFTH.get());
    if !x(ONE.get()).fcom(q).test_any(0x41) {
        q = x(ONE.get());
    }
    let mut scale = q.fsub_m(ONE.get()).fmul_m(THREE_FIFTHS.get()).fadd_m(ONE.get()).to_f32();
    if model as u16 == 0x16A {
        scale = f32::from_bits(0x3F99_999A);
    }
    let t = TIME_MS.get() & 0x7FF;
    let a: X87 = xi(t as i32).fmul_m(ZERO_POINT_0030566407.get());
    let c = a.fcos().fmul_m(scale).to_f32();
    let s = a.fsin().fmul_m(scale).to_f32();
    wr::<f32>(ensure_matrix(e), 0, c);
    wr::<f32>(ensure_matrix(e), 4, s);
    wr::<u32>(ensure_matrix(e), 8, 0);
    let m = ensure_matrix(e);
    wr::<f32>(m, 0x10, x(s).fchs().to_f32());
    wr::<f32>(ensure_matrix(e), 0x14, c);
    wr::<u32>(ensure_matrix(e), 0x18, 0);
    wr::<u32>(ensure_matrix(e), 0x20, 0);
    wr::<u32>(ensure_matrix(e), 0x24, 0);
    wr::<f32>(ensure_matrix(e), 0x28, scale);
}

/// This module's hooks.
pub const HOOKS: &[HookReg] = &[HOOK_DO_PICK_UP_EFFECTS];

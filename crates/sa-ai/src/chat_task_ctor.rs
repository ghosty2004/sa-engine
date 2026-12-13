//! `CTaskComplexChat::CTaskComplexChat` (0x682CB0, `#[native]`). Ported from the 1.0 US bytes (the
//! entry's `push <handler>` sits in the protection fragment 0x407C1D). Unverified (docs/verify/HOWTO.md).
#![allow(clippy::unreadable_literal)]


use crate::common::*;

use sa_world::bindings::entity_register_reference;
use crate::bindings::task_complex_ctor;
use crate::views::TaskComplexChat;

/// `CTaskComplexChat` vtable
const VTABLE: u32 = 0x8706A0;

/// `CTaskComplexChat::CTaskComplexChat(bool isChatter, CPed* partner, int32 stage, int16 speechContext)` (0x682CB0,
/// thiscall, `ret 0x10`, SEH frame): `CTaskComplex` base, +0xC = isChatter, +0x14 = stage, vtable 0x8706A0, +0x10 =
/// partner, +0x18 = context (word); `RegisterReference(&+0x10)` on the partner when set; +0x1A = 0 (byte), +0x1C = 0.
/// Returns `this`.
/// Registered for phase B only (`#[native]`): the protection reads the entry's `jmp rel32` bytes (0x15625EF reads
/// 0x682CB3), so a phase A hook would need a `keycells::READERS` entry.
#[sa_core::native(addr = 0x682CB0, conv = thiscall, name = "CTaskComplexChat::Constructor")]
pub fn task_complex_chat_ctor(
    this: GPtr<u8>,
    is_chatter: u8,
    partner: GPtr<u8>,
    stage: i32,
    context: i16,
) -> GPtr<u8> {
    let task_complex_chat = TaskComplexChat::from(this);
    task_complex_ctor(this.addr() as u32);
    task_complex_chat.is_chatter().write_raw(is_chatter);
    task_complex_chat.stage().write(stage);
    task_complex_chat.vtable().write(VTABLE);
    task_complex_chat.chat_partner().set_raw(partner);
    task_complex_chat.global_speech_context().write(context as u16);
    if !partner.is_null() {
        entity_register_reference(partner.into(), this.byte_add(0x10));
    }
    task_complex_chat.task_finished().write_raw(0);
    task_complex_chat.no_chat_timeout().write(0);
    this
}

//! Doors and bouncing panels of a car. Ported from the 1.0 US bytes; gta-reversed as a reading aid.

use sa_core::abi::HookReg;
use sa_core::hook;
use sa_math::x87::X87;

use crate::common::x;
use sa_core::rdata::{HALF_F64, ONE, ZERO};
use crate::views::{BouncingPanel, Door};

const DOOR_STATE_OPENING: u8 = 1;

/// `fld dword` + `fabs` (the sign of a NaN is cleared too).
fn fabs(v: f32) -> X87 {
    x(f32::from_bits(v.to_bits() & 0x7FFF_FFFF))
}

#[hook]
impl Door {
    /// A ratio of 1.0 or more (or NaN) opens the door fully and, unless the low byte of `dirn` is negative,
    /// sets it opening; a ratio that gives 0.0 also stops the swing.
    #[hook(addr = 0x6F4790, conv = thiscall, name = "CDoor::Open", expect = "D9 44 24 04 8B 41 0C", this = "CDoor")]
    pub fn open(self, ratio: f32) {
        self.prev_angle().write(self.angle().read());
        if x(ratio).fcom(x(ONE.get())).test_parity(0x05) {
            self.angle().write(self.open_angle().read());
            if self.dirn().read() as u8 as i8 >= 0 {
                self.door_state().write(DOOR_STATE_OPENING);
            }
            return;
        }
        let angle = x(ratio).fmul_m(self.open_angle().read());
        self.angle().write(angle.to_f32());
        if !angle.fcom(x(ZERO.get())).test_parity(0x44) {
            self.ang_vel().write(0.0);
        }
    }

    /// Left in ST0 at register precision.
    #[hook(addr = 0x6F47E0, conv = thiscall, name = "CDoor::GetAngleOpenRatio", expect = "D9 01 D8 1D 50 8B 85 00", this = "CDoor")]
    pub fn get_angle_open_ratio(self) -> X87 {
        let open = self.open_angle().read();
        if !x(open).fcom(x(ZERO.get())).test_parity(0x44) {
            return x(ZERO.get());
        }
        x(self.angle().read()).fdiv_m(open)
    }

    /// Only AL is defined (AH = the FPU status word's high byte from `fnstsw ax`).
    #[hook(addr = 0x6F4800, conv = thiscall, name = "CDoor::IsClosed", expect = "D9 41 0C D9 41 04", this = "CDoor")]
    pub fn is_closed(self) -> u8 {
        u8::from(!x(self.closed_angle().read()).fcom(x(self.angle().read())).test_parity(0x44))
    }

    /// `|open angle| - 0.5 <= |angle|`, the 0.5 a double. Only AL is defined (AH = the FPU status word's
    /// high byte).
    #[hook(addr = 0x6F4820, conv = thiscall, name = "CDoor::IsFullyOpen", expect = "D9 41 0C D9 E1", this = "CDoor")]
    pub fn is_fully_open(self) -> u8 {
        let angle = fabs(self.angle().read());
        let open = fabs(self.open_angle().read());
        let half = X87::from_f64_exact(HALF_F64.get());
        u8::from(!open.fsub(half).fcom(angle).test_parity(0x41))
    }
}

#[hook]
impl BouncingPanel {
    #[hook(addr = 0x6F4910, conv = thiscall, name = "CBouncingPanel::ResetPanel", expect = "66 C7 01 FF FF", this = "CBouncingPanel")]
    pub fn reset_panel(self) {
        self.frame_id().write(0xFFFF);
    }

    /// The prologue's tail is in the .HOODLUM fragment at 0x401AA5; protection code at 0x401635 reads the
    /// entry bytes (0x6F4924) as a key (listed in sa-hook's keycells). The angle limit is copied as raw bits.
    #[hook(addr = 0x6F4920, conv = thiscall, name = "CBouncingPanel::SetPanel", expect = "83 EC 0C E9 7D D1 D0 FF", this = "CBouncingPanel")]
    pub fn set_panel(self, frame_id: u32, axis: u32, angle_limit: u32) {
        self.frame_id().write(frame_id as u16);
        self.axis().write(axis as u16);
        self.angle_limit().write(f32::from_bits(angle_limit));
        for v in [self.rotation(), self.pos()] {
            v.x().write(0.0);
            v.y().write(0.0);
            v.z().write(0.0);
        }
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_DOOR_OPEN,
    HOOK_DOOR_GET_ANGLE_OPEN_RATIO,
    HOOK_DOOR_IS_CLOSED,
    HOOK_DOOR_IS_FULLY_OPEN,
    HOOK_BOUNCING_PANEL_RESET_PANEL,
    HOOK_BOUNCING_PANEL_SET_PANEL,
];

/// This module's globals (replace with a `sa_core::globals! { list GLOBALS; ... }` block when it gets some).
pub const GLOBALS: &[sa_core::mem::GlobalDesc] = &[];

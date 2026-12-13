//! PORT-CAM: `CIdleCam` (0x9C bytes; `gIdleCam` at 0xB6FDA0). Ported from the 1.0 US bytes;
//! gta-reversed `IdleCam.cpp` and `docs/re/specs/CAM/CIdleCam.md` as reading aids.

use sa_core::abi::HookReg;
use sa_core::rdata;
use sa_core::mem::GPtr;
use sa_core::timer::{TIME_MS, TIME_STEP};
use sa_core::{hook, orig};

use crate::common::{Fpu, active_cam, ftol32, g, jne, rd, the_camera, wr, x, xi};
use crate::views::IdleCam;
use sa_core::view::View;
use crate::data::{IDLE_TICKER, LOOK_AT_PED_LOW_Z};
use sa_core::views::Entity;

sa_core::globals! {
    list GLOBALS;
    /// `gIdleCam` (CIdleCam)
    pub static G_IDLE_CAM @ 0xB6FDA0: [u8; 0x9C] = [0; 0x9C];
}

#[inline]
pub fn idle_cam() -> crate::views::IdleCam {
    G_IDLE_CAM.place()
}
/// Byte whose bit 0 `IdleCamGeneralProcess` clears (0xC0B184, outside CAM).
const FLAGS_C0B184: usize = 0xC0B184;

pub use sa_core::bindings::find_player_ped;
pub use sa_input::bindings::get_pad;
pub use crate::bindings::idle_set_target as set_target;
orig! {
    /// `CInterestingEvents::InvalidateNonVisibleEvents()` (0x6029C0)
    pub fn invalidate_non_visible_events(ie: GPtr<u8>) = thiscall 0x6029C0 => unported;
    /// `CInterestingEvents::GetInterestingEvent()` (0x6028A0)
    pub fn get_interesting_event(ie: GPtr<u8>) -> GPtr<u8> = thiscall 0x6028A0 => unported;
    /// `CInterestingEvents::InvalidateEvent(const TInterestingEvent*)` (0x602960)
    pub fn invalidate_event(ie: GPtr<u8>, ev: GPtr<u8>) = thiscall 0x602960 => unported;
}

#[hook]
impl IdleCam {
    /// `Init()`, returns `this`.
    #[hook(addr = 0x517760, conv = thiscall, name = "CIdleCam::CIdleCam", expect = "56 8B F1 E8 68 6F FF FF", this = "CIdleCam")]
    pub fn idle_cam_constructor(self) -> GPtr<u8> {
        self.init();
        self.ptr()
    }

    /// The tuning fields, ticker fields +0x90/+0x94 = 0, `Reset(false)`.
    #[hook(addr = 0x50E6D0, conv = thiscall, name = "CIdleCam::Init", expect = "B8 00 00 70 41", this = "CIdleCam")]
    pub fn init(self) {
        for (o, v) in [
            (0x48, 0x4170_0000),
            (0x68, 0x4170_0000),
            (0x14, 0x44FA_0000),
            (0x28, 0x47AF_C800),
            (0x40, 0x453B_8000),
            (0x44, 0x4080_0000),
            (0x4C, 0x42A0_0000),
            (0x88, 0x3F80_0000),
            (0x8C, 0x453B_8000),
            (0x6C, 0x428C_0000),
            (0x74, 0x447A_0000),
            (0x50, 0xE),
            (0x7C, 0x463B_8000),
            (0x38, 0x459C_4000),
            (0x84, 0x4000_0000),
            (0x90, 0),
            (0x94, 0),
        ] {
            wr::<u32>(self.ptr(), o, v);
        }
        self.reset(0);
    }

    /// Positions/angles cleared, the -1.0 markers, +0 = 0, +0x58 = 3, +0x70 = 70.0, +0x24 = 1.0; with
    /// `resetControls` (byte != 0) pad 0's `LastTimeTouched` (+0x120) = `CTimer::m_snTimeInMilliseconds`
    /// (read before `GetPad`).
    #[hook(addr = 0x50A160, conv = thiscall, name = "CIdleCam::Reset", expect = "83 EC 0C 33 D2", this = "CIdleCam")]
    pub fn reset(self, reset_controls: u8) {
        for o in [4, 8, 0xC, 0x18, 0x1C, 0x20] {
            wr::<u32>(self.ptr(), o, 0);
        }
        for o in [0x10, 0x2C, 0x34, 0x5C, 0x60, 0x64, 0x3C, 0x80] {
            wr::<u32>(self.ptr(), o, 0xBF80_0000);
        }
        self.target().write(None);
        wr::<u32>(self.ptr(), 0x58, 3);
        self.force_a_zoom_out().write(false);
        self.cur_fov().write(f32::from_bits(0x428C_0000));
        self.target_los_counter().write(0);
        self.has_zoomed_in().write(false);
        self.slerp_time().write(f32::from_bits(0x3F80_0000));
        if reset_controls != 0 {
            let t = TIME_MS.get();
            wr(get_pad(0), 0x120, t);
        }
    }

    /// `(float)ticker (+0x94) <= +0x28` (or NaN) clears bit 0 of 0xC0B184; an active camera mode other than
    /// 4 (FOLLOW_PED) clears it too and zeroes `gIdleCam`'s ticker (0xB6FE34, by address, not through
    /// `this`).
    #[hook(addr = 0x50E690, conv = thiscall, name = "CIdleCam::IdleCamGeneralProcess", expect = "DB 81 94 00 00 00", this = "CIdleCam")]
    pub fn idle_cam_general_process(self) {
        let fl = g::<u8>(FLAGS_C0B184);
        if jne(xi(self.idle_ticker_frames().read()), x(self.time_controls_idle_for_idle_to_kick_in().read()), 0x41) {
            fl.write(fl.read() & 0xFE);
        }
        if rd::<u16>((active_cam(the_camera())).ptr(), 0xC) != 4 {
            fl.write(fl.read() & 0xFE);
            IDLE_TICKER.set(0);
        }
    }

    /// `SetTarget(FindPlayerPed(-1))`, +0x78 = 1.
    #[hook(addr = 0x50EB50, conv = thiscall, name = "CIdleCam::SetTargetPlayer", expect = "56 6A FF 8B F1", this = "CIdleCam")]
    pub fn set_target_player(self) {
        set_target(self.ptr(), find_player_ped(-1));
        self.force_a_zoom_out().write(true);
    }

    /// `ret 8`; `this` unused. `out` = the target's position (matrix +0x30, else placement +4); a ped (type
    /// bits 3) in state +0x598 == 0x16 or 5 gets `out.z = [0x8CCC8C] + out.z`, any other ped `out.z = out.z
    /// + 0.5` (0x858B8C).
    #[hook(addr = 0x50EAE0, conv = thiscall, name = "CIdleCam::GetLookAtPositionOnTarget", expect = "8B 4C 24 04 8B 41 14", this = "CIdleCam")]
    pub fn get_look_at_position_on_target(self, target: GPtr<u8>, out: GPtr<u8>) {
        let entity = Entity::from(target);
        let m: GPtr<u8> = rd(target, 0x14);
        let p = if m.is_null() {
            target.byte_add(4)
        } else {
            m.byte_add(0x30)
        };
        for o in [0, 4, 8] {
            wr::<u32>(out, o, rd::<u32>(p, o));
        }
        if entity.info().kind().get() != 3 {
            return;
        }
        let st: i32 = rd(target, 0x598);
        let mut f = Fpu::new();
        if st == 0x16 || st == 5 {
            f.fld(LOOK_AT_PED_LOW_Z.get());
            f.fadd_m(rd(out, 8));
        } else {
            f.fld(rd(out, 8));
            f.fadd_m(rdata::HALF.get());
        }
        wr(out, 8, f.fstp());
    }

    /// Pad 0's `LastTimeTouched` unchanged since +0x90: ticker +0x94 += `_ftol(timeStep * 0.02 * 1000)`
    /// (0x858B38, 0x858C4C); else +0x90 = it (a second `GetPad(0)`), ticker 0.
    #[hook(addr = 0x50A200, conv = thiscall, name = "CIdleCam::ProcessIdleCamTicker", expect = "56 6A 00 8B F1", this = "CIdleCam")]
    pub fn process_idle_cam_ticker(self) {
        let touched: u32 = rd(get_pad(0), 0x120);
        if (self.last_time_pad_touched().read() as u32) == touched {
            let n = ftol32(x(TIME_STEP.get()).fmul_m(rdata::ONE_FIFTIETH.get()).fmul_m(rdata::THOUSAND.get()));
            self.idle_ticker_frames().write(self.idle_ticker_frames().read().wrapping_add(n));
            return;
        }
        let t: u32 = rd(get_pad(0), 0x120);
        self.last_time_pad_touched().write(t as i32);
        self.idle_ticker_frames().write(0);
    }
}

/// `g_InterestingEvents` (0xC0B058).
const INTERESTING_EVENTS: usize = 0xC0B058;

#[hook]
impl IdleCam {
    /// , from the bytes: gta-reversed calls `SetTargetPlayer()` where the bytes inline other sequences
    /// (`m_nForceAZoomOut` (+0x78) = 1 around `SetTarget(FindPlayerPed())`, and the null-target case stores
    /// the entry's `FindPlayerPed` result into `m_Target` first). `dt = (float)(uint32)now -
    /// m_TimeLastTargetSelected (+0x34)`, divided by +0x84 unless zoomed out (+0x58 == 3) or the LOS
    /// counter (+0x54) is positive; the first test uses the register value, the later one the stored f32.
    #[hook(addr = 0x517870, conv = thiscall, name = "CIdleCam::ProcessTargetSelection", expect = "83 EC 08 53 56 57 6A FF", this = "CIdleCam")]
    pub fn process_target_selection(self) {
        let ped = find_player_ped(-1);
        let now = TIME_MS.get();
        let mut d = xi(now as i32);
        if (now as i32) < 0 {
            d = d.fadd_m(rdata::TWO_TO_THE_32.get());
        }
        d = d.fsub_m(self.time_last_target_selected().read());
        if rd::<i32>(self.ptr(), 0x58) != 3 && self.target_los_counter().read() <= 0 {
            d = d.fdiv_m(self.increase_minimum_time_factor_for_zoomed_in().read());
        }
        let d32 = d.to_f32();
        let target = || self.target().get();
        let ie = GPtr::<u8>::from_addr(INTERESTING_EVENTS);
        if !jne(d, x(self.time_minimum_to_look_at_something().read()), 0x41) {
            invalidate_non_visible_events(ie);
            let ev = get_interesting_event(ie);
            if ev.is_null() {
                let t = target();
                let valid = !t.is_null() && self.is_target_valid(t.ptr()) != 0;
                if !valid && target() != ped {
                    if rd::<i32>(self.ptr(), 0x58) == 3 {
                        self.set_target_player();
                    } else {
                        self.force_a_zoom_out().write(true);
                    }
                }
            } else {
                let e = rd::<GPtr<u8>>(ev, 8);
                if target() == e {
                    if self.is_target_valid(e) == 0 {
                        invalidate_event(ie, ev);
                    }
                } else if self.is_target_valid(e) != 0 {
                    if rd::<i32>(self.ptr(), 0x58) == 3 {
                        set_target(self.ptr(), e);
                    } else {
                        self.force_a_zoom_out().write(true);
                    }
                }
            }
        }
        if target().is_null() {
            self.force_a_zoom_out().write(true);
            self.target().set(ped.into());
            set_target(self.ptr(), find_player_ped(-1));
            self.force_a_zoom_out().write(true);
        }
        if self.is_target_valid((target()).ptr()) == 0 && !jne(x(d32), x(self.time_minimum_to_look_at_something().read()), 0x41) {
            if rd::<i32>(self.ptr(), 0x58) == 3 {
                set_target(self.ptr(), find_player_ped(-1));
            }
            self.force_a_zoom_out().write(true);
            if self.target_los_counter().read() > 0 {
                set_target(self.ptr(), find_player_ped(-1));
                self.force_a_zoom_out().write(true);
            }
        }
        if self.target_los_counter().read() > self.target_los_framesto_reject().read() {
            set_target(self.ptr(), find_player_ped(-1));
            self.force_a_zoom_out().write(true);
        }
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_IDLE_CAM_IDLE_CAM_CONSTRUCTOR,
    HOOK_IDLE_CAM_INIT,
    HOOK_IDLE_CAM_RESET,
    HOOK_IDLE_CAM_IDLE_CAM_GENERAL_PROCESS,
    HOOK_IDLE_CAM_SET_TARGET_PLAYER,
    HOOK_IDLE_CAM_GET_LOOK_AT_POSITION_ON_TARGET,
    HOOK_IDLE_CAM_PROCESS_IDLE_CAM_TICKER,
    HOOK_IDLE_CAM_PROCESS_TARGET_SELECTION,
];

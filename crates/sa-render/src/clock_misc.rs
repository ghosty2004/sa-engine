//! `CClock::Initialise`, `GetGameClockMinutesUntil`, `StoreClock`, `RestoreClock`, `OffsetClockByADay`
//! (STD-6, batch `std6-render-1`). Ported from the 1.0 US bytes (0x52CD90..0x52D145).

use sa_core::abi::HookReg;
use sa_core::hook;

use sa_core::field::g;
use sa_core::light::CLOCK_HOURS;
use sa_core::light::CLOCK_MINUTES;
use sa_core::light::CLOCK_SECONDS;
pub use sa_core::shared_globals::LAST_TICK;
pub use sa_core::shared_globals::MS_PER_MINUTE;
pub use sa_core::shared_globals::MONTH;
pub use sa_core::shared_globals::DAY;
pub use sa_core::shared_globals::WEEKDAY;
pub use sa_core::shared_globals::STORED_CLOCK_MONTHS;
pub use sa_core::shared_globals::STORED_CLOCK_DAYS;
pub use sa_core::shared_globals::STORED_CLOCK_HOURS;
pub use sa_core::shared_globals::STORED_CLOCK_MINUTES;
use sa_core::save::CLOCK_HAS_BEEN_STORED;

sa_core::globals! {
    list GLOBALS;
    pub static STORED_CLOCK_SECONDS @ 0xB70148: u16 = 0;
}


/// `CTimer::m_snTimeInMilliseconds`; the days per month (.data, 1-based by month).
const TIME_MS: usize = 0xB7CB84;
const DAYS_IN_MONTH: usize = 0x8CCF23;

/// `CClock::Initialise(msPerMinute)` (0x52CD90): 1 January, 12:00:00, last tick = now, nothing stored,
/// weekday 4.
#[hook(addr = 0x52CD90, conv = cdecl, name = "CClock::Initialise", expect = "8B 44 24 04 8B 0D 84 CB B7 00",
       route = "L1-pure", hazards = "none", recs = "new-game")]
pub fn clock_initialise(ms_per_minute: u32) {
    let now = g::<u32>(TIME_MS).read();
    MS_PER_MINUTE.set(ms_per_minute);
    MONTH.set(1);
    DAY.set(1);
    LAST_TICK.set(now);
    CLOCK_HOURS.set(0xC);
    CLOCK_MINUTES.set(0);
    CLOCK_SECONDS.set(0);
    CLOCK_HAS_BEEN_STORED.set(0);
    WEEKDAY.set(4);
}

/// `CClock::GetGameClockMinutesUntil(hours, minutes)` (0x52CEB0): minutes from now until hh:mm,
/// wrapping over midnight (an earlier time adds 1440).
#[hook(addr = 0x52CEB0, conv = cdecl, name = "CClock::GetGameClockMinutesUntil", expect = "0F B6 0D 53 01 B7 00",
       route = "L1-pure", hazards = "none")]
pub fn get_game_clock_minutes_until(hours: u32, minutes: u32) -> u32 {
    let now = CLOCK_HOURS.get() as u32 * 60 + CLOCK_MINUTES.get() as u32;
    let mut t = (hours & 0xFF) * 60 + (minutes & 0xFF);
    if t < now {
        t += 0x5A0;
    }
    t.wrapping_sub(now)
}

/// `CClock::StoreClock()` (0x52D020): month, day, hours, minutes, seconds saved (0xB7014D..0xB70148),
/// stored flag set.
#[hook(addr = 0x52D020, conv = cdecl, name = "CClock::StoreClock", expect = "A0 55 01 B7 00 8A 0D 54 01 B7 00",
       route = "L1-pure", hazards = "none")]
pub fn store_clock() {
    STORED_CLOCK_MONTHS.set(MONTH.get());
    STORED_CLOCK_DAYS.set(DAY.get());
    STORED_CLOCK_HOURS.set(CLOCK_HOURS.get());
    STORED_CLOCK_MINUTES.set(CLOCK_MINUTES.get());
    STORED_CLOCK_SECONDS.set(CLOCK_SECONDS.get());
    CLOCK_HAS_BEEN_STORED.set(1);
}

/// `CClock::RestoreClock()` (0x52D070): the saved values back.
#[hook(addr = 0x52D070, conv = cdecl, name = "CClock::RestoreClock", expect = "A0 4D 01 B7 00 8A 0D 4C 01 B7 00",
       route = "L1-pure", hazards = "none")]
pub fn restore_clock() {
    MONTH.set(STORED_CLOCK_MONTHS.get());
    DAY.set(STORED_CLOCK_DAYS.get());
    CLOCK_HOURS.set(STORED_CLOCK_HOURS.get());
    CLOCK_MINUTES.set(STORED_CLOCK_MINUTES.get());
    CLOCK_SECONDS.set(STORED_CLOCK_SECONDS.get());
}

/// `CClock::OffsetClockByADay(forward)` (0x52D0B0): one day forward (day past the month's length ->
/// day 1 of the next month, month past 12 -> 1; weekday past 7 -> 1) or back (day 0 -> the previous
/// month's last day, month 0 -> 12; weekday 0 -> 7).
#[hook(addr = 0x52D0B0, conv = cdecl, name = "CClock::OffsetClockByADay", expect = "8B 44 24 04 85 C0 74 54",
       route = "L1-pure", hazards = "none")]
pub fn offset_clock_by_a_day(forward: u32) {
    if forward != 0 {
        let month = MONTH.get();
        let day = DAY.get().wrapping_add(1);
        DAY.set(day);
        if day > g::<u8>(DAYS_IN_MONTH + month as usize).read() {
            DAY.set(1);
            let m = month.wrapping_add(1);
            MONTH.set(m);
            if m > 0xC {
                MONTH.set(1);
            }
        }
        let wd = WEEKDAY.get().wrapping_add(1);
        WEEKDAY.set(wd);
        if wd > 7 {
            WEEKDAY.set(1);
        }
    } else {
        let day = DAY.get().wrapping_sub(1);
        DAY.set(day);
        if day == 0 {
            let mut m = MONTH.get().wrapping_sub(1);
            MONTH.set(m);
            if m == 0 {
                m = 0xC;
                MONTH.set(m);
            }
            DAY.set(g::<u8>(DAYS_IN_MONTH + m as usize).read());
        }
        let wd = WEEKDAY.get().wrapping_sub(1);
        WEEKDAY.set(wd);
        if wd == 0 {
            WEEKDAY.set(7);
        }
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[
    HOOK_CLOCK_INITIALISE,
    HOOK_GET_GAME_CLOCK_MINUTES_UNTIL,
    HOOK_STORE_CLOCK,
    HOOK_RESTORE_CLOCK,
    HOOK_OFFSET_CLOCK_BY_A_DAY,
];

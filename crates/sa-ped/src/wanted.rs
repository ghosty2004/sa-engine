//! The wanted level: crimes queue, are reported, raise the chaos level, and the chaos level decides the
//! stars and how hard the police pursue. Ported from the 1.0 US bytes (gta-reversed `Wanted.cpp` and
//! `Crime.cpp`, `docs/re/specs/PED/CWanted.deviations.md` as reading aids).

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::pool::{PED_POOL, VEHICLE_POOL};
use sa_core::timer::TIME_MS;
use sa_core::view::{OrNull, View};
use sa_core::views::Vector;
use sa_core::{hook, orig};
use sa_pop::misc::DARKEL_STATUS;
use sa_world::views::{Ped, PedFlags, Vehicle, VehicleFlags, VehicleKind};
use sa_world::world::cheat::{self, NEVER_WANTED};
use sa_world::world::common::WEATHER_REGION;

use crate::common::*;
use crate::players::player_in_focus;
use crate::views::{AePoliceScannerAudioEntity, CopPed, CrimeBeingQd, PlayerPed, Wanted, WantedFlags};

sa_core::globals! {
    list GLOBALS;
    pub static MAXIMUM_WANTED_LEVEL @ 0x8CDEE4: i32 = 6;
    pub static MAXIMUM_CHAOS_LEVEL @ 0x8CDEE8: i32 = 0x23F0;
    pub static USE_NEWS_HELI @ 0xB7CB8C: u8 = 0;
}

/// Any of these keeps the police away (cut-scenes, garages), and with it the helicopters and road blocks.
const BACK_OFF: WantedFlags = WantedFlags::POLICE_BACK_OFF
    .union(WantedFlags::POLICE_BACK_OFF_GARAGE)
    .union(WantedFlags::EVERYBODY_BACK_OFF);

/// The ped type of a cop.
const PED_TYPE_COP: i32 = 6;
const MODEL_ENFORCER: u16 = 0x1F1;
const STATUS_WRECKED: u8 = 4;
const STATUS_BLOWN_UP: u8 = 5;
const STAT_HIGHEST_WANTED_LEVEL_GAINED: u32 = 0x83;
const STAT_WANTED_LEVELS_LOST: u32 = 0x84;
const STAT_LONGEST_CHASE_TIME: u32 = 0x33;
const STAT_LAST_CHASE_TIME: u16 = 0x34;
const POLICE_SCANNER_WANTED_LEVEL_UP: i32 = 0xA4;
const CRIME_ATTACK_PED: i32 = 2;
const CRIME_SHOOT_COP: i32 = 3;
const CRIME_KILL_COP: i32 = 5;
const CRIME_DESTROY_COP_CAR: i32 = 0x13;

/// The loop `ClearQdCrimes` jumps into through the `.HOODLUM` chunk 0x404CD2 with EAX = the first queued
/// crime and ECX = 16; it clears only the type of each. A count of 0 runs 2^32 times (`dec ecx; jne`).
#[hook(addr = 0x561FF0, conv = reg("args = eax ecx"), name = "FUN_00561ff0", expect = "C7 00 00 00 00 00 83 C0 1C",
       unverified = "regconv-ped-1-r", route = "L2", hazards = "none", recs = "police-gang",
       note = "register convention EAX/ECX (HARNESS-5); its entry is also the loop head (`jne 0x561FF0`)")]
pub fn clear_crimes_being_qd(first: CrimeBeingQd, count: u32) {
    let mut crime = first;
    let mut left = count;
    loop {
        crime.crime_type().write(0);
        crime = crime.offset(1);
        left = left.wrapping_sub(1);
        if left == 0 {
            break;
        }
    }
}

pub use sa_pop::bindings::gang_war_fighting_going_on;
orig! {
    impl AePoliceScannerAudioEntity {
        pub fn add_audio_event(self, event: i32, crime: i32, coors: Vector) = thiscall 0x4E71E0 => unported;
    }
}

/// `(p - q)` per component, then `sqrt((dz*dz + dy*dy) + dx*dx)` in the original's x87 order.
fn dist3_zyx(p: [f32; 3], q: [f32; 3]) -> X87 {
    let dx = x(p[0]).fsub_m(q[0]);
    let dy = x(p[1]).fsub_m(q[1]);
    let dz = x(p[2]).fsub_m(q[2]);
    dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx))
}

/// `(dz*dz + dx*dx) + dy*dy`, the order `IsClosestCop` sums in.
fn dist2_zxy(p: [f32; 3], q: [f32; 3]) -> X87 {
    let dx = x(p[0]).fsub_m(q[0]);
    let dy = x(p[1]).fsub_m(q[1]);
    let dz = x(p[2]).fsub_m(q[2]);
    dz.fmul(dz).fadd(dx.fmul(dx)).fadd(dy.fmul(dy))
}

/// The local player's position, read through `FindPlayerPed` without a null test, as the original.
fn player_position() -> [f32; 3] {
    vec3(ent_pos(find_player_ped(-1).into()))
}

#[hook(addr = 0x531FC0, conv = cdecl, name = "CCrime::FindImmediateDetectionRange", preserve = "ecx", expect = "8B 44 24 04 83 C0 F4")]
pub fn find_immediate_detection_range(ty: i32) -> X87 {
    // the switch's byte table at 0x531FFC, indexed by type - 0xC: 0 → 60, 1 → 30, 2 → 14
    const TABLE: [u8; 9] = [0, 2, 2, 2, 0, 0, 2, 2, 1];
    let i = ty.wrapping_sub(0xC) as u32;
    let v = if i > 8 {
        14.0
    } else {
        match TABLE[i as usize] {
            0 => 60.0,
            1 => 30.0,
            _ => 14.0,
        }
    };
    x(v)
}

#[hook]
impl Wanted {
    #[hook(addr = 0x561C70, conv = cdecl, name = "CWanted::InitialiseStaticVariables", expect = "C7 05 E4 DE 8C 00 06 00 00 00")]
    pub fn initialise_static_variables() {
        MAXIMUM_WANTED_LEVEL.set(6);
        MAXIMUM_CHAOS_LEVEL.set(0x23F0);
        USE_NEWS_HELI.set(0);
    }

    /// Levels outside 0..=6 leave both maxima as they are.
    #[hook(addr = 0x561E70, conv = cdecl, name = "CWanted::SetMaximumWantedLevel", preserve = "ecx", expect = "8B 44 24 04 83 F8 06")]
    pub fn set_maximum_wanted_level(level: i32) {
        let (level, chaos) = match level {
            0 => (0, 0),
            1 => (1, 0x73),
            2 => (2, 0x16D),
            3 => (3, 0x36B),
            4 => (4, 0x708),
            5 => (5, 0xDAC),
            6 => (6, 0x1AF4),
            _ => return,
        };
        MAXIMUM_WANTED_LEVEL.set(level);
        MAXIMUM_CHAOS_LEVEL.set(chaos);
    }

    #[hook(addr = 0x561F30, conv = thiscall, name = "CWanted::AreMiamiViceRequired", expect = "8B 51 2C 33 C0", this = "CWanted")]
    pub fn are_miami_vice_required(self) -> u32 {
        (self.level().read() >= 3) as u32
    }

    fn level_or_flag(self, level: i32, flag: WantedFlags) -> u32 {
        (self.level().read() == level || self.flags().read().intersects(flag)) as u32
    }

    #[hook(addr = 0x561F40, conv = thiscall, name = "CWanted::AreSwatRequired", expect = "83 79 2C 04 74 09", this = "CWanted")]
    pub fn are_swat_required(self) -> u32 {
        self.level_or_flag(4, WantedFlags::SWAT_REQUIRED)
    }

    #[hook(addr = 0x561F60, conv = thiscall, name = "CWanted::AreFbiRequired", expect = "83 79 2C 05 74 09", this = "CWanted")]
    pub fn are_fbi_required(self) -> u32 {
        self.level_or_flag(5, WantedFlags::FBI_REQUIRED)
    }

    #[hook(addr = 0x561F80, conv = thiscall, name = "CWanted::AreArmyRequired", expect = "83 79 2C 06 74 09", this = "CWanted")]
    pub fn are_army_required(self) -> u32 {
        self.level_or_flag(6, WantedFlags::ARMY_REQUIRED)
    }

    #[hook(addr = 0x561FA0, conv = thiscall, name = "CWanted::NumOfHelisRequired", expect = "F6 41 1E 07 74 03", this = "CWanted")]
    pub fn num_of_helis_required(self) -> u32 {
        if self.flags().read().intersects(BACK_OFF) {
            return 0;
        }
        match self.level().read() {
            3 => 1,
            4..=6 => 2,
            _ => 0,
        }
    }

    /// A crime already queued for the same ped answers whether it was reported (and is marked reported when
    /// `reported` is set); a new one takes the first free entry. Returns 0 when the queue is full.
    #[hook(addr = 0x562000, conv = thiscall, name = "CWanted::AddCrimeToQ", expect = "53 56 8B 74 24 10", this = "CWanted")]
    pub fn add_crime_to_q(self, ty: i32, ped: GPtr<u8>, coors: Vector, reported: u8, dont_care: u8) -> u8 {
        let queue = self.queued_crimes();
        for i in 0..16 {
            let crime = queue.at(i);
            if crime.crime_type().read() == ty && crime.ped().read() == ped {
                if crime.already_reported().read() {
                    return 1;
                }
                if reported != 0 {
                    crime.already_reported().write_raw(reported);
                }
                return 0;
            }
        }
        for i in 0..16 {
            let crime = queue.at(i);
            if crime.crime_type().read() == 0 {
                crime.ped().write(ped);
                crime.crime_type().write(ty);
                crime.coors().copy_from(coors);
                crime.start_time().write(TIME_MS.get());
                crime.already_reported().write_raw(reported);
                crime.police_dont_really_care().write_raw(dont_care);
                return 0;
            }
        }
        0
    }

    /// The static helper on a pursuit list `cops` and its count.
    #[hook(addr = 0x562300, conv = cdecl, name = "CWanted::RemovePursuitCop-func", expect = "8B 4C 24 08 8B 54 24 04")]
    pub fn remove_pursuit_cop_from_list(cop: GPtr<u8>, cops: GPtr<GPtr<u8>>, count: GPtr<u8>) {
        for i in 0..10 {
            if cops.wrapping_index(i).read() == cop {
                cops.wrapping_index(i).write(GPtr::NULL);
                count.write(count.read().wrapping_sub(1));
                return;
            }
        }
    }

    #[hook(addr = 0x562330, conv = thiscall, name = "CWanted::IsInPursuit", expect = "8B 54 24 04 33 C0", this = "CWanted")]
    pub fn is_in_pursuit(self, cop: GPtr<u8>) -> u8 {
        self.cops_in_pursuit().iter().any(|slot| slot.get() == cop) as u8
    }

    /// Every named flag is cleared; the two unnamed top bits of the flag byte survive.
    #[hook(addr = 0x562390, conv = thiscall, name = "CWanted::Initialise", expect = "8B D1 8A 42 1E", this = "CWanted")]
    pub fn initialise(self) {
        self.flags().update(|f| f.difference(WantedFlags::all()));
        self.chaos_level().write(0);
        self.chaos_level_before_parole().write(0);
        self.last_time_wanted_decreased().write(0);
        self.last_time_wanted_level_changed().write(0);
        self.time_of_parole().write(0);
        self.num_cops_in_pursuit().write(0);
        self.max_cops_in_pursuit().write(0);
        self.max_cop_cars_in_pursuit().write(0);
        self.chance_on_road_block().write(0);
        self.multiplier().write(1.0);
        self.chase_time_counting().write(false);
        self.stored_back_off().write(false);
        self.level().write(0);
        self.level_before_parole().write(0);
        self.cops_beating_suspect().write(0);
        for slot in self.cops_in_pursuit().iter() {
            slot.write(None);
        }
        for crime in self.queued_crimes().iter() {
            crime.crime_type().write(0);
        }
    }

    #[hook(addr = 0x562C10, conv = thiscall, name = "CWanted::RemovePursuitCop-method", expect = "8B 54 24 04 33 C0", this = "CWanted")]
    pub fn remove_pursuit_cop(self, cop: GPtr<u8>) {
        self.remove_from_pursuit(cop);
    }

    /// The news helicopter joins when the local player's wanted level needs no police helicopter
    /// (`NumOfHelisRequired`, inlined).
    #[hook(addr = 0x562360, conv = cdecl, name = "CWanted::UpdateEachFrame", expect = "6A FF E8 C9 BE 00 00")]
    pub fn update_each_frame() {
        let wanted = find_player_wanted(-1).or_null();
        let police_helis = !wanted.flags().read().intersects(BACK_OFF) && matches!(wanted.level().read(), 3..=6);
        if !police_helis {
            USE_NEWS_HELI.set(1);
        }
    }

    #[hook(addr = 0x562400, conv = thiscall, name = "CWanted::Reset", expect = "E9 8B FF FF FF 90", this = "CWanted")]
    pub fn reset(self) {
        self.initialise();
    }

    #[hook(addr = 0x562410, conv = thiscall, name = "CWanted::RegisterCrime", expect = "8B 44 24 10 8B 54 24 08", this = "CWanted")]
    pub fn register_crime(self, ty: i32, coors: Vector, ped: GPtr<u8>, dont_care: u8) {
        self.add_crime_to_q(ty, ped, coors, 0, dont_care);
    }

    /// Reported at once unless the same crime was queued and reported already.
    #[hook(addr = 0x562430, conv = thiscall, name = "CWanted::RegisterCrime_Immediately", expect = "8B 44 24 0C 53", this = "CWanted")]
    pub fn register_crime_immediately(self, ty: i32, coors: Vector, ped: GPtr<u8>, dont_care: u8) {
        if self.add_crime_to_q(ty, ped, coors, 1, dont_care) == 0 {
            self.report_crime_now(ty, coors, dont_care);
        }
    }

    /// Live cops and law-enforcement vehicles (other than the player's, not wrecked) within `radius`; a NaN
    /// distance does not count. Both pools are walked from the last slot down.
    #[hook(addr = 0x5625F0, conv = cdecl, name = "CWanted::WorkOutPolicePresence", expect = "51 53 8B 1D 90 44 B7 00")]
    pub fn work_out_police_presence(px: f32, py: f32, pz: f32, radius: f32) -> i32 {
        let centre = [px, py, pz];
        let within = |entity: GPtr<u8>| {
            let distance = dist3_zyx(centre, vec3(ent_pos(entity))).fsqrt();
            !distance.fcom(x(radius)).test_parity(5)
        };
        let mut count = 0i32;
        let peds = PED_POOL.get().cast::<u8>();
        let mut i = pool_size(peds);
        while i != 0 {
            i -= 1;
            if (pool_flag(peds, i as u32) as i8) < 0 {
                continue;
            }
            let ped = Ped::from(pool_slot(peds, i as u32, PED_SLOT));
            if ped.is_null() || ped.ped_type().read() != PED_TYPE_COP || ped_is_alive(ped.into()) == 0 {
                continue;
            }
            if within(ped.into()) {
                count += 1;
            }
        }
        let vehicles = VEHICLE_POOL.get().cast::<u8>();
        let mut i = pool_size(vehicles);
        while i != 0 {
            i -= 1;
            if (pool_flag(vehicles, i as u32) as i8) < 0 {
                continue;
            }
            let vehicle = Vehicle::from(pool_slot(vehicles, i as u32, VEHICLE_SLOT));
            if vehicle.is_null() {
                continue;
            }
            if !vehicle.vehicle_flags().read().contains(VehicleFlags::IS_LAW_ENFORCER) && vehicle.model_index().read() != MODEL_ENFORCER {
                continue;
            }
            if find_player_vehicle(-1, 0) == vehicle.ptr() {
                continue;
            }
            let status = vehicle.info().status().get();
            if status == STATUS_WRECKED || status == STATUS_BLOWN_UP {
                continue;
            }
            if within(vehicle.into()) {
                count += 1;
            }
        }
        count
    }

    /// The `count` pursuit cops closest to the local player (squared distance as f32, strictly closer wins, the
    /// first on a tie, NaN never), taken one after the other; true when `ped` is among them. Counts above 10
    /// overrun the original's stack arrays, which is not modelled.
    #[hook(addr = 0x5627D0, conv = thiscall, name = "CWanted::IsClosestCop", expect = "8B 81 F4 01 00 00", this = "CWanted")]
    pub fn is_closest_cop(self, ped: GPtr<u8>, count: i32) -> u8 {
        let mut cops = [GPtr::<u8>::NULL; 10];
        let mut n = 0usize;
        for slot in self.cops_in_pursuit().iter() {
            if let Some(cop) = slot.read() {
                cops[n] = cop.into();
                n += 1;
            }
        }
        let mut distances = [f32::MAX; 10];
        let mut closest = [GPtr::<u8>::NULL; 10];
        let player = player_position();
        for i in 0..n {
            distances[i] = dist2_zxy(player, vec3(ent_pos(cops[i]))).to_f32();
        }
        let count = count.clamp(0, 10) as usize;
        for slot in closest.iter_mut().take(count) {
            let mut best = x(f32::MAX);
            let mut index: i32 = -1;
            for (j, d) in distances.iter().enumerate().take(n) {
                if best.fcom(x(*d)) == sa_math::x87::Cmp::Greater {
                    best = x(*d);
                    index = j as i32;
                }
            }
            if index != -1 {
                *slot = cops[index as usize];
                cops[index as usize] = GPtr::NULL;
                distances[index as usize] = f32::MAX;
            }
        }
        closest.iter().take(count).any(|c| *c == ped) as u8
    }

    /// The pursuit cop farthest from the local player, and farther than `cop` (squared distances in x87; the
    /// bar starts at `cop`'s distance stored as f32, or 1.0 below that or without `cop`). A dead cop on the
    /// list is the answer at once.
    #[hook(addr = 0x562B00, conv = cdecl, name = "CWanted::ComputePursuitCopToDisplace", expect = "51 8B 44 24 08")]
    pub fn compute_pursuit_cop_to_displace(cop: GPtr<u8>, cops: GPtr<GPtr<u8>>) -> GPtr<u8> {
        let mut bar: f32 = 1.0;
        if !cop.is_null() {
            let cop_pos = vec3(ent_pos(cop));
            bar = dist3_zyx(player_position(), cop_pos).to_f32();
            if !x(bar).fcom(x(1.0)).test_parity(5) {
                bar = 1.0;
            }
        }
        let mut farthest = GPtr::NULL;
        for i in 0..10 {
            let other = cops.wrapping_index(i).read();
            if other.is_null() {
                continue;
            }
            if ped_is_alive(other) == 0 {
                return cops.wrapping_index(i).read();
            }
            let other = cops.wrapping_index(i).read();
            let other_pos = vec3(ent_pos(other));
            let d = dist3_zyx(player_position(), other_pos);
            if !d.fcom(x(bar)).test_any(0x41) {
                farthest = cops.wrapping_index(i).read();
                bar = d.to_f32();
            }
        }
        farthest
    }

    /// The pursuit list as the original's static helpers see it: a pointer to the ten slots.
    fn pursuit_list(self) -> GPtr<GPtr<u8>> {
        self.cops_in_pursuit().ptr().cast()
    }

    /// `RemovePursuitCop` as the original inlines it.
    fn remove_from_pursuit(self, cop: GPtr<u8>) {
        for slot in self.cops_in_pursuit().iter() {
            if slot.get() == cop {
                slot.write(None);
                self.num_cops_in_pursuit().update(|n| n.wrapping_sub(1));
                break;
            }
        }
    }

    #[hook(addr = 0x562C40, conv = thiscall, name = "CWanted::RemoveExcessPursuitCops", expect = "57 8B F9 8A 47 18", this = "CWanted")]
    pub fn remove_excess_pursuit_cops(self) {
        if self.num_cops_in_pursuit().read() <= self.max_cops_in_pursuit().read() {
            return;
        }
        let cops = self.pursuit_list();
        loop {
            let displaced = Wanted::compute_pursuit_cop_to_displace(GPtr::NULL, cops);
            self.remove_from_pursuit(displaced);
            if self.num_cops_in_pursuit().read() <= self.max_cops_in_pursuit().read() {
                return;
            }
        }
    }

    /// False for a maximum of 0; while the list is full, the cop to displace leaves it (none: false).
    #[hook(addr = 0x562F60, conv = cdecl, name = "CWanted::CanCopJoinPursuit-func", expect = "53 8A 5C 24 0C")]
    pub fn can_cop_join_pursuit_list(cop: GPtr<u8>, max: u32, cops: GPtr<GPtr<u8>>, count: GPtr<u8>) -> u8 {
        let max = max as u8;
        if max == 0 {
            return 0;
        }
        while count.read() >= max {
            let displaced = Wanted::compute_pursuit_cop_to_displace(cop, cops);
            if displaced.is_null() {
                return 0;
            }
            Wanted::remove_pursuit_cop_from_list(displaced, cops, count);
        }
        1
    }

    /// Asks the static helper on copies of the list and the count, so nothing leaves the pursuit here.
    #[hook(addr = 0x562FB0, conv = thiscall, name = "CWanted::CanCopJoinPursuit-method", expect = "8A 41 1E 83 EC 30", this = "CWanted")]
    pub fn can_cop_join_pursuit(self, cop: GPtr<u8>) -> u8 {
        if self.flags().read().intersects(BACK_OFF) {
            return 0;
        }
        let mut copy = [GPtr::<u8>::NULL; 10];
        for (i, s) in copy.iter_mut().enumerate() {
            *s = self.cops_in_pursuit().at(i).get().into();
        }
        let mut count = [self.num_cops_in_pursuit().read()];
        let max = self.max_cops_in_pursuit().read();
        Wanted::can_cop_join_pursuit_list(cop, u32::from(max), lp(&mut copy).cast(), lp(&mut count).cast())
    }

    /// Displaces cops as `CanCopJoinPursuit` did when the list is full, then takes the first free slot. Answers 1
    /// whether or not a slot was free.
    #[hook(addr = 0x563060, conv = thiscall, name = "CWanted::SetPursuitCop", expect = "53 8B 5C 24 08", this = "CWanted")]
    pub fn set_pursuit_cop(self, cop: GPtr<u8>) -> u8 {
        let may_join = self.can_cop_join_pursuit(cop);
        if may_join == 0 {
            return may_join;
        }
        if self.num_cops_in_pursuit().read() >= self.max_cops_in_pursuit().read() {
            loop {
                let displaced = Wanted::compute_pursuit_cop_to_displace(cop, self.pursuit_list());
                self.remove_from_pursuit(displaced);
                if self.num_cops_in_pursuit().read() < self.max_cops_in_pursuit().read() {
                    break;
                }
            }
        }
        for slot in self.cops_in_pursuit().iter() {
            if slot.read().is_none() {
                self.num_cops_in_pursuit().update(|n| n.wrapping_add(1));
                slot.write(Some(CopPed::from(cop)));
                return 1;
            }
        }
        1
    }

    /// The chaos level, capped at the maximum, decides the stars and the pursuit limits. Each star gained
    /// counts towards the highest-wanted-level stat (`fild` of the difference), dropping from one star to none
    /// towards the levels-lost stat; while the police back off there are no cop cars, cops or road blocks.
    #[hook(addr = 0x561C90, conv = thiscall, name = "CWanted::UpdateWantedLevel", expect = "51 A1 E8 DE 8C 00", this = "CWanted")]
    pub fn update_wanted_level(self) {
        let max = MAXIMUM_CHAOS_LEVEL.get();
        let old = self.level().read();
        if self.chaos_level().read() > max {
            self.chaos_level().write(max);
        }
        let chaos = self.chaos_level().read();
        // (chaos threshold, level, cop cars, cops, road block chance)
        const STARS: [(i32, i32, u8, u8, u16); 6] = [
            (0x11F8, 6, 3, 0xA, 0x1E),
            (0x960, 5, 3, 8, 0x18),
            (0x4B0, 4, 2, 6, 0x12),
            (0x226, 3, 2, 4, 0xC),
            (0xB4, 2, 2, 3, 0),
            (0x32, 1, 1, 1, 0),
        ];
        let mut wanted = false;
        for (threshold, level, cop_cars, cops, road_blocks) in STARS {
            if chaos >= threshold {
                increment_stat(STAT_HIGHEST_WANTED_LEVEL_GAINED, xi(level.wrapping_sub(old)).to_f32());
                self.level().write(level);
                self.max_cop_cars_in_pursuit().write(cop_cars);
                self.max_cops_in_pursuit().write(cops);
                self.chance_on_road_block().write(road_blocks);
                wanted = true;
                break;
            }
        }
        if !wanted {
            if old == 1 {
                increment_stat(STAT_WANTED_LEVELS_LOST, 1.0);
            }
            self.level().write(0);
            self.max_cop_cars_in_pursuit().write(0);
            self.max_cops_in_pursuit().write(0);
            self.chance_on_road_block().write(0);
        }
        if old != self.level().read() {
            self.last_time_wanted_level_changed().write(TIME_MS.get());
        }
        if self.flags().read().intersects(BACK_OFF) {
            self.max_cop_cars_in_pursuit().write(0);
            self.max_cops_in_pursuit().write(0);
            self.chance_on_road_block().write(0);
        }
    }

    /// The parole copies come from the local player's wanted record (read again through `FindPlayerWanted`),
    /// whichever record `self` is.
    #[hook(addr = 0x5625A0, conv = thiscall, name = "CWanted::ClearWantedLevelAndGoOnParole", expect = "56 8B F1 DB 46 2C", this = "CWanted")]
    pub fn clear_wanted_level_and_go_on_parole(self) {
        increment_stat(STAT_WANTED_LEVELS_LOST, xi(self.level().read()).to_f32());
        self.chaos_level_before_parole().write(find_player_wanted(-1).or_null().chaos_level().read());
        self.level_before_parole().write(find_player_wanted(-1).or_null().level().read());
        self.time_of_parole().write(TIME_MS.get());
        self.chaos_level().write(0);
        self.level().write(0);
    }

    /// The crime's weight times the multiplier (x0.3 during a rampage, never below 0, nothing during a gang war,
    /// a third when the police do not care) joins the chaos level (`fiadd`, `_ftol`), which never falls below
    /// its parole copy; a raised wanted level reaches the police scanner.
    #[hook(addr = 0x562120, conv = thiscall, name = "CWanted::ReportCrimeNow", expect = "51 A0 71 91 96 00", this = "CWanted")]
    pub fn report_crime_now(self, ty: i32, coors: Vector, dont_care: u8) {
        const FRENZY_ON_GOING: u16 = 1;
        if cheat::is_active(NEVER_WANTED) {
            return;
        }
        let old = self.level().read();
        let mut multiplier = x(self.multiplier().read());
        if DARKEL_STATUS.get() == FRENZY_ON_GOING {
            multiplier = multiplier.fmul_m(0.3);
        }
        // fld 0.0; fcomp st(1); test ah, 0x41; jne: 0.0 > m (ordered) gives 0, anything else m
        let mut local: f32 = if !x(0.0).fcom(multiplier).test_any(0x41) { 0.0 } else { multiplier.to_f32() };
        if gang_war_fighting_going_on() != 0 {
            local = 0.0;
        }
        if dont_care != 0 {
            local = x(local).fmul_m(f32::from_bits(0x3EAA_7EFA)).to_f32();
        }
        if gang_war_fighting_going_on() != 0 {
            local = 0.0;
        }
        let i = ty.wrapping_sub(2) as u32;
        if i <= 0x14 {
            let weighted = match crime_weight(i) {
                Some(k) => x(local).fmul_m(f32::from_bits(k)),
                None => x(local).fdouble(),
            };
            let sum = weighted.fadd(xi(self.chaos_level().read()));
            self.chaos_level().write(ftol32(sum));
        }
        let chaos = self.chaos_level().read();
        let parole = self.chaos_level_before_parole().read();
        self.chaos_level().write(if chaos > parole { chaos } else { parole });
        self.update_wanted_level();
        if self.level().read() > old {
            self.police_scanner().add_audio_event(POLICE_SCANNER_WANTED_LEVEL_UP, ty, coors);
        }
    }

    /// With the never-wanted cheat off: the level, capped at the maximum, picks the chaos level (other levels
    /// keep it), and the crime queue is emptied.
    #[hook(addr = 0x562470, conv = thiscall, name = "CWanted::SetWantedLevel", expect = "A0 71 91 96 00", this = "CWanted")]
    pub fn set_wanted_level(self, level: i32) {
        if cheat::is_active(NEVER_WANTED) {
            return;
        }
        let max = MAXIMUM_WANTED_LEVEL.get();
        let level = if level > max { max } else { level };
        for crime in self.queued_crimes().iter() {
            crime.crime_type().write(0);
        }
        const CHAOS: [i32; 7] = [0, 0x46, 0xC8, 0x23A, 0x4C4, 0x974, 0x120C];
        if (level as u32) <= 6 {
            self.chaos_level().write(CHAOS[level as usize]);
        }
        self.update_wanted_level();
    }

    #[hook(addr = 0x562540, conv = thiscall, name = "CWanted::CheatWantedLevel", expect = "A1 E4 DE 8C 00", this = "CWanted")]
    pub fn cheat_wanted_level(self, level: i32) {
        if level > MAXIMUM_WANTED_LEVEL.get() {
            Wanted::set_maximum_wanted_level(level);
        }
        self.set_wanted_level(level);
        self.update_wanted_level();
    }

    /// Back to the parole level first when below it, then up to `level` when that is higher.
    #[hook(addr = 0x562570, conv = thiscall, name = "CWanted::SetWantedLevelNoDrop", expect = "56 8B F1 8B 46 30", this = "CWanted")]
    pub fn set_wanted_level_no_drop(self, level: i32) {
        let parole = self.level_before_parole().read();
        if self.level().read() < parole {
            self.set_wanted_level(parole);
        }
        if level > self.level().read() {
            self.set_wanted_level(level);
        }
    }

    /// A queued crime is reported after half a second (unsigned time compare) and forgotten after ten.
    #[hook(addr = 0x562760, conv = thiscall, name = "CWanted::UpdateCrimesQ", expect = "55 56 57 8B F9", this = "CWanted")]
    pub fn update_crimes_q(self) {
        for crime in self.queued_crimes().iter() {
            let ty = crime.crime_type().read();
            if ty == 0 {
                continue;
            }
            if TIME_MS.get() > crime.start_time().read().wrapping_add(500) && !crime.already_reported().read() {
                self.report_crime_now(ty, crime.coors(), crime.police_dont_really_care().read_raw());
                crime.already_reported().write(true);
            }
            if TIME_MS.get() > crime.start_time().read().wrapping_add(10_000) {
                crime.crime_type().write(0);
            }
        }
    }

    /// The five-star chase timer and its stats, parole expiry after 20 s, then once a second the chaos decay
    /// (two per second where the weather region is the countryside or the desert, else one; never below 0)
    /// unless police is within 18 m, skipped above one star in a law-enforcement vehicle, a helicopter or a
    /// plane outside those regions; then the crime queue, the pursuit list's recount (a debug message on a
    /// mismatch) and compaction, and the wanted level again when the police's back-off changed.
    #[hook(addr = 0x562C90, conv = thiscall, name = "CWanted::Update", expect = "83 EC 14 53 55", this = "CWanted")]
    pub fn update(self) {
        let now = || TIME_MS.get();
        if self.level().read() >= 5 {
            if !self.chase_time_counting().read() {
                self.current_chase_time().write(0);
                self.current_chase_time_counter().write(now());
                self.chase_time_counting().write(true);
            }
            if self.chase_time_counting().read() && now().wrapping_sub(self.current_chase_time_counter().read()) > 1000 {
                self.current_chase_time().update(|t| t.wrapping_add(1));
                self.current_chase_time_counter().write(now());
            }
        } else if self.chase_time_counting().read() {
            set_new_record_stat(STAT_LONGEST_CHASE_TIME, fild_unsigned(self.current_chase_time().read()));
            set_stat_value(STAT_LAST_CHASE_TIME, fild_unsigned(self.current_chase_time().read()));
            self.chase_time_counting().write(false);
        }
        if now() > self.time_of_parole().read().wrapping_add(20_000) {
            self.chaos_level_before_parole().write(0);
            self.level_before_parole().write(0);
        }
        if now().wrapping_sub(self.last_time_wanted_decreased().read()) <= 1000 {
            self.update_back_off();
            return;
        }
        let region = WEATHER_REGION.get();
        let elusive_region = region == 0 || region == 4;
        // short-circuit order = the original's call order (FindPlayerVehicle up to four times)
        let no_decay = (self.level().read() > 1 && (!elusive_region || sa_core::game::CURR_AREA.get() != 0))
            || (find_player_vehicle(-1, 0).is_some()
                && (is_law_enforcement_vehicle(find_player_vehicle(-1, 0).into()) != 0
                    || find_player_vehicle(-1, 0).or_null().sub_kind().read() == VehicleKind::Plane
                    || find_player_vehicle(-1, 0).or_null().sub_kind().read() == VehicleKind::Heli));
        if no_decay {
            self.last_time_wanted_decreased().write(now());
        } else {
            let mut v = [0f32; 3];
            let p = find_player_coors(Vector::from(lp(&mut v)), -1);
            if Wanted::work_out_police_presence(p.x().read(), p.y().read(), p.z().read(), 18.0) == 0 {
                self.last_time_wanted_decreased().write(now());
                let chaos = self.chaos_level().read().wrapping_sub(if elusive_region { 2 } else { 1 });
                self.chaos_level().write(if chaos < 0 { 0 } else { chaos });
                self.update_wanted_level();
                set_player_wanted_level_for_forbidden_territories(1);
            }
        }
        self.update_crimes_q();
        let mut count: u8 = 0;
        let mut seen_free = false;
        let mut out_of_order = false;
        for slot in self.cops_in_pursuit().iter() {
            if slot.read().is_none() {
                seen_free = true;
            } else {
                count = count.wrapping_add(1);
                if seen_free {
                    out_of_order = true;
                }
            }
        }
        if count != self.num_cops_in_pursuit().read() {
            debug_printf(0x864E64);
            self.num_cops_in_pursuit().write(count);
        }
        if out_of_order {
            debug_printf(0x864E34);
            let cops = self.cops_in_pursuit();
            let mut none_moved = true;
            let mut free = 0usize;
            while free < 10 {
                if cops.at(free).read().is_none() {
                    let mut moved = false;
                    for later in free..10 {
                        if let Some(cop) = cops.at(later).read() {
                            cops.at(free).write(Some(cop));
                            cops.at(later).write(None);
                            none_moved = false;
                            moved = true;
                            break;
                        }
                    }
                    if !moved && none_moved {
                        break;
                    }
                }
                free += 1;
            }
        }
        self.update_back_off();
    }

    fn update_back_off(self) {
        let backing_off = self.flags().read().intersects(BACK_OFF);
        if self.stored_back_off().read_raw() == backing_off as u8 {
            return;
        }
        self.update_wanted_level();
        self.stored_back_off().write(self.flags().read().intersects(BACK_OFF));
    }

    /// The entry jumps through the `.HOODLUM` fragment 0x404CD2 (`mov ecx, 16`) into the loop at 0x561FF0, which
    /// leaves EAX past the last crime and ECX 0 (no caller reads them).
    #[hook(addr = 0x561fe0, conv = thiscall, name = "CWanted::ClearQdCrimes", expect = "8D 41 34 E9 EA 2C EA FF",
           route = "L2", hazards = "entry-protection-read", recs = "grove-walk",
           note = "the entry jumps through the fragment 0x404CD2 (mov ecx, 0x10) into the loop at 0x561FF0; the protection reads the entry jmp at 0x401409 (keycells)")]
    pub fn clear_qd_crimes(self) {
        for crime in self.queued_crimes().iter() {
            crime.crime_type().write(0);
        }
    }
}

/// The f32 bits `ReportCrimeNow` multiplies crime type `i + 2` by (its jump table 0x5622A0); `None` is
/// `fadd st0, st0` (types 0x15 and 0x16).
fn crime_weight(i: u32) -> Option<u32> {
    // targets: 0x5621B7 [0x858C80], 0x5621C6 [0x858CB4], 0x5621D5 [0x85F070], 0x5621E1 [0x858628],
    // 0x5621ED [0x858CA4], 0x5621F9 [0x858B48], 0x562205 [0x85862C], 0x562211 [0x859008],
    // 0x56221D [0x85A700], 0x562229 [0x858CE0], 0x562235 [0x858A14], 0x562241 [0x858BA4],
    // 0x56224D [0x858FE8], 0x562259 fadd st0,st0
    const T: [u32; 21] = [
        0x5621B7, 0x5621C6, 0x5621ED, 0x562235, 0x5621F9, 0x562205, 0x5621B7, 0x5621B7, 0x562211, 0x562235, 0x56221D,
        0x562241, 0x562235, 0x562241, 0x56221D, 0x56224D, 0x5621D5, 0x5621E1, 0x562229, 0x562259, 0x562259,
    ];
    // .rdata bits: 5, 45, 35, 100, 30, 15, 10, 18, 400, 70, 80, 20, 25
    let a = match T[i as usize] {
        0x5621B7 => 0x40A0_0000,
        0x5621C6 => 0x4234_0000,
        0x5621D5 => 0x420C_0000,
        0x5621E1 => 0x42C8_0000,
        0x5621ED => 0x41F0_0000,
        0x5621F9 => 0x4170_0000,
        0x562205 => 0x4120_0000,
        0x562211 => 0x4190_0000,
        0x56221D => 0x43C8_0000,
        0x562229 => 0x428C_0000,
        0x562235 => 0x42A0_0000,
        0x562241 => 0x41A0_0000,
        0x56224D => 0x41C8_0000,
        _ => return None,
    };
    Some(a)
}

pub use sa_world::bindings::crt_printf as debug_printf;
pub use sa_world::bindings::german_game;
pub use sa_world::bindings::is_law_enforcement_vehicle;
pub use sa_world::bindings::is_ped_pointer_valid;
pub use sa_world::bindings::set_player_wanted_level_for_forbidden_territories;
pub use sa_core::bindings::add_big_message;
pub use sa_core::bindings::text_get;
pub use crate::bindings::ped_type_police_dont_care as police_dont_care_about_crimes_against_ped_type;
pub use sa_world::bindings::set_new_record_stat;
pub use sa_world::bindings::set_stat_value;
pub use crate::bindings::find_player_coors;
// `ReportCrime` passes the "police do not care" byte zero-extended to a dword, and keeps the detection range as
// the f64 of ST0
orig! {
    pub fn register_crime_immediately_call(this: Wanted, ty: i32, coors: Vector, ped: GPtr<u8>, dont_care: u32) = thiscall 0x562430 => register_crime_immediately_u32;
    pub fn find_immediate_detection_range_call(ty: i32) -> f64 = cdecl 0x531FC0 => find_immediate_detection_range_f64;
}

pub fn register_crime_immediately_u32(this: Wanted, ty: i32, coors: Vector, ped: GPtr<u8>, dont_care: u32) {
    this.register_crime_immediately_port(ty, coors, ped, dont_care as u8)
}

pub fn find_immediate_detection_range_f64(ty: i32) -> f64 {
    find_immediate_detection_range(ty).to_f64()
}

/// `fild dword` of a counter the original treats as unsigned (`+ 2^32` when the sign bit is set), stored as f32.
fn fild_unsigned(v: u32) -> f32 {
    let f = xi(v as i32);
    if (v as i32) < 0 { f.fadd_m(4294967296.0).to_f32() } else { f.to_f32() }
}

/// Only crimes of a player count. Attacking a ped the police chase earns the "GOODBOY" message and $50
/// to a player without stars (the victim is read without a null test, as the original). Otherwise, unless
/// the multiplier is negative, police within the immediate detection range (or a German game for the
/// gravest types) register the crime at once with at least one star, else it queues; shooting or killing a
/// cop and destroying a cop car raise the wanted level directly.
#[hook(addr = 0x532010, conv = cdecl, name = "CCrime::ReportCrime", expect = "83 EC 10 53 8B 5C 24 20")]
pub fn report_crime(ty: i32, victim: GPtr<u8>, offender: GPtr<u8>) {
    const THE_TEXT: usize = 0xC1B340;
    const GOODBOY: usize = 0x86386C;
    const PED_STATE_DIE: i32 = 0x36;
    const PED_STATE_DEAD: i32 = 0x37;
    const ENTITY_PED: u8 = 3;
    if offender.is_null() {
        return;
    }
    let offender = Ped::from(offender);
    let offender_type = offender.ped_type().read();
    if offender_type != 0 && offender_type != 1 {
        return;
    }
    let victim_ped = Ped::from(victim);
    let mut dont_care: u8 = 0;
    if !victim.is_null() && victim_ped.info().kind().get() == ENTITY_PED {
        dont_care = police_dont_care_about_crimes_against_ped_type(victim_ped.ped_type().read());
    }
    if ty == CRIME_ATTACK_PED {
        if victim_ped.info().kind().get() == ENTITY_PED
            && is_ped_pointer_valid(victim) != 0
            && PlayerPed::from(offender.ptr()).get_wanted_level() == 0
            && victim_ped.ped_flags().read().contains(PedFlags::BEING_CHASED_BY_POLICE)
        {
            let state = victim_ped.ped_state().read();
            if state == PED_STATE_DIE || state == PED_STATE_DEAD {
                return;
            }
            add_big_message(text_get(GPtr::from_addr(THE_TEXT), GPtr::from_addr(GOODBOY)), 5000, 0);
            player_in_focus().money().update(|m| m.wrapping_add(50));
            return;
        }
    } else if ty == 0 {
        return;
    }
    let mut pos = vec3(ent_pos(offender.into()));
    let wanted_of_player = || find_player_ped(-1).or_null().player_data().get().wanted().get();
    let multiplier = wanted_of_player().multiplier().read();
    if !x(multiplier).fcom(x(0.0)).test_any(1) {
        let range = X87::from_f64_exact(find_immediate_detection_range_call(ty)).to_f32();
        let p = vec3(ent_pos(offender.into()));
        let presence = Wanted::work_out_police_presence(p[0], p[1], p[2], range);
        let immediate = presence != 0 || (matches!(ty, 4 | 5 | 0xD | 0xE) && german_game() != 0);
        if !immediate {
            wanted_of_player().register_crime(ty, Vector::from(lp(&mut pos)), victim, dont_care);
        } else {
            register_crime_immediately_call(wanted_of_player(), ty, Vector::from(lp(&mut pos)), victim, u32::from(dont_care));
            wanted_of_player().set_wanted_level_no_drop(1);
        }
    }
    if ty == CRIME_SHOOT_COP {
        find_player_ped(-1).or_null().set_wanted_level_no_drop(1);
    } else if ty == CRIME_KILL_COP || ty == CRIME_DESTROY_COP_CAR {
        find_player_ped(-1).or_null().set_wanted_level_no_drop(2);
    }
}

// --- hook list (generated) ---

pub const HOOKS: &[HookReg] = &[
    HOOK_CLEAR_CRIMES_BEING_QD,
    HOOK_FIND_IMMEDIATE_DETECTION_RANGE,
    HOOK_WANTED_INITIALISE_STATIC_VARIABLES,
    HOOK_WANTED_SET_MAXIMUM_WANTED_LEVEL,
    HOOK_WANTED_ARE_MIAMI_VICE_REQUIRED,
    HOOK_WANTED_ARE_SWAT_REQUIRED,
    HOOK_WANTED_ARE_FBI_REQUIRED,
    HOOK_WANTED_ARE_ARMY_REQUIRED,
    HOOK_WANTED_NUM_OF_HELIS_REQUIRED,
    HOOK_WANTED_ADD_CRIME_TO_Q,
    HOOK_WANTED_REMOVE_PURSUIT_COP_FROM_LIST,
    HOOK_WANTED_IS_IN_PURSUIT,
    HOOK_WANTED_INITIALISE,
    HOOK_WANTED_REMOVE_PURSUIT_COP,
    HOOK_WANTED_UPDATE_EACH_FRAME,
    HOOK_WANTED_RESET,
    HOOK_WANTED_REGISTER_CRIME,
    HOOK_WANTED_REGISTER_CRIME_IMMEDIATELY,
    HOOK_WANTED_WORK_OUT_POLICE_PRESENCE,
    HOOK_WANTED_IS_CLOSEST_COP,
    HOOK_WANTED_COMPUTE_PURSUIT_COP_TO_DISPLACE,
    HOOK_WANTED_REMOVE_EXCESS_PURSUIT_COPS,
    HOOK_WANTED_CAN_COP_JOIN_PURSUIT_LIST,
    HOOK_WANTED_CAN_COP_JOIN_PURSUIT,
    HOOK_WANTED_SET_PURSUIT_COP,
    HOOK_WANTED_UPDATE_WANTED_LEVEL,
    HOOK_WANTED_CLEAR_WANTED_LEVEL_AND_GO_ON_PAROLE,
    HOOK_WANTED_REPORT_CRIME_NOW,
    HOOK_WANTED_SET_WANTED_LEVEL,
    HOOK_WANTED_CHEAT_WANTED_LEVEL,
    HOOK_WANTED_SET_WANTED_LEVEL_NO_DROP,
    HOOK_WANTED_UPDATE_CRIMES_Q,
    HOOK_WANTED_UPDATE,
    HOOK_REPORT_CRIME,
    HOOK_WANTED_CLEAR_QD_CRIMES,
];

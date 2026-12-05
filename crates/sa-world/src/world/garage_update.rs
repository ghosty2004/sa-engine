//! WRITER-VEH-BIG (batch `vehbig-1`): `CGarage::Update(int32 index)`, the per-frame state machine
//! of one garage (Pay 'n' Spray, bomb shops, mission garages, collect / crusher garages, hideouts,
//! tuning shops). Ported from the 1.0 US bytes; gta-reversed has no body for it.

use sa_core::abi::HookReg;
use sa_core::field::{rd, wr};
use sa_core::mem::{GPtr, Global};
use sa_core::rdata::{self, ZERO, HALF};
use sa_core::timer::{FRAME_COUNTER, TIME_MS};
use sa_core::view::{Array, Field, Value, View};
use sa_core::views::Vector;
use sa_core::{hook, orig};
use sa_input::views::Pad;
use sa_math::x87::X87;
use sa_stream::modelinfo::vehicle::VEHICLE_COLOUR_TABLE;
use sa_stream::shared::{load_state, model_infos, model_load_state};

use super::common::{x, xi, AUDIO_ENGINE, CAMERA_GARAGE_WE_ARE_IN, CAMERA_GARAGE_WE_ARE_IN_FOR_FIRST_PERSON, FX_SMOKE_HUGE, THE_TEXT};
use super::cworld::{player_money, PLAYER_IN_FOCUS};
use super::garages::*;
use crate::views::{DoorState, Garage, GarageFlags, Object, Ped, PedFlags, StoredCar, Vehicle, VehicleKind};

use crate::bindings::clear_wanted_level_and_go_on_parole;
use crate::bindings::find_safe_house_index_for_garage_type as find_safe_house_index;
use crate::bindings::fx_add_particle;
use crate::bindings::fx_prt_mult_ctor;
use crate::bindings::garage_is_entity_entirely_inside_3d_o as is_entity_entirely_inside_3d;
use crate::bindings::garage_is_entity_entirely_outside as is_entity_entirely_outside;
use crate::bindings::garages_trigger_message as trigger_message;
use crate::bindings::get_remap_index;
use crate::bindings::get_stat_value;
use crate::bindings::get_vehicle_appearance;
use crate::bindings::max_f;
use crate::bindings::set_remap;
use crate::bindings::set_stat_value;
use crate::bindings::stats_increment_stat as increment_stat;
use sa_core::bindings::audio_report_frontend_event as report_frontend_audio_event;
use sa_core::bindings::find_player_coors;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_core::bindings::hud_set_help_message as set_help_message;
use sa_core::bindings::random_float_in_range;
use sa_core::bindings::text_get;
use sa_input::bindings::get_pad;
use sa_stream::bindings::choose_vehicle_colour;
use sa_stream::bindings::find_player_wanted;
use sa_stream::bindings::streaming_request_model as request_model;
orig! {
    /// `CGarage::IsStaticPlayerCarEntirelyInside()` (0x44A830)
    fn is_static_player_car_entirely_inside(gp: GPtr<u8>) -> u8 = thiscall 0x44A830 => crate::world::mvpb_world3::garage_is_static_player_car_entirely_inside;
    /// `thunk_FUN_01569180(float margin)` (0x448E50): the player (vehicle) entirely outside
    fn is_player_entirely_outside(gp: GPtr<u8>, margin: f32) -> u32 = thiscall 0x448E50 => crate::world::mvpb_world::garage_is_player_entirely_outside;
    /// `FUN_00447d80(float x, float y)` (0x447D80): squared 2D distance to the garage box, ST0
    fn dist_sq_to_box(gp: GPtr<u8>, px: f32, py: f32) -> f64 = thiscall 0x447D80 => dist_sq_to_box_port;
    /// `CGarages::CountCarsInHideoutGarage(eGarageType)` (0x44A210)
    fn count_cars_in_hideout(ty: u8) -> i32 = cdecl 0x44A210 => crate::world::misc2::count_cars_in_hideout_garage;
    /// `CGarages::GivePlayerDetonator()` (0x448660)
    fn give_player_detonator() = cdecl 0x448660 => unported;
    /// `CGarages::IsCarSprayable(CVehicle*)` (0x4479A0)
    fn is_car_sprayable(veh: GPtr<u8>) -> u8 = cdecl 0x4479A0 => crate::world::misc2::is_car_sprayable;
    /// `CVehicle::DestroyVehicleAndDriverAndPassengers(CVehicle*)` (0x6D2250)
    fn destroy_vehicle_and_occupants(veh: GPtr<u8>) = cdecl 0x6D2250 => unported;
    /// `CWorld::CallOffChaseForArea(float, float, float, float)` (0x566A60)
    fn call_off_chase_for_area(x1: f32, y1: f32, x2: f32, y2: f32) = cdecl 0x566A60 => unported;
    /// `CVehicle::Fix()` (vtable +0xC8)
    fn v_fix(veh: GPtr<u8>) = thiscall vslot 0xC8 => unported;
}

orig! {
    impl Garage {
        /// `FUN_00449220(CVehicle*)`: pushes cars near the door out of the garage
        fn throw_cars_near_door_out(self, veh: GPtr<u8>) = thiscall 0x449220 => unported;
        /// `thunk_FUN_01566680(CPed*)`: another ped touches the garage
        fn is_any_other_ped_touching(self, ped: u32) -> u8 = thiscall 0x449100 => unported;
        /// `FUN_00449a50(CStoredCar*, int32)`: the hideout's cars stored (a copy of `StoreAndRemoveCarsForThisHideOut`)
        fn store_cars_in_hideout(self, stored: GPtr<u8>, max: i32) = thiscall 0x449A50 => unported;
        /// `thunk_FUN_01561490(CStoredCar*)`
        fn restore_stored_cars(self, stored: GPtr<u8>) -> u8 = thiscall 0x4485C0 => unported;
        /// `thunk_FUN_0156d8d0(CStoredCar*)`
        fn restore_cars_for_this_hide_out(self, stored: GPtr<u8>) -> u8 = thiscall 0x448550 => unported;
    }
}

/// The f64 face of `garage_dist_sq_to_box` for `orig!` (ST0 returns cross as f64).
pub fn dist_sq_to_box_port(gp: GPtr<u8>, px: f32, py: f32) -> f64 {
    super::mvpb_world::garage_dist_sq_to_box(gp, px, py).to_f64()
}

/// A garage type `CGarage::Update` leaves alone (no member of `eGarageType`).
const GARAGE_TYPE_13: u8 = 0xD;

/// The models the camera and bomb checks name.
const MODEL_DETONATOR: i32 = 0x16C;
const MODEL_MR_WHOOPEE: u16 = 0x1A7;
const MODEL_KART: u16 = 0x23B;

/// `eStats` the respray and the bomb shops update.
const STAT_AUTO_REPAIR_AND_PAINTING_BUDGET: u32 = 16;
const STAT_KGS_OF_EXPLOSIVES_USED: u32 = 127;
const STAT_VEHICLE_RESPRAYS: u32 = 138;
const STAT_KILLS_SINCE_LAST_CHECKPOINT: u16 = 176;
const STAT_TOTAL_LEGITIMATE_KILLS: u32 = 177;

/// `eAudioEvents` of the shops.
const AE_FRONTEND_CAR_NO_CASH: u32 = 0xE;
const AE_FRONTEND_CAR_IS_HOT: u32 = 0xF;
const AE_FRONTEND_CAR_RESPRAY: u32 = 0x10;
const AE_FRONTEND_CAR_ALREADY_RIGGED: u32 = 0x11;
const AE_FRONTEND_CAR_FIT_BOMB_TIMED: u32 = 0x12;
const AE_FRONTEND_CAR_FIT_BOMB_BOOBY_TRAPPED: u32 = 0x13;
const AE_FRONTEND_CAR_FIT_BOMB_REMOTE_CONTROLLED: u32 = 0x14;

/// What a respray and a bomb cost.
const RESPRAY_COST: i32 = 100;
const BOMB_COST: i32 = 500;

/// The thresholds the state machine loads (squared distances where noted).
const DOOR_OPEN_FOR_CAMERA: Global<f32> = rdata::TWO_FIFTHS;
const UNLOCK_DOOR_POSITION: Global<f32> = rdata::HALF;
const MAX_PLAYER_Z: Global<f32> = rdata::NINE_HUNDRED_FIFTY;
const NEAR_RANGE_SQ: Global<f32> = rdata::SIXTY_FOUR;
const COLLECT_RANGE_SQ: Global<f32> = rdata::TWO_HUNDRED_EIGHTY_NINE;
const FAR_RANGE_SQ: Global<f32> = rdata::NINE_HUNDRED;
const RESPRAY_CHARGE_HEALTH: Global<f32> = rdata::NINE_HUNDRED_SEVENTY;
const COLOUR_SCALE: Global<f32> = rdata::ONE_OVER_255;
const CHASE_MARGIN: Global<f32> = rdata::TEN;
const HIDEOUT_CLOSE_RANGE_SQ: Global<f32> = rdata::TWO_HUNDRED_TWENTY_FIVE;
const HIDEOUT_INSIDE_RANGE_SQ: Global<f32> = rdata::SIXTEEN;
const HIDEOUT_FAR_RANGE_SQ: Global<f32> = rdata::FOUR_THOUSAND_NINE_HUNDRED;
const HIDEOUT_ARRIVAL_RANGE_SQ: Global<f32> = rdata::TWELVE_AND_A_QUARTER;
const HIDEOUT_OPEN_RANGE_SQ: Global<f32> = rdata::HUNDRED;
const FULL_HIDEOUT_DOOR_RANGE_SQ: Global<f32> = rdata::TWENTY_FIVE;
const ROOF_MARGIN: Global<f32> = rdata::TWO;
const SMALL_HIDEOUT_CLOSE_RANGE_SQ: Global<f32> = rdata::FOUR_THOUSAND_TWO_HUNDRED_TWENTY_FIVE;
const SMALL_HIDEOUT_OPEN_RANGE_SQ: Global<f32> = rdata::THREE_THOUSAND_SIX_HUNDRED;
const STORED_CAR_SPACING: Global<f32> = rdata::FOUR;
const FORWARD_SCALE: Global<f32> = rdata::HUNDRED;

sa_core::globals! {
    list GLOBALS;
    pub static TEXT_KEY_HIDEOUT_FULL @ 0x8599C0: [u8; 6] = *b"GA_21\0";
    pub static TEXT_KEY_TIMED_BOMB_HELP @ 0x8599DC: [u8; 5] = *b"GA_6\0";
    pub static TEXT_KEY_TIMED_BOMB_HELP_ALT @ 0x8599E4: [u8; 6] = *b"GA_6B\0";
    pub static TEXT_KEY_ENGINE_BOMB_HELP @ 0x8599EC: [u8; 5] = *b"GA_7\0";
    pub static TEXT_KEY_ENGINE_BOMB_HELP_ALT @ 0x8599F4: [u8; 6] = *b"GA_7B\0";
    pub static TEXT_KEY_REMOTE_BOMB_HELP @ 0x8599FC: [u8; 5] = *b"GA_8\0";
    pub static TEXT_KEY_BOMB_ALREADY_FITTED @ 0x859A04: [u8; 5] = *b"GA_5\0";
    pub static TEXT_KEY_BOMB_NO_MONEY @ 0x859A0C: [u8; 5] = *b"GA_4\0";
    pub static TEXT_KEY_RESPRAY_FREE_2 @ 0x859A14: [u8; 6] = *b"GA_16\0";
    pub static TEXT_KEY_RESPRAY_FREE_1 @ 0x859A1C: [u8; 6] = *b"GA_15\0";
    pub static TEXT_KEY_RESPRAY_PAID @ 0x859A24: [u8; 6] = *b"GA_XX\0";
    pub static TEXT_KEY_RESPRAY_PAID_WANTED @ 0x859A2C: [u8; 5] = *b"GA_2\0";
    pub static TEXT_KEY_RESPRAY_ALWAYS_FREE @ 0x859A34: [u8; 6] = *b"GA_22\0";
    pub static TEXT_KEY_RESPRAY_REFUSED @ 0x859A48: [u8; 5] = *b"GA_1\0";
    pub static TEXT_KEY_RESPRAY_REFUSED_BMX @ 0x859A50: [u8; 6] = *b"GA_1B\0";
    pub static TEXT_KEY_RESPRAY_NO_MONEY @ 0x859A58: [u8; 5] = *b"GA_3\0";
}

use sa_math::fpu::ge_or_nan as ge;
use sa_math::fpu::le_or_nan as le;

/// `CTimer::m_snTimeInMilliseconds`.
pub fn now() -> u32 {
    TIME_MS.get()
}

/// `FindPlayerVehicle(-1, false)`.
pub fn player_vehicle() -> GPtr<u8> {
    find_player_vehicle(-1, 0)
}

fn player_vehicle_view() -> Vehicle {
    Vehicle::from(player_vehicle())
}

/// `FindPlayerCoors(&tmp, -1)` copied out.
fn coors() -> [f32; 3] {
    let mut t = [0f32; 3];
    let p = Vector::from(find_player_coors(GPtr::from_raw(t.as_mut_ptr()), -1));
    [p.x().read(), p.y().read(), p.z().read()]
}

/// The focused player's money.
fn money() -> Field<i32> {
    player_money(usize::from(PLAYER_IN_FOCUS.get()))
}

/// `money = max(money - cost, 0)` when positive (the `setl` / `dec` / `and` sequence).
fn charge(cost: i32) {
    let m = money();
    let v = m.read();
    if v > 0 {
        let r = v.wrapping_sub(cost);
        m.write(if r < 0 { 0 } else { r });
    }
}

fn audio(event: u32) {
    report_frontend_audio_event(AUDIO_ENGINE.ptr().cast(), event, 0.0, 1.0);
}

fn message<const N: usize>(key: Global<[u8; N]>) {
    trigger_message(key.ptr().addr() as u32, -1, 4000, -1);
}

fn help<const N: usize>(key: Global<[u8; N]>) {
    let text = text_get(THE_TEXT.ptr().cast(), key.ptr().cast());
    set_help_message(text, 0, 0, 1);
}

fn pad_lock(on: bool) {
    Pad::from(get_pad(0)).player_awaits_in_garage().set(u8::from(on));
}

/// Bit 1 of the focused player's wanted flags: the police back off while the player is in the garage.
fn wanted_hold(on: bool) {
    // the wanted record's view is sa-ped's, above this crate
    let w = find_player_wanted(-1).byte_add(0x1E);
    let v = rd::<u8>(w, 0);
    wr::<u8>(w, 0, if on { v | 2 } else { v & 0xFD });
}

/// The stored cars of the hideout of garage type `ty`.
fn safe_house(ty: u8) -> StoredCar {
    let i = find_safe_house_index(i32::from(ty));
    StoredCar::from(CARS_IN_SAFE_HOUSE.ptr()).offset(i as isize * MAX_CARS_IN_SAFE_HOUSE as isize)
}

#[hook]
impl Garage {
    /// The squared player distance to the garage centre, from four `FindPlayerCoors` calls:
    /// `(y3 - cy) * (y4 - cy) + (x2 - cx) * (x1 - cx)`, the first factor rounded to f32.
    fn centre_dist_sq(self) -> X87 {
        let c1 = coors();
        let c2 = coors();
        let c3 = coors();
        let cy = || x(self.min_y().read()).fadd_m(self.max_y().read()).fmul_m(HALF.get());
        let l1e8 = cy().fsubr_m(c3[1]).to_f32();
        let c4 = coors();
        let yy = cy().fsubr_m(c4[1]).fmul_m(l1e8);
        let cx = || x(self.max_x().read()).fadd_m(self.min_x().read()).fmul_m(HALF.get());
        let xa = cx().fsubr_m(c2[0]);
        let xb = cx().fsubr_m(c1[0]);
        yy.fadd(xa.fmul(xb))
    }

    /// The squared box distance of the player vehicle (two position reads: x of the second, y of the first).
    fn vehicle_box_dist(self) -> X87 {
        let p1 = player_vehicle_view().position();
        let p2 = player_vehicle_view().position();
        X87::from_f64_exact(dist_sq_to_box(self.into(), p2.x().read(), p1.y().read()))
    }

    /// The squared box distance of the player (x of the first `FindPlayerCoors`, y of the second).
    fn player_box_dist(self) -> X87 {
        let c1 = coors();
        let c2 = coors();
        X87::from_f64_exact(dist_sq_to_box(self.into(), c1[0], c2[1]))
    }

    fn set_state(self, s: DoorState) {
        self.door_state().write(s);
    }

    /// Except for type 13 and while the player ped exists, the camera does not follow the player and the state
    /// is at most 5: the player ped (or the kart it drives) entirely inside (margin 0.25) sets
    /// `CGarages::bCamShouldBeOutside` / the camera garage; a vehicle not entirely outside becomes the
    /// first-person camera garage; a Mr Whoopee within 0.5 of the box also sets the camera flags. Inactive closed
    /// garages stop there. Doors that open up keep the door-closed flag clear while open or opening past 0.4.
    /// Then the type switch:
    /// - Pay 'n' Spray (below z 950): open: a sprayable, paid-for car inside closes the door (controls locked,
    ///   dirt cleared), else a refusal message and state 4; the wanted level is held while inside; within 8 of
    ///   the box `CallOffChaseForArea` (box +-10). Closing: throws cars out, once shut the spray statistics and a
    ///   2 s timer; the car's particles disabled. Closed: after the timer opens, clears the wanted level (parole),
    ///   repairs (health at least 1000, `Fix`, upside-down cars flipped), repaints with fresh colours and paint
    ///   particles, charges 100 unless free and shows the result message (random of two when only repainted).
    ///   Opening: unlocks past 0.5. State 4: open again once the player is outside.
    /// - Bomb shops: open: a car without a bomb is fitted (state 2) or refused (no money, already fitted, bikes);
    ///   closing / closed: fits the bomb type (`type - 1`), owner, detonator for the remote type, charges 500
    ///   unless free, the help text by pad mode; the remote shop streams the detonator model.
    /// - Mission / collect / tuning garages, closes-on-touch, script garages: the door cycles around the target
    ///   vehicle (crushers destroy it; the freeze-player garage re-opens after 2 s).
    /// - Hideouts: closes behind the player when inside and nothing blocks, stores the cars (4 slots) once
    ///   shut, opens when the player arrives (help message when a full garage's door is within 5, every 18 s).
    /// - Impounds: hideouts that store 3 cars, opened from below the roof within 60 / closed beyond 65.
    ///
    /// Kept from the bytes: the closing hideout ignores the door's slide result; distances mix two
    /// `FindPlayerCoors` / `FindPlayerVehicle` reads.
    #[hook(addr = 0x44aa50, conv = thiscall, name = "CGarage::Update", this = "CGarage",
           expect = "81 EC E8 01 00 00 53",
           route = "split", hazards = "heap-writes",
           recs = "driving",
           note = "rand through at_site(0x44B36C); the PrtMult / colour locals live on the Rust stack")]
    pub fn update(self, garage_id: i32) {
        let ty = self.kind().read();
        if ty != GARAGE_TYPE_13
            && self.door_state().read().into_raw() <= 5
            && !find_player_ped(-1).is_null()
            && !self.flags().read().contains(GarageFlags::CAMERA_FOLLOWS_PLAYER)
        {
            self.camera_checks();
        }
        let fl = self.flags().read();
        if fl.contains(GarageFlags::INACTIVE) && self.door_state().read() == DoorState::Closed {
            return;
        }
        if fl.contains(GarageFlags::DOOR_OPENS_UP) {
            let s = self.door_state().read();
            let open = (s == DoorState::Opening
                && !le(x(self.door_position().read()), x(DOOR_OPEN_FOR_CAMERA.get())))
                || s == DoorState::Open;
            self.flags().write(if open { fl - GarageFlags::DOOR_CLOSED } else { fl | GarageFlags::DOOR_CLOSED });
        }
        match ty {
            GARAGE_PAY_N_SPRAY => {
                if ge(x(coors()[2]), x(MAX_PLAYER_Z.get())) {
                    return;
                }
                match self.door_state().read() {
                    DoorState::Closed => self.spray_closed(),
                    DoorState::Open => self.spray_open(garage_id),
                    DoorState::Closing => self.spray_closing(),
                    DoorState::Opening => self.opening_unlock(),
                    DoorState::WaitingForPlayerToExit if is_player_entirely_outside(self.into(), 0.0) & 0xFF != 0 => {
                        self.set_state(DoorState::Open)
                    }
                    _ => {}
                }
            }
            GARAGE_BOMBSHOP_TIMED..=GARAGE_BOMBSHOP_REMOTE => match self.door_state().read() {
                DoorState::Closed => self.bomb_closed(ty),
                DoorState::Open => self.bomb_open(),
                DoorState::Closing => {
                    let v = player_vehicle();
                    if !v.is_null() {
                        self.throw_cars_near_door_out(player_vehicle());
                    }
                    if self.slide_door_closed() != 0 {
                        self.set_state(DoorState::Closed);
                        self.time_to_open().write(now().wrapping_add(2000));
                    }
                    if self.kind().read() == GARAGE_BOMBSHOP_REMOTE {
                        request_model(MODEL_DETONATOR, 2);
                    }
                }
                DoorState::Opening => self.opening_unlock(),
                DoorState::WaitingForPlayerToExit if is_player_entirely_outside(self.into(), 0.0) & 0xFF != 0 => {
                    self.set_state(DoorState::Open)
                }
                _ => {}
            },
            GARAGE_ONLY_TARGET_VEH => match self.door_state().read() {
                DoorState::Closed => self.target_arrives(NEAR_RANGE_SQ),
                DoorState::Open => self.mission_open(),
                DoorState::Closing => self.mission_closing(false),
                DoorState::Opening => self.open_door(),
                _ => {}
            },
            GARAGE_CLOSES_ON_TOUCH => match self.door_state().read() {
                DoorState::Open => {
                    if self.is_garage_empty() != 0 {
                        self.set_state(DoorState::Closing);
                    }
                }
                DoorState::Closing => {
                    if self.slide_door_closed() != 0 {
                        self.set_state(DoorState::Closed);
                    }
                    if self.is_garage_empty() == 0 {
                        self.set_state(DoorState::Opening);
                    }
                }
                DoorState::Opening => self.open_door(),
                _ => {}
            },
            GARAGE_OPEN_FOR_TARGET_FREEZE_PLAYER | GARAGE_CLOSE_WITH_CAR_DONT_OPEN_AGAIN => match self.door_state().read() {
                DoorState::Closed => self.target_arrives(COLLECT_RANGE_SQ),
                DoorState::Open => self.collect_open(),
                DoorState::Closing => self.mission_closing(true),
                DoorState::Opening => self.open_door(),
                DoorState::ClosedDroppedCar
                    if ty == GARAGE_OPEN_FOR_TARGET_FREEZE_PLAYER && now() > self.time_to_open().read() =>
                {
                    self.set_state(DoorState::Opening)
                }
                _ => {}
            },
            GARAGE_SCRIPT_ONLY_OPEN => {
                if self.door_state().read() == DoorState::Opening {
                    self.open_door();
                }
            }
            GARAGE_SCRIPT_CONTROLLED => match self.door_state().read() {
                DoorState::Closing => self.close_door(),
                DoorState::Opening => self.open_door(),
                _ => {}
            },
            GARAGE_STAY_OPEN_WITH_CAR_INSIDE => match self.door_state().read() {
                DoorState::Closed => self.target_arrives(NEAR_RANGE_SQ),
                DoorState::Open => {
                    if le(self.centre_dist_sq(), x(FAR_RANGE_SQ.get())) {
                        return;
                    }
                    let target = self.target_car().read();
                    let Some(target) = target else {
                        return;
                    };
                    if is_entity_entirely_outside(self.into(), target.into(), 0.0) == 0 {
                        return;
                    }
                    self.flags().update(|f| f | GarageFlags::CLOSING_WITHOUT_TARGET_CAR);
                    self.set_state(DoorState::Closing);
                }
                DoorState::Closing => {
                    if let Some(target) = self.target_car().read() {
                        self.throw_cars_near_door_out(target.into());
                    }
                    self.close_door();
                }
                DoorState::Opening => self.open_door(),
                _ => {}
            },
            GARAGE_SCRIPT_OPEN_FREEZE_WHEN_CLOSING => match self.door_state().read() {
                DoorState::Open => {
                    let target = self.target_car().read();
                    let Some(target) = target else {
                        return;
                    };
                    if is_entity_entirely_inside_3d(self.into(), target.into(), 0.0) == 0
                        || self.is_any_car_blocking_door() != 0
                        || is_player_entirely_outside(self.into(), 0.0) & 0xFF == 0
                    {
                        return;
                    }
                    pad_lock(true);
                    self.flags().update(|f| f - GarageFlags::CLOSING_WITHOUT_TARGET_CAR);
                    self.set_state(DoorState::Closing);
                }
                DoorState::Closing => {
                    if self.slide_door_closed() != 0 {
                        self.set_state(DoorState::Closed);
                        pad_lock(false);
                    }
                }
                DoorState::Opening => self.open_door(),
                _ => {}
            },
            GARAGE_IMPOUND_LS..=GARAGE_IMPOUND_LV => match self.door_state().read() {
                DoorState::Closed => self.small_hideout_closed(),
                DoorState::Open | DoorState::Closing => self.small_hideout_open(),
                _ => {}
            },
            GARAGE_TUNING_LOCO_LOW_CO..=GARAGE_TUNING_TRANSFENDER => match self.door_state().read() {
                DoorState::Closed => {
                    if self.vehicle_suits_garage(player_vehicle()) == 0 {
                        return;
                    }
                    if !ge(self.vehicle_box_dist(), x(NEAR_RANGE_SQ.get())) {
                        self.set_state(DoorState::Opening);
                    }
                }
                DoorState::Open => {
                    if le(self.centre_dist_sq(), x(FAR_RANGE_SQ.get())) || FRAME_COUNTER.get() & 0x1F != 0 {
                        return;
                    }
                    if self.vehicle_suits_garage(player_vehicle()) != 0
                        && self.is_entity_touching_3d(player_vehicle()) != 0
                    {
                        return;
                    }
                    if self.is_any_other_ped_touching(0) != 0 {
                        return;
                    }
                    self.flags().update(|f| f | GarageFlags::CLOSING_WITHOUT_TARGET_CAR);
                    self.set_state(DoorState::Closing);
                }
                DoorState::Closing => {
                    if !player_vehicle().is_null() {
                        self.throw_cars_near_door_out(player_vehicle());
                    }
                    self.close_door();
                }
                DoorState::Opening => self.open_door(),
                _ => {}
            },
            GARAGE_BURGLARY => match self.door_state().read() {
                DoorState::Open => {
                    if le(self.centre_dist_sq(), x(FAR_RANGE_SQ.get())) || self.is_any_other_ped_touching(0) != 0 {
                        return;
                    }
                    self.set_state(DoorState::Closing);
                }
                DoorState::Closing => {
                    if !player_vehicle().is_null() {
                        self.throw_cars_near_door_out(player_vehicle());
                    }
                    self.close_door();
                }
                DoorState::Opening => self.open_door(),
                _ => {}
            },
            GARAGE_SAFEHOUSE_GANTON..=GARAGE_SAFEHOUSE_ROCKSHORE
            | GARAGE_SAFEHOUSE_FORTCARSON..=GARAGE_SAFEHOUSE_MULHOLLAND
            | GARAGE_SAFEHOUSE_CALTONHEIGHTS..=GARAGE_SAFEHOUSE_HASHBURY
            | GARAGE_HANGAR_AT400
            | GARAGE_HANGAR_ABANDONED_AIRPORT => match self.door_state().read() {
                DoorState::Closed => self.hideout_closed(),
                DoorState::Open => self.hideout_open(),
                DoorState::Closing => self.hideout_closing(),
                DoorState::Opening => self.open_door(),
                _ => {}
            },
            _ => {}
        }
    }

    /// The camera-garage checks.
    fn camera_checks(self) {
        let veh = player_vehicle();
        let mut ent = find_player_ped(-1);
        let ped = || Ped::from(find_player_ped(-1));
        if ped().flags().read().contains(PedFlags::IN_VEHICLE)
            && ped().vehicle().is_some()
            && ped().vehicle().get().model_index().read() == MODEL_KART
        {
            ent = ped().vehicle().get().into();
        }
        if is_entity_entirely_inside_3d(self.into(), ent, 0.25) == 1 {
            CAM_SHOULD_BE_OUTSIDE.set(1);
            CAMERA_GARAGE_WE_ARE_IN.set(self.into());
        }
        if veh.is_null() {
            return;
        }
        if is_entity_entirely_outside(self.into(), veh, 0.0) == 0 {
            CAMERA_GARAGE_WE_ARE_IN_FOR_FIRST_PERSON.set(self.into());
        }
        let vehicle = Vehicle::from(veh);
        if vehicle.model_index().read() != MODEL_MR_WHOOPEE {
            return;
        }
        let p = vehicle.position();
        let (px, py) = (p.x().read(), p.y().read());
        if ge(x(self.min_x().read()).fsub_m(HALF.get()), x(px))
            || le(x(self.max_x().read()).fadd_m(HALF.get()), x(px))
            || ge(x(self.min_y().read()).fsub_m(HALF.get()), x(py))
            || le(x(self.max_y().read()).fadd_m(HALF.get()), x(py))
        {
            return;
        }
        CAM_SHOULD_BE_OUTSIDE.set(1);
        CAMERA_GARAGE_WE_ARE_IN.set(self.into());
    }

    /// The shops' opening: past half open the controls and the wanted level free up.
    fn opening_unlock(self) {
        if self.slide_door_open() != 0 {
            self.set_state(DoorState::WaitingForPlayerToExit);
        }
        if le(x(self.door_position().read()), x(UNLOCK_DOOR_POSITION.get())) {
            return;
        }
        pad_lock(false);
        wanted_hold(false);
    }

    /// Open the door; open once it is.
    fn open_door(self) {
        if self.slide_door_open() != 0 {
            self.set_state(DoorState::Open);
        }
    }

    /// Close the door; closed once it is.
    fn close_door(self) {
        if self.slide_door_closed() != 0 {
            self.set_state(DoorState::Closed);
        }
    }

    /// `CWorld::CallOffChaseForArea` over the box grown by 10.
    fn call_off_chase(self) {
        let y2 = x(self.max_y().read()).fadd_m(CHASE_MARGIN.get()).to_f32();
        let x2 = x(self.max_x().read()).fadd_m(CHASE_MARGIN.get()).to_f32();
        let y1 = x(self.min_y().read()).fsub_m(CHASE_MARGIN.get()).to_f32();
        let x1 = x(self.min_x().read()).fsub_m(CHASE_MARGIN.get()).to_f32();
        call_off_chase_for_area(x1, y1, x2, y2);
    }

    /// Pay 'n' Spray, open.
    fn spray_open(self, garage_id: i32) {
        if NO_RESPRAYS.get() != 0 {
            return;
        }
        if is_static_player_car_entirely_inside(self.into()) != 0 {
            if is_car_sprayable(player_vehicle()) != 0 {
                if money().read() < RESPRAY_COST && RESPRAYS_ARE_FREE.get() == 0 {
                    message(TEXT_KEY_RESPRAY_NO_MONEY);
                    self.set_state(DoorState::WaitingForPlayerToExit);
                    audio(AE_FRONTEND_CAR_NO_CASH);
                } else {
                    self.set_state(DoorState::Closing);
                    pad_lock(true);
                    player_vehicle_view().dirt_level().write(0.0);
                }
            } else {
                if player_vehicle_view().sub_kind().read() == VehicleKind::Bmx {
                    message(TEXT_KEY_RESPRAY_REFUSED_BMX);
                } else {
                    message(TEXT_KEY_RESPRAY_REFUSED);
                }
                self.set_state(DoorState::WaitingForPlayerToExit);
                audio(AE_FRONTEND_CAR_IS_HOT);
            }
            wanted_hold(true);
            LAST_GARAGE_PLAYER_WAS_IN.set(garage_id);
        } else if is_player_entirely_outside(self.into(), 0.0) & 0xFF == 0 {
            wanted_hold(true);
            LAST_GARAGE_PLAYER_WAS_IN.set(garage_id);
        } else if garage_id == LAST_GARAGE_PLAYER_WAS_IN.get() {
            wanted_hold(false);
        }
        if player_vehicle().is_null() {
            return;
        }
        if ge(self.vehicle_box_dist(), x(NEAR_RANGE_SQ.get())) {
            return;
        }
        self.call_off_chase();
    }

    /// Pay 'n' Spray, closing.
    fn spray_closing(self) {
        if !player_vehicle().is_null() {
            self.throw_cars_near_door_out(player_vehicle());
        }
        if self.slide_door_closed() != 0 {
            self.set_state(DoorState::Closed);
            audio(AE_FRONTEND_CAR_RESPRAY);
            self.time_to_open().write(now().wrapping_add(2000));
            // the float result is stored into the pushed argument slot IncrementStat reads
            let v = X87::from_f64_exact(get_stat_value(STAT_KILLS_SINCE_LAST_CHECKPOINT)).to_f32();
            increment_stat(STAT_TOTAL_LEGITIMATE_KILLS, v);
            set_stat_value(STAT_KILLS_SINCE_LAST_CHECKPOINT, 0.0);
        }
        let v = player_vehicle();
        if !v.is_null() {
            // the automobile's damage manager word is sa-veh's view
            wr::<u32>(player_vehicle(), 0x8E4, 0);
            player_vehicle_view().disable_particles().set(1);
        }
        self.call_off_chase();
    }

    /// Pay 'n' Spray, closed: the respray.
    fn spray_closed(self) {
        if NO_RESPRAYS.get() != 0 {
            return;
        }
        if now() <= self.time_to_open().read() {
            self.call_off_chase();
            return;
        }
        self.set_state(DoorState::Opening);
        let mut charge_it = false;
        // the wanted record's view is sa-ped's, above this crate
        let wanted = rd::<u32>(find_player_wanted(-1), 0x2C) != 0;
        if wanted {
            charge_it = true;
            clear_wanted_level_and_go_on_parole(find_player_wanted(-1));
        }
        let repainted;
        let v = player_vehicle();
        if !v.is_null()
            && (player_vehicle_view().kind().read() == VehicleKind::Automobile
                || player_vehicle_view().kind().read() == VehicleKind::Bike)
        {
            if !ge(x(player_vehicle_view().health().read()), x(RESPRAY_CHARGE_HEALTH.get())) {
                charge_it = true;
            }
            let h = X87::from_f64_exact(max_f(1000.0, player_vehicle_view().health().read()).to_f64()).to_f32();
            player_vehicle_view().health().write(h);
            // the automobile's and the bike's damage words are sa-veh's views
            if player_vehicle_view().kind().read() == VehicleKind::Automobile {
                wr::<u32>(player_vehicle(), 0x8E4, 0);
            } else {
                wr::<u32>(player_vehicle(), 0x7BC, 0);
            }
            v_fix(player_vehicle());
            increment_stat(STAT_VEHICLE_RESPRAYS, 1.0);
            if !ge(x(player_vehicle_view().matrix().get().up().z().read()), x(ZERO.get())) {
                let components = |m: sa_core::views::MatrixLink| [m.up().x(), m.up().y(), m.up().z(), m.right().x(), m.right().y(), m.right().z()];
                for k in 0..6 {
                    let src = player_vehicle_view().matrix().get();
                    let dst = player_vehicle_view().matrix().get();
                    components(dst)[k].write(x(components(src)[k].read()).fchs().to_f32());
                }
            }
            let veh = player_vehicle();
            repainted = repaint(Vehicle::from(veh));
            Vehicle::from(veh).dirt_level().write(0.0);
            Vehicle::from(veh).disable_particles().set(0);
        } else {
            repainted = wanted;
        }
        if self.flags().read().contains(GarageFlags::RESPRAYS_ALWAYS_FREE) {
            message(TEXT_KEY_RESPRAY_ALWAYS_FREE);
        } else if charge_it && RESPRAYS_ARE_FREE.get() == 0 {
            charge(RESPRAY_COST);
            increment_stat(STAT_AUTO_REPAIR_AND_PAINTING_BUDGET, 100.0);
            if wanted {
                message(TEXT_KEY_RESPRAY_PAID_WANTED);
            } else {
                message(TEXT_KEY_RESPRAY_PAID);
            }
        } else if repainted {
            let r = sa_core::orig::at_site(0x44_B36C, sa_core::crt::rand);
            if r & 1 != 0 {
                message(TEXT_KEY_RESPRAY_FREE_1);
            } else {
                message(TEXT_KEY_RESPRAY_FREE_2);
            }
        }
        self.flags().update(|f| f | GarageFlags::USED_RESPRAY);
        if !player_vehicle().is_null() {
            player_vehicle_view().has_been_resprayed().set(1);
        }
        self.call_off_chase();
    }

    /// Bomb shops, open: the bomb fitting starts or is refused.
    fn bomb_open(self) {
        if is_static_player_car_entirely_inside(self.into()) == 0 || player_vehicle().is_null() {
            return;
        }
        let sub = player_vehicle_view().sub_kind().read();
        if sub == VehicleKind::Bike || sub == VehicleKind::Bmx {
            return;
        }
        if player_vehicle_view().bomb_on_board().get() != 0 {
            message(TEXT_KEY_BOMB_ALREADY_FITTED);
            self.set_state(DoorState::WaitingForPlayerToExit);
            audio(AE_FRONTEND_CAR_ALREADY_RIGGED);
            return;
        }
        if BOMBS_ARE_FREE.get() == 0 && money().read() < BOMB_COST {
            message(TEXT_KEY_BOMB_NO_MONEY);
            self.set_state(DoorState::WaitingForPlayerToExit);
            audio(AE_FRONTEND_CAR_NO_CASH);
            return;
        }
        self.set_state(DoorState::Closing);
        pad_lock(true);
        wanted_hold(true);
    }

    /// Bomb shops, closed: the bomb is fitted when the timer opens the door.
    fn bomb_closed(self, ty: u8) {
        if now() <= self.time_to_open().read() {
            return;
        }
        if ty == GARAGE_BOMBSHOP_REMOTE && model_load_state(MODEL_DETONATOR).read() != load_state::LOADED {
            request_model(MODEL_DETONATOR, 2);
            return;
        }
        match ty {
            GARAGE_BOMBSHOP_TIMED => audio(AE_FRONTEND_CAR_FIT_BOMB_TIMED),
            GARAGE_BOMBSHOP_ENGINE => audio(AE_FRONTEND_CAR_FIT_BOMB_BOOBY_TRAPPED),
            GARAGE_BOMBSHOP_REMOTE => audio(AE_FRONTEND_CAR_FIT_BOMB_REMOTE_CONTROLLED),
            _ => {}
        }
        self.set_state(DoorState::Opening);
        if BOMBS_ARE_FREE.get() == 0 {
            charge(BOMB_COST);
        }
        let v = player_vehicle();
        if !v.is_null()
            && (player_vehicle_view().kind().read() == VehicleKind::Automobile
                || player_vehicle_view().kind().read() == VehicleKind::Bike)
        {
            let vehicle = player_vehicle_view();
            let bits = vehicle.bomb_light_rope_bits().read();
            vehicle.bomb_light_rope_bits().write((bits & !7) | (self.kind().read().wrapping_sub(1) & 7));
            let ped = find_player_ped(-1);
            player_vehicle_view().who_installed_bomb_on_me().write(Some(Ped::from(ped)));
            if self.kind().read() == GARAGE_BOMBSHOP_REMOTE {
                give_player_detonator();
            }
            increment_stat(STAT_KGS_OF_EXPLOSIVES_USED, 10.0);
        }
        let pad_mode = || i32::from(Pad::from(get_pad(0)).mode().read() as u16);
        match self.kind().read() {
            GARAGE_BOMBSHOP_TIMED => match pad_mode() {
                0..=2 => help(TEXT_KEY_TIMED_BOMB_HELP),
                3 => help(TEXT_KEY_TIMED_BOMB_HELP_ALT),
                _ => {}
            },
            GARAGE_BOMBSHOP_ENGINE => match pad_mode() {
                0..=2 => help(TEXT_KEY_ENGINE_BOMB_HELP),
                3 => help(TEXT_KEY_ENGINE_BOMB_HELP_ALT),
                _ => {}
            },
            GARAGE_BOMBSHOP_REMOTE => help(TEXT_KEY_REMOTE_BOMB_HELP),
            _ => {}
        }
    }

    /// The target vehicle, driven by the player, within `limit` (squared) of the box opens the door.
    fn target_arrives(self, limit: Global<f32>) {
        let target = self.target_car().read();
        if player_vehicle() != target.map_or(GPtr::NULL, Into::into) || target.is_none() {
            return;
        }
        if !ge(self.vehicle_box_dist(), x(limit.get())) {
            self.set_state(DoorState::Opening);
        }
    }

    /// Mission garage, open: far away, the door closes on an untouched garage; near, it closes once the target
    /// is parked inside and the player is 2 outside.
    fn mission_open(self) {
        if !le(self.centre_dist_sq(), x(FAR_RANGE_SQ.get())) {
            if FRAME_COUNTER.get() & 0x1F != 0 {
                return;
            }
            if let Some(target) = self.target_car().read() {
                if self.is_entity_touching_3d(target.into()) != 0 {
                    return;
                }
            }
            self.flags().update(|f| f | GarageFlags::CLOSING_WITHOUT_TARGET_CAR);
            self.set_state(DoorState::Closing);
            return;
        }
        let target = self.target_car().read();
        if player_vehicle() == target.map_or(GPtr::NULL, Into::into) {
            return;
        }
        let Some(target) = target else {
            return;
        };
        if is_entity_entirely_inside_3d(self.into(), target.into(), 0.0) == 0 {
            return;
        }
        let who = if !player_vehicle().is_null() { player_vehicle() } else { find_player_ped(-1) };
        if is_entity_entirely_outside(self.into(), who, 2.0) == 0 {
            return;
        }
        pad_lock(true);
        wanted_hold(true);
        self.flags().update(|f| f - GarageFlags::CLOSING_WITHOUT_TARGET_CAR);
        self.set_state(DoorState::Closing);
    }

    /// Collect garages, open: far away the door closes; near, it closes on the target parked by the player with
    /// nothing blocking.
    fn collect_open(self) {
        if !le(self.centre_dist_sq(), x(FAR_RANGE_SQ.get())) || !self.target_car().is_some() {
            self.flags().update(|f| f | GarageFlags::CLOSING_WITHOUT_TARGET_CAR);
            self.set_state(DoorState::Closing);
            return;
        }
        if self.target_car().get().ptr() != player_vehicle() {
            return;
        }
        if is_static_player_car_entirely_inside(self.into()) == 0 || self.is_any_car_blocking_door() != 0 {
            return;
        }
        pad_lock(true);
        wanted_hold(true);
        self.flags().update(|f| f - GarageFlags::CLOSING_WITHOUT_TARGET_CAR);
        self.set_state(DoorState::Closing);
    }

    /// Closing of the mission garage (crusher: destroys the target) and the collect garages (2 s timer).
    fn mission_closing(self, collect: bool) {
        if let Some(target) = self.target_car().read() {
            self.throw_cars_near_door_out(target.into());
        }
        if self.slide_door_closed() == 0 {
            return;
        }
        if self.flags().read().contains(GarageFlags::CLOSING_WITHOUT_TARGET_CAR) {
            self.set_state(DoorState::Closed);
            return;
        }
        if let Some(target) = self.target_car().read() {
            self.set_state(DoorState::ClosedDroppedCar);
            if collect {
                self.time_to_open().write(now().wrapping_add(2000));
            } else {
                destroy_vehicle_and_occupants(target.into());
            }
            self.target_car().write(None);
        } else {
            self.set_state(DoorState::Closed);
        }
        pad_lock(false);
        wanted_hold(false);
    }

    /// Hideouts, open: closes behind the player.
    fn hideout_open(self) {
        let d = self.player_box_dist();
        let l1e0 = d.to_f32();
        let check_blocking = if !le(d, x(HIDEOUT_CLOSE_RANGE_SQ.get())) {
            true
        } else if le(x(l1e0), x(HIDEOUT_INSIDE_RANGE_SQ.get())) {
            false
        } else {
            let v = player_vehicle();
            v.is_null() || player_vehicle_view().sub_kind().read() == VehicleKind::Bmx
        };
        if check_blocking && self.is_any_car_blocking_door() == 0 {
            self.set_state(DoorState::Closing);
            return;
        }
        if !player_vehicle().is_null() {
            let need = if self.kind().read() != GARAGE_SAFEHOUSE_GANTON { 4 } else { 2 };
            if self.count_cars_inside(player_vehicle()) >= need
                && is_player_entirely_outside(self.into(), 0.25) & 0xFF != 0
            {
                self.set_state(DoorState::Closing);
                return;
            }
        }
        if le(x(l1e0), x(HIDEOUT_FAR_RANGE_SQ.get())) {
            return;
        }
        self.set_state(DoorState::Closing);
        self.remove_cars_blocking_door_not_inside();
    }

    /// Hideouts, closing: once shut with the player outside, the cars are stored.
    fn hideout_closing(self) {
        self.slide_door_closed();
        if is_player_entirely_outside(self.into(), 0.0) & 0xFF == 0 {
            self.set_state(DoorState::Opening);
            return;
        }
        if x(self.door_position().read()).fcom(x(ZERO.get())).test_parity(0x44) {
            return;
        }
        self.set_state(DoorState::Closed);
        let ty = self.kind().read();
        if ty == GARAGE_HANGAR_AT400 {
            return;
        }
        self.store_and_remove_cars_for_this_hide_out(safe_house(ty).into(), 4);
    }

    /// Hideouts, closed: opens for the arriving player unless full.
    fn hideout_closed(self) {
        if ge(x(coors()[2]), x(MAX_PLAYER_Z.get())) {
            return;
        }
        let d = self.player_box_dist();
        // not below 12.25: also within 10 and not on a BMX
        if d.fcom(x(HIDEOUT_ARRIVAL_RANGE_SQ.get())).test_parity(5)
            && (ge(d, x(HIDEOUT_OPEN_RANGE_SQ.get()))
                || player_vehicle().is_null()
                || player_vehicle_view().sub_kind().read() == VehicleKind::Bmx)
        {
            return;
        }
        let ty = self.kind().read();
        if !player_vehicle().is_null() && ty != GARAGE_HANGAR_AT400 {
            let need = if ty != GARAGE_SAFEHOUSE_GANTON { 4 } else { 2 };
            if count_cars_in_hideout(ty) >= need {
                self.full_hideout_help();
                return;
            }
        }
        let ty = self.kind().read();
        if ty != GARAGE_HANGAR_AT400 && self.restore_cars_for_this_hide_out(safe_house(ty).into()) == 0 {
            return;
        }
        self.set_state(DoorState::Opening);
    }

    /// A full hideout shows its help text when a door is within 5 of the player's vehicle, at most every 18 s,
    /// unless the vehicle has a bike or boat appearance (3, 5).
    fn full_hideout_help(self) {
        let mut a = 0u32;
        let mut b = 0u32;
        self.find_doors_with_garage(
            GPtr::<u32>::cast::<u8>(GPtr::from_raw(&mut a)),
            GPtr::<u32>::cast::<u8>(GPtr::from_raw(&mut b)),
        );
        let near = |d: u32| d != 0 && !ge(door_dist(Object::from(GPtr::<u8>::from_addr(d as usize))), x(FULL_HIDEOUT_DOOR_RANGE_SQ.get()));
        if !near(a) && !near(b) {
            return;
        }
        if now().wrapping_sub(LAST_TIME_HELP_MESSAGE.get()) <= 18000 {
            return;
        }
        let appearance = get_vehicle_appearance(player_vehicle()) as i32;
        if appearance == 3 || get_vehicle_appearance(player_vehicle()) as i32 == 5 {
            return;
        }
        help(TEXT_KEY_HIDEOUT_FULL);
        LAST_TIME_HELP_MESSAGE.set(now());
    }

    /// Whether the player stands below the roof (top - 2) and above the base.
    fn player_below_roof(self) -> bool {
        let z = coors()[2];
        if le(x(self.top_z().read()).fsub_m(ROOF_MARGIN.get()), x(z)) {
            return false;
        }
        let z = coors()[2];
        !le(x(z), x(self.base().z().read()))
    }

    /// Impounds, open / closing: beyond 65 or outside the height range the cars are stored (3 slots) and the
    /// door shuts.
    fn small_hideout_open(self) {
        let d = self.player_box_dist().to_f32();
        let inside = self.player_below_roof();
        if le(x(d), x(SMALL_HIDEOUT_CLOSE_RANGE_SQ.get())) && inside && self.door_state().read() != DoorState::Closing {
            return;
        }
        self.set_state(DoorState::Closed);
        self.store_cars_in_hideout(safe_house(self.kind().read()).into(), 3);
    }

    /// Impounds, closed: within 60 and below the roof the cars come back.
    fn small_hideout_closed(self) {
        let d = self.player_box_dist().to_f32();
        let inside = self.player_below_roof();
        if ge(x(d), x(SMALL_HIDEOUT_OPEN_RANGE_SQ.get())) || !inside {
            return;
        }
        self.place_stored_cars(safe_house(self.kind().read()).into());
        if self.restore_stored_cars(safe_house(self.kind().read()).into()) != 0 {
            self.set_state(DoorState::Open);
        }
    }
}

/// New colours for a vehicle without a fixed paint job or remap; true when they differ (then ten paint
/// particles in the new primary colour).
fn repaint(vehicle: Vehicle) -> bool {
    // the automobile's flag byte is sa-veh's view
    if rd::<u8>(vehicle.into(), 0x868) & 2 != 0 || get_remap_index(vehicle.into()) as i32 >= 0 {
        return false;
    }
    let mut col = [0u8; 4];
    let p = GPtr::from_raw(col.as_mut_ptr());
    let info = model_infos().at(vehicle.model_index().read() as i16 as usize).get();
    choose_vehicle_colour(info.into(), p, p.byte_add(1), p.byte_add(2), p.byte_add(3), 1);
    let colours = [vehicle.primary_color(), vehicle.secondary_color(), vehicle.tertiary_color(), vehicle.quaternary_color()];
    let changed = (0..4).any(|k| colours[k].read() != col[k]);
    for (field, v) in colours.iter().zip(col) {
        field.write(v);
    }
    set_remap(vehicle.into(), -1);
    if !changed {
        return false;
    }
    let mut mult = [0u32; 8];
    let mp = GPtr::from_raw(mult.as_mut_ptr()).cast::<u8>();
    fx_prt_mult_ctor(
        mp,
        1.0,
        0.0,
        0.0,
        f32::from_bits(0x3F19_999A),
        f32::from_bits(0x3F33_3333),
        1.0,
        f32::from_bits(0x3ECC_CCCD),
    );
    let table = VEHICLE_COLOUR_TABLE.place::<Array<Field<u32>, 128>>();
    let rgb = table.at(usize::from(vehicle.primary_color().read())).read();
    // the particle colour, the first three floats of the `FxPrtMult_c` on this stack (its view is sa-render's)
    wr::<f32>(mp, 0, xi((rgb & 0xFF) as i32).fmul_m(COLOUR_SCALE.get()).to_f32());
    wr::<f32>(mp, 4, xi(((rgb >> 8) & 0xFF) as i32).fmul_m(COLOUR_SCALE.get()).to_f32());
    wr::<f32>(mp, 8, xi(((rgb >> 16) & 0xFF) as i32).fmul_m(COLOUR_SCALE.get()).to_f32());
    let mut vel = [0f32; 3];
    for _ in 0..10 {
        let p = vehicle.position();
        let mut pos = [p.x().read(), p.y().read(), p.z().read()];
        pos[0] = X87::from_f64_exact(random_float_in_range(-3.0, 3.0).to_f64()).fadd_m(pos[0]).to_f32();
        pos[1] = X87::from_f64_exact(random_float_in_range(-3.0, 3.0).to_f64()).fadd_m(pos[1]).to_f32();
        vel[2] = X87::from_f64_exact(random_float_in_range(0.0, f32::from_bits(0x3D4C_CCCD)).to_f64()).to_f32();
        fx_add_particle(
            FX_SMOKE_HUGE.get(),
            GPtr::<f32>::cast::<u8>(GPtr::from_raw(pos.as_mut_ptr())),
            GPtr::<f32>::cast::<u8>(GPtr::from_raw(vel.as_mut_ptr())),
            0.0f32.to_bits(),
            mp,
            (-1.0f32).to_bits(),
            f32::from_bits(0x3F99_999A),
            f32::from_bits(0x3F19_999A),
            0,
        );
    }
    true
}

/// The squared 2D distance of a door object to the player vehicle (y term first).
fn door_dist(door: Object) -> X87 {
    let d1 = door.position();
    let v1 = player_vehicle_view().position();
    let d2 = door.position();
    let v2 = player_vehicle_view().position();
    let d3 = door.position();
    let v3 = player_vehicle_view().position();
    let yy = x(d3.y().read()).fsub_m(v3.y().read()).fmul(x(d2.y().read()).fsub_m(v2.y().read()));
    let xx = x(d2.x().read()).fsub_m(v1.x().read()).fmul(x(d1.x().read()).fsub_m(v1.x().read()));
    yy.fadd(xx)
}

#[hook]
impl Garage {
    /// Lays a safe house's stored cars (at most three, up to the first with model 0) out in a row along the
    /// garage's front axis. Centre `c` = base + (0, 0, 0.5) + `front * len / 2` + `side * side_len / 2` (the
    /// bytes' roundings: each half-axis product is stored, the x sum of the front half stays extended, the z
    /// terms are `len * 0 * 0.5`); `d` = normalised `(front, 0)`, step `k = d * 4`, car `i` at `(c - k) + i * k`,
    /// its packed forward `(i8(ftol(d.y * 100)), i8(ftol(-d.x * 100)), 0)`.
    #[hook(addr = 0x448330, conv = thiscall, name = "FUN_00448330", this = "CGarage",
           expect = "83 EC 2C D9 41 04 8B 01", route = "L2", hazards = "heap-writes",
           note = "CGarage: safe house garages restoring their stored cars (CGarage::Update)")]
    pub fn place_stored_cars(self, cars: GPtr<u8>) {
        use sa_core::bindings::vector_normalise;
        use sa_math::fpu::ftol32;
        let half = || HALF.get();
        let (wa, wb) = (self.front_length().read(), self.side_length().read());
        let half_ax = x(x(self.front().x().read()).fmul_m(wa).to_f32()).fmul_m(half()).to_f32();
        let half_ay = x(self.front().y().read()).fmul_m(wa).fmul_m(half()).to_f32();
        let px = x(half_ax).fadd_m(self.base().x().read());
        let py = x(half_ay).fadd_m(self.base().y().read()).to_f32();
        let pz = x(wa)
            .fmul_m(ZERO.get())
            .fmul_m(half())
            .fadd_m(x(self.base().z().read()).fadd_m(half()).to_f32())
            .to_f32();
        let half_bx = x(x(wb).fmul_m(self.side().x().read()).to_f32()).fmul_m(half()).to_f32();
        let half_by = x(self.side().y().read()).fmul_m(wb).fmul_m(half()).to_f32();
        let half_bz = x(wb).fmul_m(ZERO.get()).fmul_m(half()).to_f32();
        let c = [x(half_bx).fadd(px).to_f32(), x(half_by).fadd_m(py).to_f32(), x(half_bz).fadd_m(pz).to_f32()];
        let mut d = [self.front().x().read(), self.front().y().read(), 0.0f32];
        vector_normalise(GPtr::from_raw(&mut d));
        let fwd = [d[1], x(d[0]).fchs().to_f32()];
        let k = d.map(|v| x(v).fmul_m(STORED_CAR_SPACING.get()).to_f32());
        let s = [0, 1, 2].map(|j| x(c[j]).fsub_m(k[j]).to_f32());
        let cars = StoredCar::from(cars);
        if cars.model_index().read() == 0 {
            return;
        }
        let mut i = 0;
        loop {
            if i >= 3 {
                return;
            }
            let car = cars.offset(i as isize);
            let posn = [car.posn().x(), car.posn().y(), car.posn().z()];
            for j in 0..3 {
                posn[j].write(xi(i).fmul_m(k[j]).fadd_m(s[j]).to_f32());
            }
            car.packed_forward_x().write(ftol32(x(fwd[0]).fmul_m(FORWARD_SCALE.get())) as u8);
            car.packed_forward_y().write(ftol32(x(fwd[1]).fmul_m(FORWARD_SCALE.get())) as u8);
            car.packed_forward_z().write(0);
            i += 1;
            if cars.offset(i as isize).model_index().read() == 0 {
                return;
            }
        }
    }
}

pub const HOOKS: &[HookReg] = &[HOOK_GARAGE_UPDATE, HOOK_GARAGE_PLACE_STORED_CARS];

//! `CGarage` / `CGarages` leaves (PORT-WORLD). Ported from the 1.0 US bytes (gta-reversed `Garage.cpp`,
//! `Garages.cpp`, `docs/re/specs/WORLD/CGarage*.md` as reading aids).

use sa_core::abi::HookReg;
use sa_core::field::{g, rd, wr};
use sa_core::mem::{GPtr, Global};
use sa_core::rdata::{self, ZERO};
use sa_core::timer::FRAME_COUNTER;
use sa_core::view::{Array, Field};
use sa_core::{hook, orig};
use sa_stream::shared::model_infos;
use sa_stream::views::BaseModelInfo;

use super::common::{cam_pos, x, CAMERA_GARAGE_WE_ARE_IN, CAMERA_GARAGE_WE_ARE_IN_FOR_FIRST_PERSON};
use super::replay_playback::{MODE_PLAYBACK, REPLAY_MODE};
use crate::views::{DoorState, Garage, GarageFlags, StoredCar, Vehicle};

pub const MAX_GARAGES: usize = 50;
pub const GARAGE_SIZE: usize = 0xD8;
pub const MAX_SAFE_HOUSES: usize = 20;
pub const MAX_CARS_IN_SAFE_HOUSE: usize = 4;

const _: () = assert!(GARAGE_SIZE == sa_core::layouts::size::CGarage);

sa_core::globals! {
    list GLOBALS;
    /// `CGarages::NumGarages`
    pub static NUM_GARAGES @ 0x96C024: u32 = 0;
    /// `CGarages::bCamShouldBeOutside`
    pub static CAM_SHOULD_BE_OUTSIDE @ 0x96BFE4: u8 = 0;
    /// `CGarages::aGarages` (constructed by the static initialiser 0x849E90)
    pub static GARAGES @ 0x96C048: [u8; MAX_GARAGES * GARAGE_SIZE] = [0; MAX_GARAGES * GARAGE_SIZE];
    /// `CGarages::aCarsInSafeHouse`
    pub static CARS_IN_SAFE_HOUSE @ 0x96ABD8: [u8; MAX_SAFE_HOUSES * MAX_CARS_IN_SAFE_HOUSE * 0x40] =
        [0; MAX_SAFE_HOUSES * MAX_CARS_IN_SAFE_HOUSE * 0x40];
    pub static OLD_GARAGE_WE_WERE_IN @ 0x96BFD8: GPtr<u8> = GPtr::NULL;
    pub static LAST_GARAGE_PLAYER_WAS_IN @ 0x96BFDC: i32 = 0;
    pub static LAST_TIME_HELP_MESSAGE @ 0x96BFE0: u32 = 0;
    pub static CRUSHED_CAR_ID @ 0x96BFE8: i32 = 0;
    pub static CAR_TYPES_COLLECTED @ 0x96BFEC: [u32; 4] = [0; 4];
    pub static POLICE_CARS_COLLECTED @ 0x96BFFC: u32 = 0;
    pub static BANK_VANS_COLLECTED @ 0x96C000: u32 = 0;
    pub static CARS_COLLECTED @ 0x96C004: u32 = 0;
    pub static NO_RESPRAYS @ 0x96C008: u8 = 0;
    pub static RESPRAYS_ARE_FREE @ 0x96C009: u8 = 0;
    pub static BOMBS_ARE_FREE @ 0x96C00A: u8 = 0;
    pub static PLAYER_IN_GARAGE @ 0x96C00B: u8 = 0;
    pub static MESSAGE_NUMBER_IN_STRING @ 0x96C00C: i32 = 0;
    pub static MESSAGE_NUMBER_IN_STRING2 @ 0x96C010: i32 = 0;
    pub static MESSAGE_ID_STRING @ 0x96C014: [u8; 8] = [0; 8];
    pub static MESSAGE_END_TIME @ 0x96C01C: u32 = 0;
    pub static MESSAGE_START_TIME @ 0x96C020: u32 = 0;
    pub static LAST_UPDATED_GARAGE_ID @ 0x96EA78: u32 = 0;
}

/// `eGarageType`.
pub const GARAGE_NONE: u8 = 0;
pub const GARAGE_ONLY_TARGET_VEH: u8 = 1;
pub const GARAGE_BOMBSHOP_TIMED: u8 = 2;
pub const GARAGE_BOMBSHOP_ENGINE: u8 = 3;
pub const GARAGE_BOMBSHOP_REMOTE: u8 = 4;
pub const GARAGE_PAY_N_SPRAY: u8 = 5;
pub const GARAGE_CLOSES_ON_TOUCH: u8 = 11;
pub const GARAGE_OPEN_FOR_TARGET_FREEZE_PLAYER: u8 = 14;
pub const GARAGE_SCRIPT_ONLY_OPEN: u8 = 15;
pub const GARAGE_SAFEHOUSE_GANTON: u8 = 16;
pub const GARAGE_SAFEHOUSE_SANTAMARIA: u8 = 17;
pub const GARAGE_SAFEHOUSE_ROCKSHORE: u8 = 18;
pub const GARAGE_SCRIPT_CONTROLLED: u8 = 19;
pub const GARAGE_STAY_OPEN_WITH_CAR_INSIDE: u8 = 20;
pub const GARAGE_CLOSE_WITH_CAR_DONT_OPEN_AGAIN: u8 = 21;
pub const GARAGE_SCRIPT_OPEN_FREEZE_WHEN_CLOSING: u8 = 23;
pub const GARAGE_SAFEHOUSE_FORTCARSON: u8 = 24;
pub const GARAGE_SAFEHOUSE_MULHOLLAND: u8 = 32;
pub const GARAGE_IMPOUND_LS: u8 = 33;
pub const GARAGE_IMPOUND_LV: u8 = 35;
pub const GARAGE_TUNING_LOCO_LOW_CO: u8 = 36;
pub const GARAGE_TUNING_WHEEL_ARCH_ANGELS: u8 = 37;
pub const GARAGE_TUNING_TRANSFENDER: u8 = 38;
pub const GARAGE_SAFEHOUSE_CALTONHEIGHTS: u8 = 39;
pub const GARAGE_SAFEHOUSE_HASHBURY: u8 = 42;
pub const GARAGE_BURGLARY: u8 = 43;
pub const GARAGE_HANGAR_AT400: u8 = 44;
pub const GARAGE_HANGAR_ABANDONED_AIRPORT: u8 = 45;

/// Door travel per time step unit: the hangars' slow doors, every other garage's.
pub const HANGAR_DOOR_OPEN_SPEED: Global<f32> = rdata::ELEVEN_TEN_THOUSANDTHS;
pub const DOOR_OPEN_SPEED: Global<f32> = rdata::ELEVEN_THOUSANDTHS;
pub const HANGAR_DOOR_CLOSE_SPEED: Global<f32> = rdata::THIRTEEN_TEN_THOUSANDTHS;
pub const DOOR_CLOSE_SPEED: Global<f32> = rdata::THIRTEEN_THOUSANDTHS;
/// How far (on x or y) the camera must be from a garage for the far tidy-up.
const TIDY_UP_DISTANCE: Global<f32> = rdata::FORTY;

/// The model info special type of a garage door.
const SPECIAL_GARAGE_DOOR: u16 = 7;

/// `mod_HandlingManager.m_aVehicleHandling` (0xE0 each; the handling data is sa-veh's)
const HANDLING: usize = 0xC2B9DC;

pub use crate::bindings::is_coop_game_going_on;
pub use crate::bindings::sound_dtor as ae_sound_dtor;
pub use sa_core::bindings::stricmp;
orig! {
    /// `CAEDoorAudioEntity::Reset` (0x4DC6B0)
    pub fn door_audio_reset(e: GPtr<u8>) = thiscall 0x4DC6B0 => unported;
    /// `CBaseModelInfo::AsAtomicModelInfoPtr` (vtable slot 4)
    pub fn as_atomic_model_info_ptr(mi: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x4 => unported;
}

orig! {
    impl Garage {
        pub fn tidy_up_garage(self) = thiscall 0x449C50 => unported;
    }
}

/// `CGarages::aGarages`.
pub fn garages() -> Array<Garage, MAX_GARAGES> {
    GARAGES.place()
}

pub fn garage(i: i32) -> Garage {
    garages().at(i as usize)
}

/// `CGarages::aCarsInSafeHouse[house][car]`.
pub fn cars_in_safe_house() -> Array<Array<StoredCar, MAX_CARS_IN_SAFE_HOUSE>, MAX_SAFE_HOUSES> {
    CARS_IN_SAFE_HOUSE.place()
}

/// The model index of every stored car cleared, car by car across the hideouts (`Init`, `Init_AfterRestart`).
pub fn clear_stored_car_models() {
    for car in 0..MAX_CARS_IN_SAFE_HOUSE {
        for house in cars_in_safe_house().iter() {
            house.at(car).model_index().write(0);
        }
    }
}

#[hook]
impl Garage {
    /// The door audio entity's construction, inlined (that entity is sa-audio's view): no sound, its vtable,
    /// the three words after its sound.
    #[hook(addr = 0x4470E0, conv = thiscall, name = "CGarage::CGarage", expect = "8B C1 33 C9 89 48 60", this = "CGarage")]
    pub fn ctor(self) -> Garage {
        let this = self.into();
        wr::<u32>(this, 0x60, 0);
        wr::<u32>(this, 0x50, 0x0085_998C);
        wr::<u32>(this, 0xCC, 0);
        wr::<u32>(this, 0xD0, 0);
        wr::<u32>(this, 0xD4, 0);
        self
    }

    /// The door audio entity's base vtable, then `~CAESound` of its sound.
    #[hook(addr = 0x447110, conv = thiscall, name = "CGarage::~CGarage", expect = "C7 41 50 88 99 85 00", this = "CGarage")]
    pub fn dtor(self) {
        let this = self.into();
        wr::<u32>(this, 0x50, 0x0085_9988);
        ae_sound_dtor(self.door_audio().ptr().byte_add(8));
    }

    fn door_closed(self) {
        self.door_state().write(DoorState::Closed);
        self.door_position().write(f32::from_bits(0));
    }

    fn door_open(self) {
        self.door_state().write(DoorState::Open);
        self.door_position().write(1.0);
    }

    /// Only the unknown, door and camera flags kept, the door closed flag set, the door state closed, no time
    /// to open; then by type: 1, 6..12, 14..45 closed; 2..5 open; others unchanged.
    #[hook(addr = 0x447600, conv = thiscall, name = "CGarage::InitDoorsAtStart", expect = "8A 41 4E 24 39", this = "CGarage")]
    pub fn init_doors_at_start(self) {
        self.flags().update(|f| f.intersection(GarageFlags::from_bits_retain(0x39)) | GarageFlags::DOOR_CLOSED);
        let i = u32::from(self.kind().read()).wrapping_sub(1);
        self.door_state().write(DoorState::Closed);
        self.time_to_open().write(0);
        if i > 0x2C {
            return;
        }
        match i {
            1..=4 => self.door_open(),
            12 => {}
            _ => self.door_closed(),
        }
    }

    /// Whether the vehicle's handling flags suit the tuning garage: Loco Low Co (bit 25 set), Wheel Arch
    /// Angels (bit 26 set), Transfender (bits 25, 26 clear); false for other types or no vehicle.
    #[hook(addr = 0x447720, conv = thiscall, name = "thunk_FUN_01565260", expect = "E9 3B DB 11 01", this = "CGarage")]
    pub fn vehicle_suits_garage(self, veh: GPtr<u8>) -> u8 {
        if veh.is_null() {
            return 0;
        }
        let model = i32::from(Vehicle::from(veh).model_index().read() as i16);
        let info = model_infos().at(model as usize).get();
        // the vehicle model info's handling id and the handling flags are sa-veh's views
        let handling = g::<u8>(HANDLING).byte_add(isize::from(rd::<u8>(info.into(), 0x4A)) * 0xE0);
        let f = rd::<u32>(handling, 0xD0);
        match self.kind().read() {
            GARAGE_TUNING_LOCO_LOW_CO => (f & 0x0200_0000 != 0) as u8,
            GARAGE_TUNING_WHEEL_ARCH_ANGELS => (f & 0x0400_0000 != 0) as u8,
            GARAGE_TUNING_TRANSFENDER => (f & 0x0600_0000 == 0) as u8,
            _ => 0,
        }
    }

    /// From closed, closing or closed after a crush to opening.
    #[hook(addr = 0x447D50, conv = thiscall, name = "CGarage::OpenThisGarage", expect = "E9 BB FB 11 01", this = "CGarage")]
    pub fn open_this_garage(self) {
        if matches!(self.door_state().read(), DoorState::Closed | DoorState::Closing | DoorState::ClosedDroppedCar) {
            self.door_state().write(DoorState::Opening);
        }
    }

    /// From open or opening to closing.
    #[hook(addr = 0x447D70, conv = thiscall, name = "CGarage::CloseThisGarage", expect = "E9 4B 58 12 01", this = "CGarage")]
    pub fn close_this_garage(self) {
        if matches!(self.door_state().read(), DoorState::Open | DoorState::Opening) {
            self.door_state().write(DoorState::Closing);
        }
    }

    /// Types 2..5, 13: a closed, closing or opening door opens; types 1, 6..12, 14..45: an open, closing or
    /// opening door closes; other types unchanged.
    #[hook(addr = 0x4486C0, conv = thiscall, name = "CGarage::PlayerArrestedOrDied", preserve = "ecx,edx", expect = "0F B6 41 4C 48", this = "CGarage")]
    pub fn player_arrested_or_died(self) {
        let i = u32::from(self.kind().read()).wrapping_sub(1);
        if i > 0x2C {
            return;
        }
        let d = self.door_state().read();
        if matches!(i, 1..=4 | 12) {
            if matches!(d, DoorState::Closed | DoorState::Closing | DoorState::Opening) {
                self.door_state().write(DoorState::Opening);
            }
        } else if matches!(d, DoorState::Open | DoorState::Closing | DoorState::Opening) {
            self.door_state().write(DoorState::Closing);
        }
    }

    /// Between the base and the top in z, then within both lengths along the front and the side directions.
    #[hook(addr = 0x448740, conv = thiscall, name = "CGarage::IsPointInsideGarage-CVector", preserve = "edx", expect = "51 D9 44 24 10", this = "CGarage")]
    pub fn is_point_inside_garage(self, px: f32, py: f32, pz: f32) -> u8 {
        // test ah,5; jnp: false on Less
        if !x(pz).fcom(x(self.base().z().read())).test_parity(0x05) {
            return 0;
        }
        // test ah,0x41; je: false on Greater
        if !x(pz).fcom(x(self.top_z().read())).test_any(0x41) {
            return 0;
        }
        let dy = x(py).fsub_m(self.base().y().read()).to_f32();
        let dx = x(px).fsub_m(self.base().x().read());
        let dxf = dx.to_f32();
        let t1 = dx.fmul_m(self.front().x().read()).fadd(x(dy).fmul_m(self.front().y().read()));
        if !t1.fcom(x(ZERO.get())).test_parity(0x05) || !t1.fcom(x(self.front_length().read())).test_any(0x41) {
            return 0;
        }
        let t2 = x(dxf).fmul_m(self.side().x().read()).fadd(x(dy).fmul_m(self.side().y().read()));
        if !t2.fcom(x(ZERO.get())).test_parity(0x05) || !t2.fcom(x(self.side_length().read())).test_any(0x41) {
            return 0;
        }
        1
    }

    /// [`Garage::is_point_inside_garage`] with the box grown by `m` on every side.
    #[hook(addr = 0x4487D0, conv = thiscall, name = "CGarage::IsPointInsideGarage-CVector-float", preserve = "ecx,edx", expect = "D9 41 08 83 EC 08", this = "CGarage")]
    pub fn is_point_inside_garage_margin(self, px: f32, py: f32, pz: f32, m: f32) -> u8 {
        // (z0 - m) vs z: false on Greater
        if !x(self.base().z().read()).fsub_m(m).fcom(x(pz)).test_any(0x41) {
            return 0;
        }
        // (m + top) vs z: false on Less
        if !x(m).fadd_m(self.top_z().read()).fcom(x(pz)).test_parity(0x05) {
            return 0;
        }
        let dy = x(py).fsub_m(self.base().y().read()).to_f32();
        let dx = x(px).fsub_m(self.base().x().read());
        let dxf = dx.to_f32();
        let t1 = dx.fmul_m(self.front().x().read()).fadd(x(dy).fmul_m(self.front().y().read()));
        let neg_m = x(m).fchs().to_f32();
        if !t1.fcom(x(neg_m)).test_parity(0x05) {
            return 0;
        }
        if !t1.fcom(x(m).fadd_m(self.front_length().read())).test_any(0x41) {
            return 0;
        }
        let t2 = x(dxf).fmul_m(self.side().x().read()).fadd(x(dy).fmul_m(self.side().y().read()));
        if !t2.fcom(x(neg_m)).test_parity(0x05) {
            return 0;
        }
        if !t2.fcom(x(m).fadd_m(self.side_length().read())).test_any(0x41) {
            return 0;
        }
        1
    }
}

/// `CGarages::Init` (0x447120): the statics cleared, then the model index of every stored car.
#[hook(addr = 0x447120, conv = cdecl, name = "CGarages::Init", expect = "53 33 DB 83 C8 FF")]
pub fn init() {
    NUM_GARAGES.set(0);
    MESSAGE_END_TIME.set(0);
    MESSAGE_START_TIME.set(0);
    CARS_COLLECTED.set(0);
    BANK_VANS_COLLECTED.set(0);
    POLICE_CARS_COLLECTED.set(0);
    for slot in CAR_TYPES_COLLECTED.place::<Array<Field<u32>, 4>>().iter() {
        slot.write(0);
    }
    LAST_TIME_HELP_MESSAGE.set(0);
    PLAYER_IN_GARAGE.set(0);
    BOMBS_ARE_FREE.set(0);
    CRUSHED_CAR_ID.set(-1);
    LAST_GARAGE_PLAYER_WAS_IN.set(-1);
    NO_RESPRAYS.set(0);
    clear_stored_car_models();
}

/// `CGarages::Shutdown` (stub 0x4471B0 → 0x1566E00): `NumGarages` = 0, `Reset` of all 50 door audio
/// entities.
#[hook(addr = 0x4471B0, conv = cdecl, name = "CGarages::Shutdown", expect = "E9 4B FC 11 01")]
pub fn shutdown() {
    NUM_GARAGES.set(0);
    for garage in garages().iter() {
        door_audio_reset(garage.door_audio().ptr());
    }
}

/// `CGarages::GetGarageNumberByName(const char*)` (stub 0x447680 → 0x156DCF0): `_stricmp` against the
/// names; -1 when none.
#[hook(addr = 0x447680, conv = cdecl, name = "CGarages::GetGarageNumberByName", expect = "E9 6B 66 12 01")]
pub fn get_garage_number_by_name(name: GPtr<u8>) -> i16 {
    if NUM_GARAGES.get() == 0 {
        return -1;
    }
    let mut i: i16 = 0;
    loop {
        if stricmp(name, garage(i32::from(i)).name().ptr()) == 0 {
            return i;
        }
        i = i.wrapping_add(1);
        if (i32::from(i) as u32) >= NUM_GARAGES.get() {
            return -1;
        }
    }
}

/// `CGarages::ChangeGarageType(int16, uint8 type, uint32)` (stub 0x4476D0 → 0x1561690).
#[hook(addr = 0x4476D0, conv = cdecl, name = "CGarages::ChangeGarageType", expect = "E9 BB 9F 11 01")]
pub fn change_garage_type(idx: i16, ty: u8) {
    let garage = garage(i32::from(idx));
    garage.kind().write(ty);
    if ty < 2 {
        garage.door_closed();
    } else if ty <= GARAGE_PAY_N_SPRAY {
        if garage.door_state().read() == DoorState::Closed {
            garage.door_open();
        }
    } else if ty != GARAGE_BURGLARY {
        garage.door_closed();
    }
}

/// `CGarages::DeActivateGarage(int16)` (stub 0x447CB0 → 0x1563E70).
#[hook(addr = 0x447CB0, conv = cdecl, name = "CGarages::DeActivateGarage", expect = "E9 BB C1 11 01")]
pub fn deactivate_garage(idx: i16) {
    garage(i32::from(idx)).flags().update(|f| f | GarageFlags::INACTIVE);
}

/// `CGarages::ActivateGarage(int16)` (stub 0x447CD0 → 0x15677F0): active again; a closes-on-touch garage
/// with a closed door starts opening.
#[hook(addr = 0x447CD0, conv = cdecl, name = "CGarages::ActivateGarage", expect = "E9 1B FB 11 01")]
pub fn activate_garage(idx: i16) {
    let garage = garage(i32::from(idx));
    garage.flags().update(|f| f - GarageFlags::INACTIVE);
    if garage.kind().read() == GARAGE_CLOSES_ON_TOUCH && garage.door_state().read() == DoorState::Closed {
        garage.door_state().write(DoorState::Opening);
    }
}

/// `CGarages::IsGarageOpen(int16)` (stub 0x447D00 → 0x156D2D0): open, or open waiting for the player to
/// leave.
#[hook(addr = 0x447D00, conv = cdecl, name = "CGarages::IsGarageOpen", expect = "E9 CB 55 12 01")]
pub fn is_garage_open(idx: i16) -> u8 {
    matches!(garage(i32::from(idx)).door_state().read(), DoorState::Open | DoorState::WaitingForPlayerToExit) as u8
}

/// `CGarages::IsGarageClosed(int16)` (stub 0x447D30 → 0x1560F70).
#[hook(addr = 0x447D30, conv = cdecl, name = "CGarages::IsGarageClosed", expect = "E9 3B 92 11 01")]
pub fn is_garage_closed(idx: i16) -> u8 {
    (garage(i32::from(idx)).door_state().read() == DoorState::Closed) as u8
}

/// `CGarages::CameraShouldBeOutside` (stub 0x448650 → 0x1565080).
#[hook(addr = 0x448650, conv = cdecl, name = "CGarages::CameraShouldBeOutside", expect = "E9 2B CA 11 01")]
pub fn camera_should_be_outside() -> u8 {
    CAM_SHOULD_BE_OUTSIDE.get()
}

/// `CGarages::IsModelIndexADoor(int32)` (0x448AF0): an atomic model info (slot 4, called twice) of the garage
/// door special type.
#[hook(addr = 0x448AF0, conv = cdecl, name = "CGarages::IsModelIndexADoor", expect = "8B 44 24 04 85 C0")]
pub fn is_model_index_a_door(model: i32) -> u8 {
    if model < 0 {
        return 0;
    }
    let Some(info) = model_infos().at(model as usize).read() else {
        return 0;
    };
    if as_atomic_model_info_ptr(info.into()).is_null() {
        return 0;
    }
    let atomic = BaseModelInfo::from(as_atomic_model_info_ptr(info.into()));
    (atomic.special_type().get() == SPECIAL_GARAGE_DOOR) as u8
}

/// `CGarages::AllRespraysCloseOrOpen(bool)` (stub 0x448B30 → 0x1563A10): the door of every Pay 'n' Spray
/// open or closed.
#[hook(addr = 0x448B30, conv = cdecl, name = "CGarages::AllRespraysCloseOrOpen", expect = "E9 DB AE 11 01")]
pub fn all_resprays_close_or_open(open: u8) {
    let n = NUM_GARAGES.get();
    for i in 0..n {
        let garage = garage(i as i32);
        if garage.kind().read() == GARAGE_PAY_N_SPRAY {
            garage.door_state().write(if open != 0 { DoorState::Open } else { DoorState::Closed });
        }
    }
}

/// `|cam[k] - bound|` as the original computes it (sign test against 0, `fchs` of a recomputed difference
/// when negative), compared with 40: true when above (`TidyUpGarage`).
fn far_on_axis(cam: GPtr<f32>, k: i32, bound: Field<f32>) -> bool {
    let d = x(cam.wrapping_index(k).read()).fsub_m(bound.read());
    let a = if !d.fcom(x(ZERO.get())).test_parity(0x05) { d.fchs() } else { d };
    !a.fcom(x(TIDY_UP_DISTANCE.get())).test_any(0x41)
}

/// `CGarages::Update` (0x44C8C0): not during replay playback or a co-op game; camera-outside flag 0, the
/// camera's garage remembered and cleared, `CGarage::Update(i)` of every garage with a type; every 16th
/// frame (counter & 15 == 12) the next garage in turn is tidied: `TidyUpGarage` when the camera is more than
/// 40 away on x or y from its smallest x / y, else `TidyUpGarageClose`.
#[hook(addr = 0x44C8C0, conv = cdecl, name = "CGarages::Update", expect = "80 3D 88 30 A4 00 01")]
pub fn update() {
    if REPLAY_MODE.get() == MODE_PLAYBACK {
        return;
    }
    if is_coop_game_going_on() != 0 {
        return;
    }
    CAM_SHOULD_BE_OUTSIDE.set(0);
    OLD_GARAGE_WE_WERE_IN.set(CAMERA_GARAGE_WE_ARE_IN.get());
    CAMERA_GARAGE_WE_ARE_IN.set(GPtr::NULL);
    CAMERA_GARAGE_WE_ARE_IN_FOR_FIRST_PERSON.set(GPtr::NULL);
    for i in 0..MAX_GARAGES as i32 {
        if garage(i).kind().read() != GARAGE_NONE {
            garage(i).update(i);
        }
    }
    if FRAME_COUNTER.get() as u8 & 0xF != 0xC {
        return;
    }
    let mut n = LAST_UPDATED_GARAGE_ID.get().wrapping_add(1);
    LAST_UPDATED_GARAGE_ID.set(n);
    if n >= MAX_GARAGES as u32 {
        n = 0;
        LAST_UPDATED_GARAGE_ID.set(0);
    }
    let garage = garage(n as i32);
    if garage.kind().read() == GARAGE_NONE {
        return;
    }
    let cam = cam_pos();
    if far_on_axis(cam, 0, garage.min_x()) || far_on_axis(cam, 1, garage.min_y()) {
        garage.tidy_up_garage();
    } else {
        garage.tidy_up_garage_close();
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_UPDATE,
    HOOK_GARAGE_CTOR,
    HOOK_GARAGE_DTOR,
    HOOK_INIT,
    HOOK_SHUTDOWN,
    HOOK_GARAGE_INIT_DOORS_AT_START,
    HOOK_GET_GARAGE_NUMBER_BY_NAME,
    HOOK_CHANGE_GARAGE_TYPE,
    HOOK_GARAGE_VEHICLE_SUITS_GARAGE,
    HOOK_DEACTIVATE_GARAGE,
    HOOK_ACTIVATE_GARAGE,
    HOOK_IS_GARAGE_OPEN,
    HOOK_IS_GARAGE_CLOSED,
    HOOK_GARAGE_OPEN_THIS_GARAGE,
    HOOK_GARAGE_CLOSE_THIS_GARAGE,
    HOOK_CAMERA_SHOULD_BE_OUTSIDE,
    HOOK_GARAGE_PLAYER_ARRESTED_OR_DIED,
    HOOK_GARAGE_IS_POINT_INSIDE_GARAGE,
    HOOK_GARAGE_IS_POINT_INSIDE_GARAGE_MARGIN,
    HOOK_IS_MODEL_INDEX_A_DOOR,
    HOOK_ALL_RESPRAYS_CLOSE_OR_OPEN,
];

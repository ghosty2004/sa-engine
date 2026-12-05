//! The damage manager of a car: engine, wheel, door, light and panel states, packed in 24 bytes (the
//! aeroplane components 12.. reuse the panel word with 2-bit fields). Ported from the 1.0 US bytes;
//! gta-reversed `DamageManager.cpp` as a reading aid.

use sa_core::mem::Global;
use sa_core::rdata::{THREE_FIFTHS};
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::view::{Field, View};
use sa_core::hook;

use crate::common::{ftol32, jne_mask, rand_at, rand_frac, x};
use crate::views::{Automobile, AutomobileFlags, DamageManager};

pub use crate::bindings::car_set_panel_damage as set_bumper_damage;
pub use sa_world::bindings::automobile_set_panel_damage as set_panel_damage;
pub use sa_world::bindings::set_door_damage;
pub use sa_world::bindings::door_open;

sa_core::globals! {
    list GLOBALS;
    pub static PANEL_DAMAGE_MULTIPLIER_BY_GROUP @ 0x8D32A0: [f32; 10] =
        [2.5, 1.25, 3.2, 1.4, 2.5, 2.8, 0.5, 1.2, 0.87, 0.2];
}

pub const MINUS_THREE: Global<f32> = sa_core::rdata::MINUS_THREE;

const DOOR_MISSING: u8 = 4;
const ENGINE_STATUS_MAX: u8 = 0xFA;
const COMPONENT_WINDSCREEN: i32 = 0xF;
const PANEL_WINDSCREEN: u8 = 4;

impl DamageManager {
    /// The four wheel statuses as the one dword the original stores.
    fn wheels_status_word(self) -> Field<u32> {
        Field::at(self.wheels_status().ptr())
    }

    /// Doors 0..3 as one dword and doors 4 and 5 as one word, the stores the original makes.
    fn doors_status_low(self) -> Field<u32> {
        Field::at(self.doors_status().ptr())
    }

    fn doors_status_high(self) -> Field<u16> {
        Field::at(self.doors_status().at(4).ptr())
    }

    /// The door status a car-node component 8..11 stands for (jump tables 0x6C2288 / 0x6C221C).
    fn door_status_of_component(self, component: i32) -> Option<Field<u8>> {
        let door = match component.wrapping_sub(8) {
            0 => 3,
            1 => 5,
            2 => 2,
            3 => 4,
            _ => return None,
        };
        Some(self.doors_status().at(door))
    }
}

/// The shift of an aeroplane component's 2-bit status (8-bit arithmetic, as the original).
fn aeroplane_shift(component: u32) -> u8 {
    (component as u8).wrapping_sub(0xC).wrapping_shl(1)
}

#[hook]
impl DamageManager {
    /// `rep stosd` over the whole object; returns `this`.
    #[hook(addr = 0x6A0520, conv = thiscall, name = "CDamageManager::Init", expect = "8B D1 57 33 C0", this = "CDamageManager")]
    pub fn init(self) -> GPtr<u8> {
        for k in 0..6 {
            Field::<u32>::at(self.ptr().byte_add(4 * k)).write(0);
        }
        self.ptr()
    }

    /// The wheel damage effect and the padding byte stay.
    #[hook(addr = 0x6C20E0, conv = thiscall, name = "CDamageManager::ResetDamageStatus", expect = "33 C0 88 41 04", this = "CDamageManager")]
    pub fn reset_damage_status(self) {
        self.engine_status().write(0);
        self.wheels_status_word().write(0);
        self.doors_status_low().write(0);
        self.doors_status_high().write(0);
        self.lights_status().write(0);
        self.panels_status().write(0);
    }

    #[hook(addr = 0x6A04E0, conv = thiscall, name = "CDamageManager::ResetDamageStatusAndWheelDamage", expect = "56 8B F1 E8 F8 1B 02 00", this = "CDamageManager")]
    pub fn reset_damage_status_and_wheel_damage(self) -> GPtr<u8> {
        self.reset_damage_status();
        self.wheel_damage_effect().write(0.5);
        self.ptr()
    }

    #[hook(addr = 0x6C22C0, conv = thiscall, name = "CDamageManager::GetEngineStatus", expect = "0F B6 41 04 C3", this = "CDamageManager")]
    pub fn get_engine_status(self) -> u32 {
        u32::from(self.engine_status().read())
    }

    /// Clamped with an unsigned compare.
    #[hook(addr = 0x6C22A0, conv = thiscall, name = "CDamageManager::SetEngineStatus", expect = "8B 44 24 04 3D FA 00 00 00", this = "CDamageManager")]
    pub fn set_engine_status(self, status: u32) {
        self.engine_status().write(if status > u32::from(ENGINE_STATUS_MAX) { ENGINE_STATUS_MAX } else { status as u8 });
    }

    /// `xor al, al`: EAX's upper bytes are the caller's, callers test AL.
    #[hook(addr = 0x6C23B0, conv = thiscall, name = "CDamageManager::ProgressEngineDamage", expect = "32 C0 C2 04 00", this = "CDamageManager")]
    pub fn progress_engine_damage(self, _unused: u32) -> u8 {
        0
    }

    /// No range check.
    #[hook(addr = 0x6C21B0, conv = thiscall, name = "CDamageManager::GetWheelStatus", expect = "8B 44 24 04 0F B6 44 08 05", this = "CDamageManager")]
    pub fn get_wheel_status(self, wheel: i32) -> u32 {
        u32::from(self.wheels_status().at(wheel as usize).read())
    }

    /// No range check.
    #[hook(addr = 0x6C21A0, conv = thiscall, name = "CDamageManager::SetWheelStatus", expect = "8A 44 24 08 8B 54 24 04", this = "CDamageManager")]
    pub fn set_wheel_status(self, wheel: i32, status: u32) {
        self.wheels_status().at(wheel as usize).write(status as u8);
    }

    /// A burst wheel (2) stays burst (false); otherwise one step on (true).
    #[hook(addr = 0x6C2440, conv = thiscall, name = "CDamageManager::ProgressWheelDamage", expect = "0F B6 44 24 04", this = "CDamageManager")]
    pub fn progress_wheel_damage(self, wheel: u32) -> u8 {
        let status = self.wheels_status().at((wheel & 0xFF) as usize);
        let s = status.read();
        if s == 2 {
            return 0;
        }
        status.write(s.wrapping_add(1));
        1
    }

    /// Doors past the sixth read as missing.
    #[hook(addr = 0x6C2230, conv = thiscall, name = "CDamageManager::GetDoorStatus", expect = "8B 44 24 04 85 C0", this = "CDamageManager")]
    pub fn get_door_status(self, door: i32) -> u32 {
        if (0..6).contains(&door) {
            u32::from(self.doors_status().at(door as usize).read())
        } else {
            u32::from(DOOR_MISSING)
        }
    }

    #[hook(addr = 0x6C21C0, conv = thiscall, name = "CDamageManager::SetDoorStatus-", expect = "8B 44 24 04 85 C0", this = "CDamageManager")]
    pub fn set_door_status(self, door: i32, status: u32) {
        if (0..6).contains(&door) {
            self.doors_status().at(door as usize).write(status as u8);
        }
    }

    #[hook(addr = 0x6C2250, conv = thiscall, name = "CDamageManager::GetDoorStatus_Component", expect = "8B 44 24 04 83 C0 F8", this = "CDamageManager")]
    pub fn get_door_status_component(self, component: i32) -> u32 {
        self.door_status_of_component(component).map_or(u32::from(DOOR_MISSING), |s| u32::from(s.read()))
    }

    #[hook(addr = 0x6C21E0, conv = thiscall, name = "CDamageManager::SetDoorStatus_Component", expect = "8B 44 24 04 83 C0 F8", this = "CDamageManager")]
    pub fn set_door_status_component(self, component: i32, status: u32) {
        if let Some(s) = self.door_status_of_component(component) {
            s.write(status as u8);
        }
    }

    /// The shift is computed in 8 bits (`light * 2` in CL).
    #[hook(addr = 0x6C2130, conv = thiscall, name = "CDamageManager::GetLightStatus", expect = "8B C1 8B 40 10", this = "CDamageManager")]
    pub fn get_light_status(self, light: u32) -> u32 {
        let shift = (light as u8).wrapping_shl(1);
        self.lights_status().read().wrapping_shr(u32::from(shift)) & 3
    }

    #[hook(addr = 0x6C2100, conv = thiscall, name = "CDamageManager::SetLightStatus", expect = "8A 44 24 04 D0 E0", this = "CDamageManager")]
    pub fn set_light_status(self, light: u32, status: u32) {
        let shift = u32::from((light as u8).wrapping_shl(1));
        let v = (!3u32.wrapping_shl(shift) & self.lights_status().read()) | status.wrapping_shl(shift);
        self.lights_status().write(v);
    }

    #[hook(addr = 0x6C2180, conv = thiscall, name = "CDamageManager::GetPanelStatus", expect = "8B C1 8B 40 14", this = "CDamageManager")]
    pub fn get_panel_status(self, panel: u32) -> u32 {
        let shift = (panel as u8).wrapping_shl(2);
        self.panels_status().read().wrapping_shr(u32::from(shift)) & 0xF
    }

    #[hook(addr = 0x6C2150, conv = thiscall, name = "CDamageManager::SetPanelStatus", expect = "8A 44 24 04 C0 E0 02", this = "CDamageManager")]
    pub fn set_panel_status(self, panel: u32, status: u32) {
        let shift = u32::from((panel as u8).wrapping_shl(2));
        let v = (!0xFu32.wrapping_shl(shift) & self.panels_status().read()) | status.wrapping_shl(shift);
        self.panels_status().write(v);
    }

    #[hook(addr = 0x6C2300, conv = thiscall, name = "CDamageManager::GetAeroplaneCompStatus", expect = "8B C1 8B 40 14", this = "CDamageManager")]
    pub fn get_aeroplane_comp_status(self, component: u32) -> u32 {
        self.panels_status().read().wrapping_shr(u32::from(aeroplane_shift(component))) & 3
    }

    #[hook(addr = 0x6C22D0, conv = thiscall, name = "CDamageManager::SetAeroplaneCompStatus", expect = "8A 44 24 04 2C 0C", this = "CDamageManager")]
    pub fn set_aeroplane_comp_status(self, component: u32, status: u32) {
        let shift = u32::from(aeroplane_shift(component));
        let v = (!3u32.wrapping_shl(shift) & self.panels_status().read()) | status.wrapping_shl(shift);
        self.panels_status().write(v);
    }

    /// A damaged component (2) stays (false); otherwise one step on. The false path leaves EAX = the
    /// shifted panel word with AL = 0 (callers test AL).
    #[hook(addr = 0x6C2460, conv = thiscall, name = "CDamageManager::ProgressAeroplaneDamage", expect = "8B D1 8A 4C 24 04", this = "CDamageManager")]
    pub fn progress_aeroplane_damage(self, component: u32) -> u8 {
        let shift = u32::from(aeroplane_shift(component));
        let s = (self.panels_status().read().wrapping_shr(shift) as u8) & 3;
        if s == 2 {
            return 0;
        }
        let v = (!3u32.wrapping_shl(shift) & self.panels_status().read()) | u32::from(s + 1).wrapping_shl(shift);
        self.panels_status().write(v);
        1
    }

    /// A smashed panel (3) stays; a damaged one (2) advances one time in eight (the windscreen one in
    /// two); otherwise one step on.
    #[hook(addr = 0x6C23C0, conv = thiscall, name = "CDamageManager::ProgressPanelDamage", expect = "8A 44 24 04 53", this = "CDamageManager")]
    pub fn progress_panel_damage(self, panel: u32) -> u8 {
        let panel = panel as u8;
        let shift = u32::from(panel.wrapping_shl(2));
        let s = (self.panels_status().read().wrapping_shr(shift) as u8) & 0xF;
        if s == 2 {
            if panel == PANEL_WINDSCREEN {
                if rand_at(0x6C23E7) & 1 != 0 {
                    return 0;
                }
            } else if rand_at(0x6C23F7) & 7 != 0 {
                return 0;
            }
        } else if s == 3 {
            return 0;
        }
        let v = (!0xFu32.wrapping_shl(shift) & self.panels_status().read()) | u32::from(s.wrapping_add(1)).wrapping_shl(shift);
        self.panels_status().write(v);
        1
    }

    /// An intact or swinging door is opened and becomes damaged; a damaged one is bashed; a bashed one
    /// comes off one time in eight. Statuses above 4 are rewritten unchanged (true).
    #[hook(addr = 0x6C2320, conv = thiscall, name = "CDamageManager::ProgressDoorDamage", expect = "53 56 0F B6 74 24 0C", this = "CDamageManager")]
    pub fn progress_door_damage(self, door: u32, car: Automobile) -> u8 {
        let door = door & 0xFF;
        if door >= 6 {
            return 0;
        }
        let status = self.doors_status().at(door as usize);
        let next = match status.read() {
            DOOR_MISSING => return 0,
            0 | 1 => {
                door_open(car.doors().at(door as usize).into(), 0.0);
                2
            }
            2 => 3,
            3 => {
                if rand_at(0x6C2381) & 7 != 0 {
                    return 0;
                }
                DOOR_MISSING
            }
            s => s,
        };
        status.write(next);
        1
    }

    /// `*sub = 0xFE` first; a negative component has no group (false).
    #[hook(addr = 0x6C2040, conv = thiscall, name = "CDamageManager::GetComponentGroup", expect = "8B 44 24 04 83 F8 0B", this = "CDamageManager")]
    pub fn get_component_group(self, component: i32, group: GPtr<i32>, sub: GPtr<u8>) -> u8 {
        sub.write(0xFE);
        let (g, s) = if component >= 0xB {
            (if component >= 0x10 { 0 } else { 5 }, (component as u8).wrapping_sub(0xB))
        } else if component == 5 {
            (3, 0)
        } else if component > 5 {
            (if component == 6 { 4 } else { 2 }, (component as u8).wrapping_sub(5))
        } else if component >= 1 {
            (1, (component as u8).wrapping_sub(1))
        } else if component == 0 {
            (6, 0)
        } else {
            return 0;
        };
        group.write(g);
        sub.write(s);
        1
    }

    /// Without `skip_wheels` one random status byte among the wheels and doors 0/1 is set to 2 (the index
    /// is `-ftol(rand fraction * -3.0)`, -5..0 from the wheels; the door store after it overwrites doors 0/1).
    /// Every door comes off; the bumpers progress three times (the rand calls happen), then lights and
    /// panels are cleared and the engine is wrecked.
    #[hook(addr = 0x6C25D0, conv = thiscall, name = "CDamageManager::FuckCarCompletely", expect = "8A 44 24 04 84 C0", this = "CDamageManager")]
    pub fn fuck_car_completely(self, skip_wheels: u32) {
        if skip_wheels as u8 == 0 {
            let r = rand_at(0x6C25E2);
            let n = ftol32(rand_frac(r).fmul_m(MINUS_THREE.get()));
            self.wheels_status().at(n.wrapping_neg() as usize).write(2);
        }
        self.doors_status_low().write(0x0404_0404);
        self.doors_status_high().write(0x0404);
        for _ in 0..3 {
            let s = self.front_bumper().get() as u8;
            if !(s == 2 && rand_at(0x6C2633) & 7 != 0) && s != 3 {
                let v = (u32::from(s.wrapping_add(1)) << 0x14) | (self.panels_status().read() & 0xFF0F_FFFF);
                self.panels_status().write(v);
            }
            let s = self.rear_bumper().get() as u8;
            if !(s == 2 && rand_at(0x6C2664) & 7 != 0) && s != 3 {
                let v = (u32::from(s.wrapping_add(1)) << 0x18) | (self.panels_status().read() & 0xF0FF_FFFF);
                self.panels_status().write(v);
            }
        }
        self.lights_status().write(0);
        self.panels_status().write(0);
        self.engine_status().write(ENGINE_STATUS_MAX);
    }

    /// `GetComponentGroup` writes the group and sub-index into the stack slots of `car` (the sub-index
    /// byte, so the dword passed on keeps the pointer's upper bytes) and `component` (the group).
    #[hook(addr = 0x6C24B0, conv = thiscall, name = "CDamageManager::ApplyDamage", expect = "55 8B 6C 24 08", this = "CDamageManager")]
    pub fn apply_damage(self, car: Automobile, component: i32, intensity: f32, _factor: f32) -> u8 {
        if !car.automobile_flags().read().contains(AutomobileFlags::CAN_BE_VISIBLY_DAMAGED) {
            return 0;
        }
        let mut slots: [u32; 2] = [car.ptr().addr() as u32, component as u32];
        let tmp = GPtr::from_raw(&raw mut slots);
        self.get_component_group(component, tmp.cast::<u8>().byte_add(4).cast(), tmp.cast());
        let [sub_slot, group_slot] = tmp.read();
        let group = group_slot as i32;
        let multiplier = PANEL_DAMAGE_MULTIPLIER_BY_GROUP.ptr().cast::<f32>().wrapping_index(group).read();
        let mut damage = x(intensity).fmul_m(multiplier);
        if component == COMPONENT_WINDSCREEN {
            damage = damage.fmul_m(THREE_FIFTHS.get());
        }
        if jne_mask(damage, x(150.0), 0x41) {
            return 0;
        }
        let sub = sub_slot as u8;
        match group_slot {
            0 | 5 => {
                if group_slot == 5 {
                    self.set_light_status(u32::from(sub), 1);
                }
                if self.progress_panel_damage(sub_slot) != 0 {
                    if group == 0 {
                        set_bumper_damage(car.into(), u32::from(sub), 0);
                    } else {
                        set_panel_damage(car.into(), u32::from(sub), 0);
                    }
                }
            }
            1 => {
                self.progress_wheel_damage(sub_slot);
            }
            2..=4 if self.progress_door_damage(sub_slot, car) != 0 => {
                set_door_damage(car.into(), u32::from(sub), 0);
            }
            _ => {}
        }
        1
    }
}

pub const HOOKS: &[HookReg] = &[
    HOOK_DAMAGE_MANAGER_INIT,
    HOOK_DAMAGE_MANAGER_RESET_DAMAGE_STATUS,
    HOOK_DAMAGE_MANAGER_RESET_DAMAGE_STATUS_AND_WHEEL_DAMAGE,
    HOOK_DAMAGE_MANAGER_GET_ENGINE_STATUS,
    HOOK_DAMAGE_MANAGER_SET_ENGINE_STATUS,
    HOOK_DAMAGE_MANAGER_PROGRESS_ENGINE_DAMAGE,
    HOOK_DAMAGE_MANAGER_GET_WHEEL_STATUS,
    HOOK_DAMAGE_MANAGER_SET_WHEEL_STATUS,
    HOOK_DAMAGE_MANAGER_PROGRESS_WHEEL_DAMAGE,
    HOOK_DAMAGE_MANAGER_GET_DOOR_STATUS,
    HOOK_DAMAGE_MANAGER_SET_DOOR_STATUS,
    HOOK_DAMAGE_MANAGER_GET_DOOR_STATUS_COMPONENT,
    HOOK_DAMAGE_MANAGER_SET_DOOR_STATUS_COMPONENT,
    HOOK_DAMAGE_MANAGER_GET_LIGHT_STATUS,
    HOOK_DAMAGE_MANAGER_SET_LIGHT_STATUS,
    HOOK_DAMAGE_MANAGER_GET_PANEL_STATUS,
    HOOK_DAMAGE_MANAGER_SET_PANEL_STATUS,
    HOOK_DAMAGE_MANAGER_GET_AEROPLANE_COMP_STATUS,
    HOOK_DAMAGE_MANAGER_SET_AEROPLANE_COMP_STATUS,
    HOOK_DAMAGE_MANAGER_PROGRESS_AEROPLANE_DAMAGE,
    HOOK_DAMAGE_MANAGER_PROGRESS_PANEL_DAMAGE,
    HOOK_DAMAGE_MANAGER_PROGRESS_DOOR_DAMAGE,
    HOOK_DAMAGE_MANAGER_GET_COMPONENT_GROUP,
    HOOK_DAMAGE_MANAGER_FUCK_CAR_COMPLETELY,
    HOOK_DAMAGE_MANAGER_APPLY_DAMAGE,
];

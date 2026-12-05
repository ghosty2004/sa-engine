//! The virtual methods every event has (`CEvent`), called through the object's vtable as the original does.

use sa_core::mem::GPtr;
use sa_core::orig;
use sa_core::views::Entity;
use sa_world::views::Ped;

use crate::views::Event;

orig! {
    impl Event {
        /// The scalar deleting destructor (`delete event` passes 1).
        pub fn delete(self, flags: u32) -> GPtr<u8> = thiscall vslot 0x0 => unported;
        pub fn event_type(self) -> i32 = thiscall vslot 0x4 => unported;
        pub fn event_priority(self) -> i32 = thiscall vslot 0x8 => unported;
        pub fn life_time(self) -> i32 = thiscall vslot 0xC => unported;
        pub fn clone_event(self) -> Event = thiscall vslot 0x10 => unported;
        pub fn affects_ped(self, ped: Option<Ped>) -> u8 = thiscall vslot 0x14 => unported;
        pub fn affects_ped_group(self, group: GPtr<u8>) -> u8 = thiscall vslot 0x18 => unported;
        pub fn is_criminal_event(self) -> u8 = thiscall vslot 0x1C => unported;
        pub fn report_criminal_event(self, ped: Ped) = thiscall vslot 0x20 => unported;
        pub fn has_editable_response(self) -> u8 = thiscall vslot 0x24 => unported;
        pub fn source_entity(self) -> Option<Entity> = thiscall vslot 0x28 => unported;
        pub fn is_valid(self, ped: Option<Ped>) -> u8 = thiscall vslot 0x38 => unported;
    }
}

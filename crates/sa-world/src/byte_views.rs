//! Byte-wide views of wider fields whose bits or low byte the original loads on their own, so the typed access
//! keeps the width of the original's load and store.

use sa_core::view::{Bits, Field, View};

use crate::views::{CarPathLinkAddress, NodeAddress, Object, Pickup, Vehicle};

impl NodeAddress {
    /// The area and node index as the one dword the original copies and compares.
    #[inline(always)]
    pub fn packed(self) -> Field<u32> {
        self.field(0x0)
    }
}

impl CarPathLinkAddress {
    /// The link and area bits as the one word the original copies and compares.
    #[inline(always)]
    pub fn packed(self) -> Field<u16> {
        self.field(0x0)
    }
}

impl Pickup {
    /// The low byte of the ammo (`GiveUsAPickUpObject` copies it into the object's bonus value).
    #[inline(always)]
    pub fn ammo_low_byte(self) -> Field<u8> {
        self.field(0x8)
    }
}

impl Vehicle {
    /// The byte of the bomb type, light override and rope type bits, as the bomb shop rewrites it whole.
    #[inline(always)]
    pub fn bomb_light_rope_bits(self) -> Field<u8> {
        self.field(0x4A8)
    }

    /// [`crate::views::VehicleFlags::IS_LOCKED`] in its own byte.
    #[inline(always)]
    pub fn is_locked(self) -> Bits<u8, 3, 1> {
        self.field(0x428)
    }

    /// [`crate::views::VehicleFlags2::UPGRADED_STEREO`] in its own byte.
    #[inline(always)]
    pub fn upgraded_stereo(self) -> Bits<u8, 4, 1> {
        self.field(0x42E)
    }

    /// [`crate::views::VehicleFlags2::DISABLE_PARTICLES`] in its own byte.
    #[inline(always)]
    pub fn disable_particles(self) -> Bits<u8, 7, 1> {
        self.field(0x42E)
    }

    /// [`crate::views::VehicleFlags2::HAS_BEEN_RESPRAYED`] in its own byte.
    #[inline(always)]
    pub fn has_been_resprayed(self) -> Bits<u8, 0, 1> {
        self.field(0x42F)
    }
}

impl Object {
    /// [`sa_core::views::PhysicalFlags::DISABLE_COLLISION_FORCE`] in its own byte.
    #[inline(always)]
    pub fn disable_collision_force(self) -> Bits<u8, 2, 1> {
        self.field(0x40)
    }

    /// [`sa_core::views::PhysicalFlags::DISABLE_MOVE_FORCE`] in its own byte (set on doors).
    #[inline(always)]
    pub fn disable_move_force(self) -> Bits<u8, 5, 1> {
        self.field(0x40)
    }

    /// [`crate::views::ObjectFlags::HAS_NO_MODEL`] in its own byte.
    #[inline(always)]
    pub fn has_no_model(self) -> Bits<u8, 0, 1> {
        self.field(0x142)
    }
}

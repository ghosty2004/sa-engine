//! Byte-wide views of wider fields whose bits the original loads one byte at a time, so the typed access keeps
//! the width of the original's load and store.

use sa_core::view::{Bits, View};

use crate::views::Pad;

impl Pad {
    /// [`crate::views::PadFlags::PLAYER_AWAITS_IN_GARAGE`] in its own byte.
    #[inline(always)]
    pub fn player_awaits_in_garage(self) -> Bits<u8, 2, 1> {
        self.field(0x10E)
    }
}

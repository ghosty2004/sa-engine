//! Copying a `CVector` the way the original does: three dword moves, never through the FPU, so every bit
//! pattern (a NaN's payload included) arrives unchanged.

use crate::field::copy3;
use crate::view::{Field, View};
use crate::views::Vector;

impl Vector {
    #[inline(always)]
    pub fn copy_from(self, src: Vector) {
        copy3(self.ptr(), src.ptr())
    }

    #[inline(always)]
    pub fn clear(self) {
        for i in 0..3 {
            Field::<u32>::at(self.ptr().byte_add(4 * i)).write(0);
        }
    }
}

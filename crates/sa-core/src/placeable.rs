//! Where a placed object is.

use crate::views::{Placeable, Vector};

impl Placeable {
    /// The position as the original reads it inline: the matrix's once the object has one, the simple
    /// transform's before that.
    #[inline]
    pub fn position(self) -> Vector {
        match self.matrix().read() {
            Some(matrix) => matrix.pos(),
            None => self.placement().posn(),
        }
    }
}

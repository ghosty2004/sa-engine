//! `CModelInfoAccelerator` (0x1C): the model-id cache file the loader can use. +0 the id table (0xA08C bytes),
//! +6 the file name, +0x1B the file-found flag.

use crate::abi::HookReg;
use crate::bindings::{crt_new, file_close, file_read, open_file};
use crate::mem::GPtr;
use crate::view::{Field, View};
use crate::hook;

/// Bytes of the id table.
const TABLE_SIZE: u32 = 0xA08C;
/// `"rb"`
const MODE_RB: usize = 0x859C6C;

crate::view!(pub struct ModelInfoAccelerator, size 0x1C);

impl ModelInfoAccelerator {
    #[inline(always)]
    fn table(self) -> Field<GPtr<u8>> {
        self.field(0x0)
    }

    #[inline(always)]
    fn file_name(self) -> Field<[u8; 0x14]> {
        self.field(0x6)
    }

    #[inline(always)]
    fn file_found(self) -> Field<bool> {
        self.field(0x1B)
    }
}

#[hook]
impl ModelInfoAccelerator {
    /// Opens the file (`"rb"`); found when the handle is positive. A zeroed table is allocated; when found the
    /// table is read from the file and the file closed. Returns found.
    #[hook(addr = 0x4c6b70, conv = thiscall, name = "CModelInfoAccelerator::GetModelInfoIdFile", expect = "53 56 57 8B F1 8D 46 06",
           unverified = "frontier-rest-3", route = "L2", hazards = "heap-writes,ax-al-return")]
    pub fn get_model_info_id_file(self) -> bool {
        let file = open_file(self.file_name().ptr(), GPtr::from_addr(MODE_RB));
        self.file_found().write((file.addr() as i32) > 0);
        let table = crt_new(TABLE_SIZE);
        self.table().write(table);
        for k in 0..TABLE_SIZE as isize {
            table.byte_add(k).write(0);
        }
        if self.file_found().read() {
            file_read(file, self.table().read(), TABLE_SIZE);
            file_close(file);
        }
        self.file_found().read()
    }
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_MODEL_INFO_ACCELERATOR_GET_MODEL_INFO_ID_FILE];

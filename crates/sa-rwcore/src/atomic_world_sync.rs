//! STD-5: `_rpWorldObjAtomicSync` (0x7507E0), the frame-sync callback the world-object plugin installs
//! on atomics: after the saved callback, an atomic in a world is re-tied to every world sector its
//! world bounding sphere's box overlaps. Ported from the 1.0 US bytes. A plane sector's `kind` is the byte
//! offset of its axis in a vector; a leaf's is negative.

use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::view::View;
use sa_core::views::{RpAtomic, RwLlLink, RwSphere};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{llink, p8, plugin_data, rw_memory_alloc, rw_memory_free};
use crate::views::{RpPlaneSector, RpSector, RpTie, RpWorldObjExt, RpWorldSector};
use crate::worldplugin::{ATOMIC_WORLD_OFFSET, world_obj_globals};

use crate::bindings::atomic_get_world_bounding_sphere as world_bounding_sphere;
orig! {
    /// The atomic's saved frame-sync callback `cb(atomic)`
    fn call_saved_sync(f: u32, atomic: GPtr<u8>) -> GPtr<u8> = cdecl dyn => unported;
}

/// Where a tie's `worldSectorInAtomic` link sits in it.
pub(crate) const TIE_ATOMIC_LINK: isize = 0xC;

/// The tie that holds `link` as its `worldSectorInAtomic` link.
pub(crate) fn tie_of_atomic_link(link: GPtr<u8>) -> RpTie {
    RpTie::from(link.byte_add(-TIE_ATOMIC_LINK))
}

/// The atomic-tie freelist.
fn tie_free_list() -> GPtr<u8> {
    world_obj_globals().atomic_tie_free_list().read().into()
}

use sa_core::field::addr32 as addr;

/// `_rpWorldObjAtomicSync(atomic)` (0x7507E0): the saved sync callback first (NULL → NULL). With a
/// world: every tie of the atomic whose atomic and sector are set is unlinked from both lists and freed;
/// the world bounding sphere gives the box `centre ± radius` (x87 PC=24 `fsub`/`fadd` stored as f32);
/// then a descent from the world's root sector with an explicit stack: a leaf gets a new tie (hint
/// 0x30507) linked at the front of the sector's atomic list and of the atomic's tie list, then the
/// stack is popped; a plane goes left when `inf[axis] < leftValue` (and also pushes the right child
/// unless `sup[axis] <= rightValue`), else right unless `sup[axis] <= rightValue` (then popped).
/// Returns the atomic.
#[hook(addr = 0x7507E0, conv = cdecl, name = "_rpWorldObjAtomicSync", expect = "A1 A8 25 C9 00 81 EC 1C 01 00",
       route = "L2", hazards = "heap-writes", recs = "new-game")]
pub fn world_obj_atomic_sync(atomic: GPtr<u8>) -> GPtr<u8> {
    let ext = RpWorldObjExt::from(plugin_data(atomic, &ATOMIC_WORLD_OFFSET));
    if call_saved_sync(ext.saved_sync().read(), atomic).is_null() {
        return GPtr::NULL;
    }
    let Some(world) = ext.world().read() else {
        return atomic;
    };
    let head = RpAtomic::from(atomic).ll_world_sectors_in_atomic().link();
    let mut l = head.next().get().ptr();
    while addr(l) != addr(head.ptr()) {
        let tie = tie_of_atomic_link(l);
        l = RwLlLink::from(l).next().get().ptr();
        if tie.atomic().is_some() && tie.world_sector().is_some() {
            llink::remove(tie.world_sector_in_atomic());
            llink::remove(tie.atomic_in_world_sector());
            rw_memory_free(tie_free_list(), tie.ptr());
        }
    }
    let s = RwSphere::from(world_bounding_sphere(atomic));
    let r = s.radius().read();
    let c = [s.center().x().read(), s.center().y().read(), s.center().z().read()];
    let inf = c.map(|v| X87::from_f32(v).fsub_m(r).to_f32());
    let sup = c.map(|v| X87::from_f32(v).fadd_m(r).to_f32());
    let axis = |a: u32| (a / 4) as usize;
    let mut stack = [0u32; 0x40];
    let mut top: i32 = 0;
    let mut sector = world.root_sector().get();
    loop {
        let ty = sector.kind().read();
        if ty < 0 {
            let tie = RpTie::from(rw_memory_alloc(tie_free_list(), 0x30507));
            tie.world_sector().set_raw(sector.ptr());
            tie.atomic().set_raw(atomic);
            let sector_list = RpWorldSector::from(sector.ptr()).coll_atomics_in_world_sector().link();
            llink::add_head_prev_first(sector_list, tie.atomic_in_world_sector());
            llink::add_head_prev_first(head, tie.world_sector_in_atomic());
            sector = RpSector::from(p8(stack[top.max(0) as usize]));
            top -= 1;
            if top < 0 {
                break;
            }
            continue;
        }
        let k = axis(ty as u32);
        let plane = RpPlaneSector::from(sector.ptr());
        let (lv, rv) = (plane.left_value().read(), plane.right_value().read());
        if inf[k] < lv {
            sector = plane.left_sub_tree().get();
            if sup[k] > plane.right_value().read() {
                top += 1;
                stack[top as usize] = addr(plane.right_sub_tree().get().ptr());
            }
        } else if sup[k] > rv {
            sector = plane.right_sub_tree().get();
        } else {
            sector = RpSector::from(p8(stack[top.max(0) as usize]));
            top -= 1;
            if top < 0 {
                break;
            }
        }
    }
    atomic
}

/// Every `#[hook]` of this module.
pub const HOOKS: &[HookReg] = &[HOOK_WORLD_OBJ_ATOMIC_SYNC];

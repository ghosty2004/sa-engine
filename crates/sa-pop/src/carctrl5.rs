//! CCarCtrl car generation and script car helpers (PORT-POP-3, helper B). Ported from the 1.0 US bytes; gta-reversed and `docs/re/specs/POP/*.md` as reading aids.

use sa_core::abi::HookReg;
use crate::bindings::{find_police_boat_mission, find_police_car_mission, find_police_car_speed};

use sa_core::mem::GPtr;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{ftol32, g, jne_mask, jp5, model_info, rand_at, rand_frac, rd, wr, x, xi};
use sa_core::shared_globals::CAM_VECTOR;
use crate::globals::CAM_FORWARD_X;
use crate::globals::CAM_FORWARD_Y;
use sa_core::save::LA_RIOTS;
use sa_core::save::LA_RIOTS_NO_POLICE_CARS;
use sa_stream::globals::LOADED_CAR_GROUPS;


sa_core::globals! {
    list GLOBALS;
    /// `ForceRandomCarModel`
    pub(crate) static FORCE_RANDOM_CAR_MODEL @ 0xA4448C: i32 = 0;
}

use sa_core::bindings::boat_ctor;
use sa_world::bindings::camera_is_sphere_visible;
use crate::bindings::choose_police_car_model;

use crate::bindings::find_node_closest_to_coors;

use crate::bindings::get_position;

use crate::bindings::pick_gang_car;

use sa_core::bindings::train_ctor;
use sa_core::bindings::general_random_int_in_range as random_int_in_range;
use sa_stream::bindings::pick_random_car;
use sa_core::bindings::automobile_ctor;
use sa_core::bindings::bike_ctor;
use sa_core::bindings::bmx_ctor;
use sa_core::bindings::heli_ctor;
use sa_core::bindings::monster_truck_ctor;
use sa_core::bindings::plane_ctor;
use sa_core::bindings::quad_bike_ctor;
use sa_core::bindings::trailer_ctor;
use sa_world::bindings::vehicle_new;
use crate::bindings::gang_war_fighting_going_on;

use sa_world::bindings::vector_ctor_iterator as eh_vector_ctor_iter;
use sa_world::world::interior_group_setup::the_paths;
orig! {
    /// `CPathFind::Find2NodesForCarCreation(CVector, CNodeAddress*, CNodeAddress*, bool)` (0x452090, `ret 0x18`)
    fn find_2_nodes_for_car_creation(this: GPtr<u8>, px: f32, py: f32, pz: f32, a: GPtr<u32>, b: GPtr<u32>, flag: u32) = thiscall 0x452090 => unported;
    /// `CompressedVector2D` → `CVector` (0x420A60, `ret 4`)
    fn uncompress(v: GPtr<i16>, out: GPtr<f32>) -> GPtr<f32> = thiscall 0x420A60 => crate::pathfind::compressed_vector2d_uncompress;
    /// `CPathFind::ThisNodeWillLeadIntoADeadEnd(CPathNode*, CPathNode*)` (0x44D310, `ret 8`)
    fn this_node_will_lead_into_a_dead_end(this: GPtr<u8>, a: GPtr<u8>, b: GPtr<u8>) -> u8 = thiscall 0x44D310 => crate::views::PathFind::this_node_will_lead_into_a_dead_end_port;
    /// CRT `sprintf` (0x821BB5) with four int arguments
    fn sprintf4(buf: GPtr<u8>, fmt: GPtr<u8>, a: u32, b: u32, c: u32, d: u32) -> i32 = cdecl 0x821BB5 => unported;
}

/// `ThePaths.m_pPathNodes[area]` (0x96F854).
fn path_nodes(area: u32) -> GPtr<u8> {
    g::<GPtr<u8>>((0x96F854 + area * 4) as usize).read()
}

/// `node(A)`: `m_pPathNodes[A.area] + A.node * 0x1C` for a node address dword (area low word, node high word).
fn node_of(a: u32) -> GPtr<u8> {
    path_nodes(a & 0xFFFF).byte_add(((a >> 16) * 0x1C) as isize)
}

/// `(float)(int16)node[off] * 0.125f` (`fild` + `fmul [0x858C48]`).
fn ncoord(n: GPtr<u8>, off: isize) -> X87 {
    xi(i32::from(rd::<i16>(n, off))).fmul_m(0.125)
}

/// `|v|` as `fcom [0.0]; test ah, 5; jp skip; fchs`.
fn abs_fchs(v: X87) -> X87 {
    if jp5(v, x(0.0)) { v } else { v.fchs() }
}

/// `CStreaming::ms_aInfoForModel[mi].m_nLoadState == LOADSTATE_LOADED` (0x8E4CC0 + 0x10, stride 0x14).
fn model_loaded(mi: u32) -> bool {
    g::<u8>((0x8E4CD0 + mi * 20) as usize).read() == 1
}

/// `CCarCtrl::GetNewVehicleDependingOnCarModel(int32 mi, uint8 createdBy)` (0x421440, entry `nop; jmp`
/// into an EH-frame prologue at 0x401438): `operator new` + the constructor chosen by the model info's
/// vehicle type (+0x3C; 1 monster truck, 2 quad, 3 heli, 4 plane, 5 boat, 6 train, 9 bike, 10 BMX, 11
/// trailer, anything else `CAutomobile(mi, createdBy, true)`). Bikes and BMXs get bit 4 of +0x614; when
/// their allocation fails the original writes it through a null pointer (`xor eax, eax; or [eax+0x614]`,
/// kept: the port writes to 0x614 too). Other failed allocations return null. The EH frame only unwinds
/// a throwing constructor (none does).
#[hook(addr = 0x421440, conv = cdecl, name = "CCarCtrl::GetNewVehicleDependingOnCarModel", expect = "90 E9 F2 FF FD FF")]
pub fn get_new_vehicle_depending_on_car_model(mi: i32, created_by: u32) -> GPtr<u8> {
    type Ctor = fn(GPtr<u8>, i32, u32) -> GPtr<u8>;
    let ty = model_info(mi).byte_add(0x3C).cast::<u32>().read();
    let (size, ctor, bike): (u32, Option<Ctor>, bool) = match ty {
        1 => (0x99C, Some(monster_truck_ctor), false),
        2 => (0x9BC, Some(quad_bike_ctor), false),
        3 => (0xA18, Some(heli_ctor), false),
        4 => (0xA04, Some(plane_ctor), false),
        5 => (0x7E8, Some(boat_ctor), false),
        6 => (0x6AC, Some(|t, m, c| train_ctor(t, m as u32, c)), false),
        9 => (0x814, Some(bike_ctor), true),
        10 => (0x838, Some(bmx_ctor), true),
        11 => (0x9F4, Some(trailer_ctor), false),
        _ => (0x988, None, false),
    };
    let mem = vehicle_new(size);
    if mem.is_null() {
        if bike {
            let p = GPtr::<u8>::from_addr(0x614);
            p.write(p.read() | 0x10);
        }
        return GPtr::NULL;
    }
    match ctor {
        Some(c) => {
            let v = c(mem, mi, created_by);
            if bike {
                wr::<u8>(v, 0x614, v.byte_add(0x614).read() | 0x10);
            }
            v
        }
        None => automobile_ctor(mem, mi as u32, created_by, 1),
    }
}

/// `CCarCtrl::ChooseModel(int32* zoneType)` (0x424CE0): picks the class of a random car from the four
/// `CPopCycle` car-type percentages (0xC0BC30..0xC0BC3C, summed and `_ftol`'d):
/// - with 0x96917A set, `GetRandomNumberInRange(0, 100) != 0` (inlined) gives up;
/// - `r = rand() * 3.0518509e-05` (stored as f32) against the cumulative fractions `p3/total`,
///   `(p2+p3)/total`, `(p1+p2+p3)/total` (`fcomp; test ah, 0x41`): above the first (and 0x96915B clear) →
///   *zoneType = 0x19 and the model at 0xC0F240 when loaded; above the second (or 0x96915B set) → a gang
///   car unless 0xC0FCB2: gang `i` by the cumulative densities at `*(uint8**)0xC0BC68` (or
///   `GetRandomNumberInRange(0, 9)` with 0x96915B), *zoneType = i + 14, `PickGangCar(i)` must be >= 0, then
///   up to 10 draws `rand() * 23 / 32768` from the gang's model table 0xC0F074 (stride 0x17 words; draws of
///   0x7D0 retried without counting) until a loaded model; above the third → unless a gang war is
///   fighting or 0xC0FCB4, *zoneType = 0xD and the tail call `ChoosePoliceCarModel(0)` (the original
///   writes 0 into its own argument slot first); else *zoneType = 0 and the model at 0xA4448C when it is
///   not -1, otherwise `m_LoadedAppropriateCars.PickRandomCar(true, false)`. -1 for nothing.
#[hook(addr = 0x424CE0, conv = cdecl, name = "CCarCtrl::ChooseModel", expect = "83 EC 08 D9 05 30 BC C0 00")]
pub fn choose_model(zone_type: GPtr<i32>) -> i32 {
    let p = |a: usize| g::<f32>(a).read();
    let total = ftol32(
        x(p(0xC0BC30))
            .fadd_m(p(0xC0BC34))
            .fadd_m(p(0xC0BC38))
            .fadd_m(p(0xC0BC3C)),
    );
    if total <= 0 {
        return -1;
    }
    if g::<u8>(0x96917A).read() != 0 && ftol32(rand_frac(rand_at(0x424D1A)).fmul_m(100.0)) != 0 {
        return -1;
    }
    let r = xi(rand_at(0x424D41)).fmul_m(f32::from_bits(0x3800_0100)).to_f32();
    let gang_flag = g::<u8>(0x96915B).read() != 0;
    let tot = xi(total).to_f32();
    let le = |v: X87| jne_mask(v, x(r), 0x41);
    let c3 = x(p(0xC0BC3C)).fdiv_m(tot);
    if !le(c3) && !gang_flag {
        zone_type.write(0x19);
        let m = u32::from(g::<u16>(0xC0F240).read());
        return if model_loaded(m) { m as i32 } else { -1 };
    }
    let c23 = x(p(0xC0BC38)).fadd_m(p(0xC0BC3C)).fdiv_m(tot);
    if !le(c23) || gang_flag {
        // 0x424E52: gang car
        if crate::population::POP_FLAGS.ptr().cast::<u8>().read() != 0 {
            return -1;
        }
        let dens = crate::popcycle::CURR_ZONE_INFO.get();
        let sum: i32 = (0..10).map(|i| i32::from(dens.byte_add(i).read())).sum();
        if sum <= 0 {
            return -1;
        }
        let mut v = ftol32(rand_frac(rand_at(0x424EB9)).fmul(xi(sum)));
        let mut gang: i32 = 0;
        loop {
            let d = i32::from(dens.byte_add(gang as isize).read());
            if d >= v {
                break;
            }
            v -= d;
            gang += 1;
        }
        if gang_flag {
            gang = random_int_in_range(0, 9);
        }
        zone_type.write(gang + 14);
        if pick_gang_car(gang) < 0 {
            return -1;
        }
        let base = gang * 0x17;
        let mut tries = 0;
        loop {
            let i = ftol32(rand_frac(rand_at(0x424F2D)).fmul_m(23.0));
            let m = g::<u16>((0xC0F074 + (base + i) * 2) as usize).read();
            if m == 0x7D0 {
                continue;
            }
            if model_loaded(u32::from(m)) {
                return i32::from(m);
            }
            tries += 1;
            if tries >= 10 {
                return -1;
            }
        }
    }
    let c123 = x(p(0xC0BC34)).fadd_m(p(0xC0BC38)).fadd_m(p(0xC0BC3C)).fdiv_m(tot);
    if !le(c123) {
        if gang_war_fighting_going_on() != 0 || crate::population::POP_FLAGS.ptr().cast::<u8>().wrapping_index(2).read() != 0 {
            return -1;
        }
        zone_type.write(0xD);
        return choose_police_car_model(0);
    }
    zone_type.write(0);
    let m = FORCE_RANDOM_CAR_MODEL.get();
    if m != -1 {
        return m;
    }
    pick_random_car(GPtr::<u8>::cast::<sa_stream::loaded_car_group::CLoadedCarGroup>(g(0xC0E9F8)), 1, 0)
}

/// `CCarCtrl::GenerateCarCreationCoors2(CVector pos, float dirX, float dirY, float dotLimit, bool wantAhead,
/// float range1, float range2, CVector* outCoors, CNodeAddress* outNode1, CNodeAddress* outNode2, float* outFrac,
/// bool restrict, bool noRandomStart)` (0x424210, AL; spec CCarCtrl.md, checked against the bytes): the four
/// function-local node statics (guard 0x969108) are refreshed by `Find2NodesForCarCreation` every 5 s or after
/// 10 m (also recomputing `m_bMoreCarsAndFewerPeds` 0xC0FCB5); a start node (1 in 16: `FindNodeClosestToCoors`
/// and `range1 *= 1.5`); a walk over at most 30 nodes / 230 m along random links (`SequenceElements` /
/// `SequenceRandomOffset` / `bSequenceOtherWay` globals) looking for a link crossing the `range1` circle
/// in view (2D node positions; `je` at 0x424855 goes to test B when NOT visible, the spec has this reversed),
/// else the `range2` circle (3D positions) out of view, not too steep
/// (`L * 0.5 < |dz|` rejects); the orientation is random (`rand() & 8`), dead ends are rejected when
/// `restrict`, and the direction test keeps `dot > dotLimit` (wantAhead) or `dot <= dotLimit`. Success
/// prints the "tell Obbe" debug string into gString (kept). x87 sequence and f32 stores as the bytes.
/// The original also writes `range1 * 1.5` into its own argument slot (callers do not read it back).
/// A node with no links divides by zero in `rand() % 0` as the original (Rust panics).
#[allow(clippy::too_many_arguments)]
#[hook(addr = 0x424210, conv = cdecl, name = "CCarCtrl::GenerateCarCreationCoors2", expect = "81 EC 78 01 00 00")]
pub fn generate_car_creation_coors2(
    px: f32,
    py: f32,
    pz: f32,
    dir_x: f32,
    dir_y: f32,
    dot_limit: f32,
    want_ahead: u8,
    range1: f32,
    range2: f32,
    out: GPtr<f32>,
    out_n1: GPtr<u32>,
    out_n2: GPtr<u32>,
    out_frac: GPtr<f32>,
    restrict: u8,
    no_random_start: u8,
) -> u8 {
    // 0x424216: the function-local statics
    let guard = g::<u32>(0x969108);
    for (bit, a) in [
        (1u32, 0x969104usize),
        (2, 0x969100),
        (4, 0x9690FC),
        (8, 0x9690F8),
        (0x10, 0),
    ] {
        let v = guard.read();
        if v & bit == 0 {
            guard.write(v | bit);
            if a != 0 {
                g::<u16>(a).write(0xFFFF);
            }
        }
    }
    // 0x424284: refresh test
    let dx = x(px).fsub_m(g::<f32>(0x9690EC).read());
    let dy = x(py).fsub_m(g::<f32>(0x9690F0).read());
    let d = dx.fmul(dx).fadd(dy.fmul(dy)).fsqrt();
    let now = || sa_core::timer::TIME_MS.get();
    if !jne_mask(d, x(10.0), 0x41) || now() > g::<u32>(0x9690E8).read() {
        find_2_nodes_for_car_creation(the_paths(), px, py, pz, g(0x969104), g(0x969100), 1);
        find_2_nodes_for_car_creation(the_paths(), px, py, pz, g(0x9690FC), g(0x9690F8), 0);
        g::<u32>(0x9690E8).write(now().wrapping_add(5000));
        g::<f32>(0x9690EC).write(px);
        g::<f32>(0x9690F0).write(py);
        g::<f32>(0x9690F4).write(pz);
        let a = u32::from(g::<u16>(0x969104).read());
        if a != 0xFFFF && !path_nodes(a).is_null() {
            let n = PathNode::from(path_nodes(a).byte_add((u32::from(g::<u16>(0x969106).read()) * 0x1C) as isize));
            let navi_links = g::<GPtr<u16>>((0x96FDF4 + u32::from(n.area_id().read()) * 4) as usize).read();
            let nl = u32::from(navi_links.wrapping_index(i32::from(n.base_link_id().read())).read());
            let ar = nl >> 10;
            if !path_nodes(ar).is_null() {
                let navi = g::<GPtr<u8>>((0x96F974 + ar * 4) as usize).read();
                let link = CarPathLink::from(navi.byte_add(((nl & 0x3FF) * 0xE) as isize));
                let b = link.lanes().read().bits();
                let flag = crate::population::POP_FLAGS.ptr().cast::<u8>().wrapping_index(3);
                if b & 7 < 2 && b & 0x38 < 0x10 {
                    flag.write(0);
                } else {
                    let mut tmp = [0f32; 3];
                    let c = uncompress(link.ptr().cast(), GPtr::from_raw(tmp.as_mut_ptr()));
                    let ex = x(c.read()).fsub_m(px);
                    let ey = x(c.wrapping_index(1).read()).fsub_m(py);
                    let e = ey.fmul(ey).fadd(ex.fmul(ex)).fsqrt();
                    if jp5(e, x(40.0)) {
                        flag.write(0);
                    } else {
                        flag.write(1);
                        if rd::<u8>(n.into(), 0x19) & 0x30 < 0x20 {
                            flag.write(0);
                        }
                    }
                }
            }
        }
    }
    // 0x424416: start node
    let mut range1 = range1;
    let start = if rand_at(0x42441B) & 0xF == 4 && no_random_start == 0 {
        let mut tmp = [0u32; 1];
        let p = find_node_closest_to_coors(
            the_paths(),
            GPtr::from_raw(tmp.as_mut_ptr()),
            px,
            py,
            pz,
            0,
            50.0,
            0,
            0,
            0,
            1,
            1,
        );
        range1 = x(range1).fmul_m(1.5).to_f32();
        p.read()
    } else {
        let r = rand_at(0x424476);
        let a = match (r & 3 != 0, restrict != 0) {
            (true, true) => 0x969104,
            (true, false) => 0x9690FC,
            (false, true) => 0x969100,
            (false, false) => 0x9690F8,
        };
        g::<u32>(a).read()
    };
    let mut cur = start;
    if cur & 0xFFFF == 0xFFFF || path_nodes(cur & 0xFFFF).is_null() {
        return 0;
    }
    let mut visited = [0u32; 30];
    eh_vector_ctor_iter(GPtr::from_raw(visited.as_mut_ptr()).cast(), 4, 30, 0x4241A0);
    visited[0] = start;
    let mut count = 1usize;
    let mut acc = 0f32;
    let cam = sa_world::world::common::THE_CAMERA.ptr().cast::<u8>();
    let outp = |i: i32| out.wrapping_index(i);
    loop {
        // 0x4244F0: outer loop
        if jp5(x(acc), x(230.0)) {
            return 0;
        }
        let area = cur & 0xFFFF;
        let nodes = path_nodes(area);
        if nodes.is_null() {
            return 0;
        }
        let cn = nodes.byte_add(((cur >> 16) * 0x1C) as isize);
        let num = i32::from(rd::<u8>(cn, 0x18) & 0xF);
        crate::carctrl::SEQUENCE_ELEMENTS.set(num);
        let off = rand_at(0x424540) % crate::carctrl::SEQUENCE_ELEMENTS.get();
        crate::carctrl::SEQUENCE_RANDOM_OFFSET.set(off);
        let other_way = ((rand_at(0x424552) as u8) >> 4) & 1;
        crate::carctrl::SEQUENCE_OTHER_WAY.set(other_way);
        let mut i = 0i32;
        let mut j = crate::carctrl::SEQUENCE_RANDOM_OFFSET.get() + crate::carctrl::SEQUENCE_ELEMENTS.get();
        let (next, nn) = loop {
            // 0x424578: inner loop over the links
            if i >= num {
                return 0;
            }
            let elems = crate::carctrl::SEQUENCE_ELEMENTS.get();
            let k = if crate::carctrl::SEQUENCE_OTHER_WAY.get() != 0 {
                (i + crate::carctrl::SEQUENCE_RANDOM_OFFSET.get()) % elems
            } else {
                j % elems
            };
            let idx = i32::from(rd::<i16>(cn, 0x10)) + k;
            let links = g::<GPtr<u32>>((0x96FA94 + area * 4) as usize).read();
            let next = links.wrapping_index(idx).read();
            let ok = !path_nodes(next & 0xFFFF).is_null()
                && {
                    let navi_links = g::<GPtr<u16>>((0x96FDF4 + area * 4) as usize).read();
                    let w = u32::from(navi_links.wrapping_index(idx).read());
                    !path_nodes(w >> 10).is_null()
                }
                && !visited[..count].contains(&next);
            if ok {
                break (next, node_of(next));
            }
            i += 1;
            j -= 1;
        };
        // 0x42463E: candidate link cur -> next
        let cxr = ncoord(cn, 8);
        let cx = cxr.to_f32();
        let cyr = ncoord(cn, 0xA);
        let cy = cyr.to_f32();
        let dxc = x(px).fsub(cxr).to_f32();
        let dyc = x(py).fsub(cyr);
        let d_cur = dyc.fmul(dyc).fadd(x(dxc).fmul_m(dxc)).fsqrt().to_f32();
        let nxr = ncoord(nn, 8);
        let nx = nxr.to_f32();
        let nyr = ncoord(nn, 0xA);
        let ny = nyr.to_f32();
        let dxn = x(px).fsub(nxr).to_f32();
        let dyn_ = x(py).fsub(nyr);
        let d_next = dyn_.fmul(dyn_).fadd(x(dxn).fmul_m(dxn)).fsqrt().to_f32();
        let switched_off = rd::<u8>(nn, 0x18) & 0x20 != 0 || rd::<u8>(cn, 0x18) & 0x20 != 0;
        let mut found = false;
        if !(switched_off && restrict != 0) {
            // 0x424717: range test A (2D node positions)
            let a = x(d_next).fsub_m(range1);
            let b = x(d_cur).fsub_m(range1);
            let mut try_b = true;
            if !jp5(b.fmul(a), x(0.0)) {
                let bf = abs_fchs(b).to_f32();
                let av = abs_fchs(a);
                let cz = ncoord(cn, 0xC).to_f32();
                let cxa = x(cx).fmul(av).to_f32();
                let cya = x(cy).fmul(av);
                let cza = x(cz).fmul(av);
                let nz = ncoord(nn, 0xC).to_f32();
                let nxb = x(nx).fmul_m(bf).to_f32();
                let nyb = x(ny).fmul_m(bf);
                let nzb = x(nz).fmul_m(bf).to_f32();
                let sx = x(nxb).fadd_m(cxa).to_f32();
                let sy = nyb.fadd(cya).to_f32();
                let sz = x(nzb).fadd(cza);
                let w = av.fadd_m(bf).fdivr_m(1.0);
                let wf = w.to_f32();
                outp(0).write(x(sx).fmul(w).to_f32());
                outp(1).write(x(sy).fmul(w).to_f32());
                outp(2).write(sz.fmul(w).to_f32());
                if camera_is_sphere_visible(cam, out.cast::<u8>(), 5.0) != 0 {
                    out_frac.write(x(wf).fmul_m(bf).to_f32());
                    try_b = false;
                    found = true;
                }
            }
            if try_b {
                // 0x424878: range test B (3D node positions)
                let a = x(d_next).fsub_m(range2);
                let b = x(d_cur).fsub_m(range2);
                if !jp5(b.fmul(a), x(0.0)) {
                    let bf = abs_fchs(b).to_f32();
                    let af = abs_fchs(a).to_f32();
                    let mut t1 = [0f32; 3];
                    let p = get_position(cn, GPtr::from_raw(t1.as_mut_ptr()));
                    let apx = x(af).fmul_m(p.read()).to_f32();
                    let apy = x(af).fmul_m(p.wrapping_index(1).read()).to_f32();
                    let apz = x(af).fmul_m(p.wrapping_index(2).read()).to_f32();
                    let mut t2 = [0f32; 3];
                    let q = get_position(nn, GPtr::from_raw(t2.as_mut_ptr()));
                    let bqx = x(bf).fmul_m(q.read());
                    let bqy = x(bf).fmul_m(q.wrapping_index(1).read());
                    let bqz = x(bf).fmul_m(q.wrapping_index(2).read()).to_f32();
                    let sx = bqx.fadd_m(apx).to_f32();
                    let sy = bqy.fadd_m(apy);
                    let sz = x(bqz).fadd_m(apz);
                    let w = x(af).fadd_m(bf).fdivr_m(1.0);
                    let wf = w.to_f32();
                    outp(0).write(x(sx).fmul(w).to_f32());
                    outp(1).write(sy.fmul(w).to_f32());
                    outp(2).write(sz.fmul(w).to_f32());
                    if camera_is_sphere_visible(cam, out.cast::<u8>(), 5.0) == 0 {
                        out_frac.write(x(wf).fmul_m(bf).to_f32());
                        found = true;
                    }
                }
            }
        }
        if found {
            // 0x4249AC: slope check
            let nxr = ncoord(nn, 8);
            let nyr = ncoord(nn, 0xA);
            let cxr = ncoord(cn, 8);
            let cyf = ncoord(cn, 0xA).to_f32();
            let ddx = cxr.fsub(nxr).to_f32();
            let ddy = x(cyf).fsub(nyr);
            let dz = ncoord(cn, 0xC).fsub(ncoord(nn, 0xC)).fabs();
            let l = x(ddx).fmul_m(ddx).fadd(ddy.fmul(ddy)).fsqrt();
            if jp5(l.fmul_m(0.5), dz) {
                // 0x424A66: accept
                if rand_at(0x424A6B) & 8 != 0 {
                    out_n1.write(cur);
                    out_n2.write(next);
                } else {
                    out_n1.write(next);
                    out_n2.write(cur);
                    out_frac.write(x(1.0).fsub_m(out_frac.read()).to_f32());
                }
                let n2 = node_of(out_n2.read());
                let n1 = node_of(out_n1.read());
                if rd::<u8>(n2, 0x18) & 0x10 != 0
                    && this_node_will_lead_into_a_dead_end(the_paths(), n2, n1) != 0
                    && restrict != 0
                {
                    return 0;
                }
                let ex = x(outp(0).read()).fsub_m(px);
                let ey = x(outp(1).read()).fsub_m(py);
                let inv = ey.fmul(ey).fadd(ex.fmul(ex)).fsqrt().fdivr_m(1.0);
                let dot = inv.fmul(ey).fmul_m(dir_y).fadd(inv.fmul(ex).fmul_m(dir_x));
                let c = dot.fcom(x(dot_limit));
                let ok = if want_ahead == 0 {
                    !c.test_parity(0x41)
                } else {
                    !c.test_any(0x41)
                };
                if !ok {
                    return 0;
                }
                let n1 = out_n1.read();
                let n2 = out_n2.read();
                sprintf4(
                    g(0xB71670),
                    g(0x858F58),
                    n1 & 0xFFFF,
                    n1 >> 16,
                    n2 & 0xFFFF,
                    n2 >> 16,
                );
                return 1;
            }
        }
        // 0x424A92: advance to `next`
        let cxr = ncoord(cn, 8);
        let cyr = ncoord(cn, 0xA);
        cur = next;
        visited[count] = next;
        count += 1;
        let nxr = ncoord(nn, 8);
        let nyf = ncoord(nn, 0xA).to_f32();
        let ddx = nxr.fsub(cxr).to_f32();
        let ddy = x(nyf).fsub(cyr);
        let l = x(ddx).fmul_m(ddx).fadd(ddy.fmul(ddy)).fsqrt();
        acc = l.fadd_m(acc).to_f32();
        if count >= 30 {
            return 0;
        }
    }
}

use crate::bindings::should_car_stop_for_bridge;

use crate::bindings::should_car_stop_for_light;

use sa_world::bindings::entity_get_is_on_screen;
use sa_world::bindings::camera_get_look_direction;
use sa_world::bindings::get_clump_alpha;
use sa_world::bindings::is_this_car_being_targetted_by_any_crane;
use sa_world::bindings::max_f as float_max;
use sa_world::bindings::vehicle_can_be_deleted;
use sa_world::bindings::vector_magnitude_sqr as vector_squared_magnitude;
use sa_world::bindings::vector_sub;
use crate::bindings::car_ctrl_is_this_vehicle_interesting as is_this_vehicle_interesting;
use sa_world::bindings::find_player_centre_of_world;
use sa_world::bindings::garages_is_point_within_hide_out_garage as is_point_within_hide_out_garage;
orig! {
    /// `CEntity` scalar deleting destructor (vtable slot 0, `delete`)
    fn entity_vdelete(e: GPtr<u8>, flags: u32) = thiscall vslot 0x0 => unported;
}

use sa_world::world::common::entity_pos_f as entity_pos;

use sa_world::world::object::remove_and_delete as kill;

/// `IsPointWithinHideOutGarage` on a local copy of the position (as the original).
fn in_hideout(veh: GPtr<u8>) -> bool {
    let p = entity_pos(veh);
    let mut c = [p.read(), p.wrapping_index(1).read(), p.wrapping_index(2).read()];
    is_point_within_hide_out_garage(GPtr::<f32>::cast::<u8>(GPtr::from_raw(c.as_mut_ptr()))) != 0
}

/// `CCarCtrl::PossiblyRemoveVehicle(CVehicle*)` (0x424F80; spec CCarCtrl.md, checked against the bytes): removal
/// by distance (2D distance to the player centre against `max(m_nExtendedRemovalRange, 170) * R / 170`, `R` = 45
/// for an off-screen ambient car with the camera looking ahead, else `TheCamera[+0xF4] * 170`, 70 when looking
/// steeply down; far cars are kept when on a plane police mission, in a hideout garage, interesting (fake
/// physics 10) or faded out when on screen), flipped simple cars (`|up.z| < 0.74`), stuck planes/helis, stuck
/// abandoned cars (> 5 s real physics, 2D > 22 m, ...), and burnt wrecks (60 s, 3D > 6.5 m). The original keeps
/// the range in its own argument slot (not visible to callers).
#[hook(addr = 0x424F80, conv = cdecl, name = "CCarCtrl::PossiblyRemoveVehicle", expect = "83 EC 2C 56 8B 74 24 34")]
pub fn possibly_remove_vehicle(veh: Vehicle) {
    if veh.num_getting_in().read() != 0 {
        return;
    }
    if veh.vehicle_flags().byte_intersects(VehicleFlags::PART_OF_CONVOY) && !veh.auto_pilot().target_entity().get().is_null() {
        return;
    }
    let now = || sa_core::timer::TIME_MS.get();
    let mut cen = [0f32; 3];
    let deletable = !veh.vehicle_flags().byte_intersects(VehicleFlags::IS_LOCKED)
        && vehicle_can_be_deleted(veh.into()) != 0
        && is_this_car_being_targetted_by_any_crane(veh.into()) == 0;
    if deletable {
        if veh.vehicle_flags().byte_intersects(VehicleFlags::FADE_OUT) && get_clump_alpha(veh.rw_object().read()) == 0 {
            kill(veh.into());
            return;
        }
        let c = find_player_centre_of_world(i32::from(sa_world::world::cworld::PLAYER_IN_FOCUS.get())).cast::<f32>();
        cen = [c.read(), c.wrapping_index(1).read(), c.wrapping_index(2).read()];
        let p = entity_pos(veh.into());
        let dx = x(p.read()).fsub_m(cen[0]);
        let dy = x(p.wrapping_index(1).read()).fsub_m(cen[1]);
        let dist = dy.fmul(dy).fadd(dx.fmul(dx)).fsqrt().to_f32();
        let small = entity_get_is_on_screen(veh.into()) == 0 && {
            let cam = (u32::from(sa_core::input::CAMERA_ACTIVE_CAM.get()) * 0x238) as usize;
            g::<u8>(cam + 0xB6F1A4).read() == 0
                && g::<u8>(cam + 0xB6F1A5).read() == 0
                && g::<u8>(cam + 0xB6F1A3).read() == 0
                && camera_get_look_direction(g(0xB6F028)) != 0
                && veh.created_by().read() != 3
                && veh.model_index().read() != 0x1A0
                && veh.model_index().read() != 0x197
                && !veh.vehicle_flags().byte_intersects(VehicleFlags::IS_LAW_ENFORCER)
                && !veh.vehicle_flags().byte_intersects(VehicleFlags::IS_CAR_PARK_VEHICLE)
                && now() >= veh.time_till_we_need_this_car().read()
                && !veh.vehicle_flags2().byte_intersects(VehicleFlags2::NEVER_USE_SMALLER_REMOVAL_RANGE)
        };
        let mut r = if small {
            45.0
        } else {
            x(g::<f32>(0xB6F11C).read()).fmul_m(170.0).to_f32()
        };
        if !jp5(x(g::<f32>(0xB6F9B4).read()), x(f32::from_bits(0xBF66_6666))) {
            r = 70.0;
        }
        let ext = xi(i32::from(veh.extended_removal_range().read())).to_f32();
        let e = X87::from_f64_exact(float_max(ext, 170.0).to_f64());
        let thr = e.fmul_m(r).fmul_m(f32::from_bits(0x3BC0_C0C1));
        if !jp5(thr, x(dist)) && veh.auto_pilot().car_mission().read() != 0x3B && !in_hideout(veh.into()) {
            if is_this_vehicle_interesting(veh.into()) != 0 {
                veh.fake_physics().write(10);
                return;
            }
            if entity_get_is_on_screen(veh.into()) != 0 {
                veh.vehicle_flags().byte_insert(VehicleFlags::FADE_OUT);
                return;
            }
            kill(veh.into());
            return;
        }
        // 0x4251B5
        let s = veh.info().status().get();
        if s == 2 {
            let uz = x(veh.matrix().get().up().z().read());
            let a = if jp5(uz, x(0.0)) { uz } else { uz.fchs() };
            if !jp5(a, x(f32::from_bits(0x3F3D_70A4))) {
                kill(veh.into());
                return;
            }
        }
        if (s == 3 || s == 5)
            && matches!( veh.sub_kind().read().into_raw() as u32, 3 | 4)
            && (Entity::from(veh).flags().read().bits() >> 4) & 1 != 0
        {
            kill(veh.into());
            return;
        }
    }
    // 0x425236: stuck / abandoned
    let sub = veh.sub_kind().read().into_raw() as u32;
    let cenp = GPtr::from_raw(cen.as_mut_ptr());
    if sub != 3 && sub != 4 && veh.auto_pilot().temp_action().read() != 0xC {
        let s = veh.info().status().get();
        let style = veh.auto_pilot().car_driving_style().read();
        if s == 2 || (s == 3 && (style == 0 || style == 4)) {
            let t = now();
            let ok = t.wrapping_sub(veh.auto_pilot().time_switched_to_real_physics().read()) > 5000
                && veh.time_till_we_need_this_car().read() == 0
                && t != 0
                && entity_get_is_on_screen(veh.into()) == 0
                && {
                    let mut d = [0f32; 3];
                    let dp = GPtr::<u8>::cast::<f32>(vector_sub(GPtr::<f32>::cast::<u8>(GPtr::from_raw(d.as_mut_ptr())), GPtr::<f32>::cast::<u8>(entity_pos(veh.into())), cenp.cast::<u8>()));
                    let dy = x(dp.wrapping_index(1).read());
                    let dx = x(dp.read());
                    let l = dx.fmul(dx).fadd(dy.fmul(dy)).fsqrt();
                    !jne_mask(l, x(22.0), 0x41)
                }
                && is_this_vehicle_interesting(veh.into()) == 0
                && !veh.vehicle_flags().byte_intersects(VehicleFlags::IS_LOCKED)
                && vehicle_can_be_deleted(veh.into()) != 0
                && should_car_stop_for_light(veh.into(), 1) == 0
                && should_car_stop_for_bridge(veh.into()) == 0
                && !in_hideout(veh.into());
            if ok {
                kill(veh.into());
                return;
            }
        }
    }
    // 0x425379: burnt wrecks
    if veh.info().status().get() != 5 {
        return;
    }
    let blown = veh.time_when_blowed_up().read();
    if blown == 0 {
        return;
    }
    let t = now();
    if t <= blown.wrapping_add(60000) || t <= veh.time_till_we_need_this_car().read() || entity_get_is_on_screen(veh.into()) != 0 {
        return;
    }
    let mut d = [0f32; 3];
    let dp = GPtr::<u8>::cast::<f32>(vector_sub(GPtr::<f32>::cast::<u8>(GPtr::from_raw(d.as_mut_ptr())), GPtr::<f32>::cast::<u8>(entity_pos(veh.into())), cenp.cast::<u8>()));
    let sq = X87::from_f64_exact(vector_squared_magnitude(dp.cast::<u8>()).to_f64());
    if jne_mask(sq, x(42.25), 0x41) || in_hideout(veh.into()) {
        return;
    }
    kill(veh.into());
}

use sa_world::bindings::add_police_car_occupants;
use sa_world::bindings::add_vehicle_upgrade as vehicle_add_upgrade;
use crate::bindings::calc_curve_point;

use crate::bindings::calc_speed_scale_factor;

use crate::bindings::find_speed_multiplier_with_speed_from_nodes;

use sa_world::bindings::node_eq;
use crate::bindings::node_lt;

use crate::bindings::one_way_lane_offset;

use crate::bindings::set_up_driver_and_passengers_for_vehicle;

use sa_core::bindings::random_float_in_range;
use sa_world::bindings::world_add;
use sa_stream::bindings::car_group_pick_least_used_model as pick_least_used_model;
use sa_stream::bindings::choose_vehicle_colour;
use sa_stream::bindings::find_player_wanted;
use sa_stream::bindings::is_boat_model;
use sa_world::bindings::get_vehicle_appearance;
use sa_stream::bindings::get_zone_info;
use sa_world::bindings::la_riots_active_here;
use sa_world::bindings::player_get_wanted_level;
use sa_world::bindings::set_clump_alpha;
use sa_world::bindings::vehicle_change_law_enforcer_state as change_law_enforcer_state;
use crate::bindings::get_new_vehicle_call;

use crate::bindings::node_address_ne as node_ne;
use crate::bindings::pick_next_node_randomly;

use sa_stream::bindings::streaming_request_model as request_model;
use sa_core::bindings::vector_magnitude;
use sa_world::bindings::find_objects_kinda_colliding;
use sa_world::bindings::find_player_speed;
use sa_world::bindings::get_water_level;
use sa_world::bindings::placeable_get_top_direction;
use sa_world::bindings::placeable_set_posn as placeable_set_posn_v;
use sa_world::bindings::vector_add;
use sa_world::bindings::vector_div;
use sa_world::bindings::vector_mul_scalar as vector_scale;
use sa_world::bindings::world_process_vertical_line as process_vertical_line_g;
use crate::bindings::generate_car_creation_coors2 as generate_car_creation_coors2_call;
use sa_core::bindings::find_player_ped;
use sa_core::bindings::find_player_vehicle;
use sa_core::bindings::vector_normalise;
orig! {
    /// `CCullZones::FewerCars()` (0x72DD80)
    fn cull_zones_fewer_cars() -> u8 = cdecl 0x72DD80 => unported;
    /// `CPopulation::FindCarMultiplierMotorway()` (0x611B60, ST0)
    fn find_car_multiplier_motorway() -> f64 = cdecl 0x611B60 => unported;
    /// `CCarCtrl::ChooseModel(int32*)` (0x424CE0)
    fn choose_model_call(t: GPtr<i32>) -> i32 = cdecl 0x424CE0 => choose_model;
    /// `CCarAI::FindPoliceBikeMissionForWantedLevel()` (0x41CA40)
    fn find_police_bike_mission() -> u8 = cdecl 0x41CA40 => unported;
    /// `CVehicle` vtable slot 0xD4 `GetHeightAboveRoad()` (ST0)
    fn vehicle_get_height_above_road(v: GPtr<u8>) -> f64 = thiscall vslot 0xD4 => unported;
    /// `CAutomobile::SetRandomDamage(bool)` (0x6A2530, `ret 4`)
    fn automobile_set_random_damage(v: GPtr<u8>, b: u32) = thiscall 0x6A2530 => unported;
    /// `CCarCtrl::CreatePoliceChase(CVehicle*, int32, CNodeAddress)` (0x42C2B0)
    fn create_police_chase(v: GPtr<u8>, ty: i32, node: u32) -> u8 = cdecl 0x42C2B0 => unported;
    /// `CCarCtrl::CreateConvoy(CVehicle*, int32)` (0x42C740)
    fn create_convoy(v: GPtr<u8>, ty: i32) -> u8 = cdecl 0x42C740 => unported;
    /// `CStreaming::PossiblyStreamCarOutAfterCreation(int32)` (0x40BA70)
    fn possibly_stream_car_out_after_creation(model: i32) = cdecl 0x40BA70 => sa_stream::streaming::possibly_stream_car_out_after_creation;
    /// model-info use counter (0x421120, thiscall)
    fn model_info_use_counter(mi: GPtr<u8>) = thiscall 0x421120 => crate::carctrl2::auto_pilot_speed_step;
}

/// `CEntity` scalar deleting destructor (`delete veh`, vtable slot 0 with 1).
fn gorc_delete(veh: GPtr<u8>) {
    entity_vdelete(veh, 1);
}

/// The position pointer of an entity (matrix +0x30 or placement +4).
fn pos_of(e: GPtr<u8>) -> GPtr<f32> {
    entity_pos(e)
}

/// `CPathNode::GetPosition` into a fresh local; returns the 3 floats.
fn node_pos(n: GPtr<u8>) -> [f32; 3] {
    let mut b = [0f32; 3];
    let p = get_position(n, GPtr::from_raw(b.as_mut_ptr()));
    [p.read(), p.wrapping_index(1).read(), p.wrapping_index(2).read()]
}

/// `navi(L)`: `m_pNaviNodes[L >> 10] + (L & 0x3FF) * 0xE` for a navi link address word.
fn navi_link(l: u32) -> GPtr<u8> {
    g::<GPtr<u8>>((0x96F974 + (l >> 10) * 4) as usize)
        .read()
        .byte_add(((l & 0x3FF) * 0xE) as isize)
}

/// 2D length of `VectorSub(a, b)` as the sequences `fld v.y; fld v.x; fld st0; fmul st1; fld st2; fmul st3;
/// faddp; fsqrt` compute it: `x*x + y*y`.
fn len2d_sub(a: GPtr<f32>, b: GPtr<f32>) -> X87 {
    let mut o = [0f32; 3];
    let v = GPtr::<u8>::cast::<f32>(vector_sub(GPtr::<f32>::cast::<u8>(GPtr::from_raw(o.as_mut_ptr())), a.cast::<u8>(), b.cast::<u8>()));
    let vy = x(v.wrapping_index(1).read());
    let vx = x(v.read());
    vx.fmul(vx).fadd(vy.fmul(vy)).fsqrt()
}

/// `CCarCtrl::GenerateOneRandomCar()` (0x430050, entry `nop; jmp` to `sub esp, 0x12C` at 0x403AEE; spec
/// CCarCtrl.p3.md, every block re-read against the bytes). Budget (car counts against the motorway multiplier
/// times the car limit and the popcycle car percentages), model (police car on wanted level 2+ within the
/// pursuit limits and timers, else `ChooseModel`, LA riots police), search direction (camera looking down, the
/// player's vehicle speed direction with frame-dependent dot limits, the camera 2D direction),
/// `GenerateCarCreationCoors2`, spawn probability of the two nodes, boats on water nodes, clearance, lanes
/// (one past the node's links when N2 is not linked, kept), gang zones, the vehicle (no null check, kept) and
/// its autopilot (cruise speeds, missions, mad drivers), the position on the link (`frac` clamped by half the
/// model length), the next link, the orientation, the curve parameters (`CalcSpeedScaleFactor`,
/// `CalcCurvePoint`), the ground (water level or two vertical lines, at most 7.0 away), status, the visibility
/// tests (on screen: farther than the camera range or nearer than 150 / 120; off screen: farther than 45 m
/// scaled), the clearance and approach test, colours, `CWorld::Add`, damage, occupants (police chases,
/// convoys, mad drivers, police occupants) and the law enforcer state. Every stored f32 of the original is
/// stored (rounded) here at the same point.
#[hook(addr = 0x430050, conv = cdecl, name = "CCarCtrl::GenerateOneRandomCar", expect = "90 E9 98 3A FD FF")]
pub fn generate_one_random_car() {
    // Block A: budget
    let c = find_player_centre_of_world(i32::from(sa_world::world::cworld::PLAYER_IN_FOCUS.get())).cast::<f32>();
    let mut cen = [c.read(), c.wrapping_index(1).read(), c.wrapping_index(2).read()];
    let s = GPtr::<u8>::cast::<f32>(find_player_speed(-1));
    let spd = [s.read(), s.wrapping_index(1).read(), s.wrapping_index(2).read()];
    let gi = |a: usize| g::<i32>(a).read();
    let total = gi(0x9690AC)
        .wrapping_add(gi(0x9690A8))
        .wrapping_add(gi(0x96909C))
        .wrapping_add(gi(0x969098))
        .wrapping_add(gi(0x969094));
    let mut dens = crate::carctrl::CAR_DENSITY_MULTIPLIER.get();
    if cull_zones_fewer_cars() != 0 {
        dens = x(dens).fmul_m(f32::from_bits(0x3F19_999A)).to_f32();
    }
    let tf = xi(total).to_f32();
    let m1 = X87::from_f64_exact(find_car_multiplier_motorway())
        .fmul(xi(sa_core::inifile::MAX_NUMBER_OF_CARS_IN_USE.get() as i32))
        .fmul_m(dens);
    if !m1.fcom(x(tf)).test_parity(0x41) {
        return;
    }
    let m2 = X87::from_f64_exact(find_car_multiplier_motorway());
    let p = |a: usize| g::<f32>(a).read();
    let sum = x(p(0xC0BC30))
        .fadd_m(p(0xC0BC34))
        .fadd_m(p(0xC0BC38))
        .fadd_m(p(0xC0BC3C));
    if !sum.fmul(m2).fmul_m(dens).fcom(x(tf)).test_parity(0x41) {
        return;
    }
    // Block B: model
    let wl = || rd::<i32>(find_player_wanted(-1), 0x2C);
    let now = || sa_core::timer::TIME_MS.get();
    let mut ty = [0i32; 1];
    let mut model: i32;
    let police = wl() > 1
        && crate::carctrl::num_law_enforcer_cars().read() < i32::from(rd::<u8>(find_player_wanted(-1), 0x1A))
        && {
            let w1 = find_player_wanted(-1);
            let w2 = find_player_wanted(-1);
            rd::<u8>(w2, 0x18) < rd::<u8>(w1, 0x19)
        }
        && sa_core::game::CURR_AREA.get() == 0
        && gang_war_fighting_going_on() == 0
        && (wl() > 3 || {
            let l = wl();
            let last = crate::carctrl::last_time_law_enforcer_created().read();
            let t = now();
            (l > 2 && t > last.wrapping_add(5000)) || t > last.wrapping_add(8000)
        });
    if police {
        model = choose_police_car_model(0);
        ty[0] = 13;
    } else {
        model = choose_model_call(GPtr::from_raw(ty.as_mut_ptr()));
        if model == -1 {
            return;
        }
        if (ty[0] == 13 || ty[0] == 0x18) && wl() >= 1 {
            return;
        }
    }
    if la_riots_active_here() != 0
        && LA_RIOTS_NO_POLICE_CARS.get() == 0
        && ((rand_at(0x43027A) & 0x7F) as i8) < 0x37
    {
        model = choose_police_car_model(0);
        ty[0] = 13;
    }
    // Block C: search direction
    let mut top_down = false;
    let (dir_x, dir_y, dot_limit, want_ahead): (f32, f32, f32, u8);
    let frame = || sa_core::timer::FRAME_COUNTER.get();
    let cam_dir = || (CAM_FORWARD_X.get(), CAM_FORWARD_Y.get());
    let by_frame_parity = |d: (f32, f32)| {
        if frame() & 1 == 0 {
            (d.0, d.1, f32::from_bits(0x3F34_FDF4), 1u8)
        } else {
            (d.0, d.1, f32::from_bits(0x3F34_FDF4), 0u8)
        }
    };
    if !jp5(x(g::<f32>(0xB6F9B4).read()), x(f32::from_bits(0xBF66_6666))) {
        top_down = true;
        (dir_x, dir_y, dot_limit, want_ahead) =
            (f32::from_bits(0x3F34_FDF4), f32::from_bits(0x3F34_FDF4), -1.0, 1);
    } else {
        let pv = Vehicle::from(find_player_vehicle(-1, 0));
        if pv.is_null() {
            (dir_x, dir_y, dot_limit, want_ahead) = by_frame_parity(cam_dir());
        } else {
            let my = x(pv.move_speed().y().read());
            let mx = pv.move_speed().x().read();
            let sp = my.fmul(my).fadd(x(mx).fmul_m(mx)).fsqrt();
            let k85 = f32::from_bits(0x3F59_999A);
            let k707 = f32::from_bits(0x3F34_FDF4);
            let table = if !jne_mask(sp, x(f32::from_bits(0x3ECC_CCCD)), 0x41) {
                Some([(k85, 1u8), (k85, 1), (k707, 1), (k707, 0)])
            } else if !jne_mask(sp, x(f32::from_bits(0x3DCC_CCCD)), 0x41) {
                Some([(k85, 1u8), (k707, 1), (k707, 0), (k707, 0)])
            } else {
                None
            };
            match table {
                Some(t) => {
                    let inv = sp.fdivr_m(1.0);
                    let dx = x(mx).fmul(inv).to_f32();
                    let dy = inv.fmul(my).to_f32();
                    let (dl, wa) = t[(frame() & 3) as usize];
                    (dir_x, dir_y, dot_limit, want_ahead) = (dx, dy, dl, wa);
                }
                None => {
                    (dir_x, dir_y, dot_limit, want_ahead) = by_frame_parity(cam_dir());
                }
            }
        }
    }
    let _ = dir_y;
    // Block D: creation point (`frac` shares the dirY slot)
    let restrict = if ty[0] == 13 {
        let w = find_player_wanted(-1);
        if rd::<i32>(w, 0x2C) >= 1 {
            (w.addr() as u32) & !0xFF
        } else {
            1
        }
    } else {
        1
    };
    let range1 = x(g::<f32>(0xB6F11C).read()).fmul_m(160.0).to_f32();
    let mut coors = [0f32; 3];
    let mut n1a = [0u32; 1];
    let mut n2a = [0u32; 1];
    let mut frac = [dir_y; 1];
    let cp = GPtr::from_raw(coors.as_mut_ptr());
    let n1p = GPtr::<u32>::from_raw(n1a.as_mut_ptr());
    let n2p = GPtr::<u32>::from_raw(n2a.as_mut_ptr());
    let fp = GPtr::<f32>::from_raw(frac.as_mut_ptr());
    if generate_car_creation_coors2_call(
        cen[0],
        cen[1],
        cen[2],
        dir_x,
        dir_y,
        dot_limit,
        u32::from(want_ahead),
        range1,
        38.0,
        cp,
        n1p,
        n2p,
        fp,
        restrict,
        0,
    ) == 0
    {
        return;
    }
    // Block E: node checks, boats, clearance, lanes
    let n1 = n1a[0];
    let n2 = n2a[0];
    let nodes = |a: u32| g::<GPtr<u8>>((0x96F854 + (a & 0xFFFF) * 4) as usize).read();
    let n1node = (n1 >> 16) * 0x1C;
    let n2node = (n2 >> 16) * 0x1C;
    let pa = rd::<u8>(nodes(n2), (n2node + 0x1A) as isize) & 0xF;
    let pb = rd::<u8>(nodes(n1), (n1node + 0x1A) as isize) & 0xF;
    let prob = if pb < pa { pb } else { pa };
    let mut is_boat = false;
    if (rand_at(0x4304BE) & 0xF) as u32 > u32::from(prob) {
        return;
    }
    let radius = if rd::<u8>(nodes(n1), (n1node + 0x18) as isize) & 0x80 != 0 {
        is_boat = true;
        if ty[0] == 13 {
            model = 0x1AE;
            ty[0] = 0x18;
            if g::<u8>(0x8E6E68).read() != 1 {
                request_model(0x1AE, 8);
                return;
            }
        } else {
            model = pick_least_used_model(LOADED_CAR_GROUPS.ptr().cast(), 1);
            if model == -1 || g::<u8>((0x8E4CD0 + model * 20) as usize).read() != 1 {
                return;
            }
        }
        40.0
    } else {
        8.0
    };
    let mut cnt = [0i16; 2];
    find_objects_kinda_colliding(
        cp,
        radius,
        1,
        GPtr::from_raw(cnt.as_mut_ptr()),
        2,
        GPtr::NULL,
        0,
        1,
        1,
        0,
        0,
    );
    if cnt[0] != 0 {
        return;
    }
    let n1n = nodes(n1).byte_add(n1node as isize);
    let num_links = i32::from(rd::<u8>(n1n, 0x18) & 0xF);
    let base = i32::from(rd::<i16>(n1n, 0x10));
    let node_links = g::<GPtr<u32>>((0x96FA94 + (n1 & 0xFFFF) * 4) as usize).read();
    let mut i: i16 = 0;
    if num_links != 0 {
        loop {
            let l = node_links.wrapping_index(i32::from(i) + base);
            if node_ne(l.cast(), n2p.cast()) & 0xFF == 0 {
                break;
            }
            i = i.wrapping_add(1);
            if i32::from(i) >= num_links {
                break;
            }
        }
    }
    let navi_links = g::<GPtr<u16>>((0x96FDF4 + (n1 & 0xFFFF) * 4) as usize).read();
    let nav = navi_links.wrapping_index(base + i32::from(i)).read();
    let lnk = navi_link(u32::from(nav));
    let lanes: i16 = if node_eq(GPtr::<u16>::cast::<u8>(lnk.byte_add(4).cast()), GPtr::<u16>::cast::<u8>(n2p.cast())) as u32 & 0xFF != 0 {
        i16::from(rd::<u8>(lnk, 0xB) & 7)
    } else {
        i16::from((rd::<u8>(lnk, 0xB) >> 3) & 7)
    };
    if lanes > 1 {
        if rd::<u32>(model_info(model), 0x3C) == 10 {
            return;
        }
    } else if model == 0x1B5 || model == 0x1AF {
        return;
    }
    if lanes == 0 {
        return;
    }
    let mut gang_zone = false;
    if !crate::popcycle::CURR_ZONE.get().is_null() {
        let zi = ZoneInfo::from(get_zone_info(cp, GPtr::<GPtr<u8>>::cast::<u8>(GPtr::NULL)));
        let z = i32::from(zi.flags().read().bits() & 0x1F);
        if (0x11..=0x13).contains(&z) {
            if z != crate::popcycle::CURRENT_ZONE_TYPE.get() {
                return;
            }
            gang_zone = true;
        }
    }
    // Block F: vehicle and driving parameters
    let veh = Vehicle::from(get_new_vehicle_call(model, 1));
    let t = ty[0];
    veh.auto_pilot().ending_route_node().area_id().write(0xFFFF);
    veh.auto_pilot().current_address().packed().write(n1);
    veh.auto_pilot().starting_route_node().packed().write(n2);
    let rnd = |a: f32, b: f32| ftol32(X87::from_f64_exact(random_float_in_range(a, b).to_f64())) as u8;
    if t == 13 {
        veh.auto_pilot().temp_action().write(0);
        if wl() == 0 {
            veh.auto_pilot().cruise_speed().write(rnd(18.0, 24.0));
            veh.auto_pilot().car_driving_style().write(0);
            veh.auto_pilot().car_mission().write(1);
        } else {
            veh.auto_pilot().cruise_speed().write(find_police_car_speed(veh.into()) as u8);
            let m = if get_vehicle_appearance(veh.into()) as i32 == 2 {
                find_police_bike_mission()
            } else {
                find_police_car_mission()
            };
            veh.auto_pilot().car_mission().write(m);
            veh.auto_pilot().car_driving_style().write(2);
        }
        if model == 0x1EA {
            veh.primary_color().write(0);
            veh.secondary_color().write(0);
        }
        veh.vehicle_flags2().byte_insert(VehicleFlags2::CREATED_AS_POLICE_VEHICLE);
    } else if t == 0x18 {
        veh.auto_pilot().temp_action().write(0);
        veh.auto_pilot().cruise_speed().write(rnd(14.0, 18.0));
        veh.auto_pilot().car_driving_style().write(2);
        veh.auto_pilot().car_mission().write(find_police_boat_mission());
        veh.vehicle_flags2().byte_insert(VehicleFlags2::CREATED_AS_POLICE_VEHICLE);
    } else {
        veh.auto_pilot().cruise_speed().write(rnd(13.0, 21.0));
        if t == 3 {
            veh.auto_pilot().cruise_speed().write(rnd(18.0, 27.0));
        } else if t == 1 {
            veh.auto_pilot().cruise_speed().write(rnd(10.0, 15.0));
        }
        let vm = veh.model_index().read() as i16;
        let col = ColModel::from(rd::<GPtr<u8>>(model_info(i32::from(vm)), 0x14));
        let long = !jne_mask(x(col.bound_box().max().y().read()).fsub_m(col.bound_box().min().y().read()), x(10.0), 0x41);
        if long || t == 5 {
            let c3 = i32::from(veh.auto_pilot().cruise_speed().read()) * 3;
            veh.auto_pilot().cruise_speed().write((c3 / 4) as u8);
        }
        if is_boat {
            let fast = vm == 0x1BE || vm == 0x1C4 || vm == 0x1ED;
            veh.auto_pilot().cruise_speed().write(if fast { rnd(25.0, 35.0) } else { rnd(15.0, 24.0) });
        }
        veh.auto_pilot().car_mission().write(1);
        veh.auto_pilot().temp_action().write(0);
        veh.auto_pilot().car_driving_style().write(0);
    }
    if veh.model_index().read() == 0x1A7 {
        veh.vehicle_flags2().byte_insert(VehicleFlags2::SIREN_OR_ALARM);
    }
    veh.auto_pilot().next_path_node_info().packed().write(nav);
    let lane = (rand_at(0x4308C1) % i32::from(lanes)) as u8;
    veh.auto_pilot().current_lane().write(lane as i8);
    veh.auto_pilot().next_lane().write(lane as i8);
    let n = if la_riots_active_here() != 0 {
        0x50
    } else {
        match get_vehicle_appearance(veh.into()) as i32 {
            2 => 0x32,
            4 => 0xA,
            _ => 0xC8,
        }
    };
    let mut mad = false;
    if !is_boat && t != 13 && !gang_zone && (random_int_in_range(0, n) == 0 || g::<u8>(0x96914F).read() != 0)
    {
        mad = true;
        frac[0] = 1.0;
    }
    // Block G: position on the link
    let vcol = rd::<GPtr<u8>>(model_info(i32::from(veh.model_index().read() as i16)), 0x14);
    let node1 = nodes(n1).byte_add(n1node as isize);
    let half = x(rd::<f32>(vcol, 0x10))
        .fsub_m(rd::<f32>(vcol, 4))
        .fmul_m(0.5)
        .fadd_m(1.0)
        .to_f32();
    let p1y_a = node_pos(node1)[1];
    let node2 = nodes(n2).byte_add(n2node as isize);
    let p1y_b = node_pos(node1)[1];
    let p1x_a = node_pos(node1)[0];
    let p2_a = node_pos(node2);
    let p1x_b = node_pos(node1)[0];
    let p2_b = node_pos(node2);
    let p2_c = node_pos(node2);
    let dy_f = x(p1y_b).fsub_m(p2_c[1]).to_f32();
    let p2_d = node_pos(node2);
    let t1 = x(p1y_a).fsub_m(p2_d[1]).fmul_m(dy_f);
    let dx = x(p1x_b).fsub_m(p2_b[0]);
    let dx2 = x(p1x_a).fsub_m(p2_a[0]);
    let len = t1.fadd(dx.fmul(dx2)).fsqrt();
    if !jp5(x(0.5).fmul(len), x(half)) {
        frac[0] = 0.5;
    } else {
        let q = len.fdivr_m(half);
        if jne_mask(x(frac[0]), q, 0x41) {
            frac[0] = q.to_f32();
        }
        let r = q.fsubr_m(1.0);
        if jp5(x(frac[0]), r) {
            frac[0] = r.to_f32();
        }
    }
    veh.auto_pilot().next_direction().write((if node_lt(n1p.cast(), n2p.cast()) & 0xFF != 0 {
            0xFF
        } else {
            1
        }) as i8);
    let node1 = nodes(n1).byte_add(n1node as isize);
    let nl1 = i32::from(rd::<u8>(node1, 0x18) & 0xF);
    if nl1 == 1 {
        gorc_delete(veh.into());
        return;
    }
    let (a, k) = loop {
        let k = rand_at(0x430AD5) % i32::from(rd::<u8>(node1, 0x18) & 0xF);
        let idx = i32::from(rd::<i16>(nodes(n1).byte_add(n1node as isize), 0x10)) + i32::from(k as i16);
        let a = g::<GPtr<u16>>((0x96FDF4 + (n1 & 0xFFFF) * 4) as usize)
            .read()
            .wrapping_index(idx)
            .read();
        if a != veh.auto_pilot().next_path_node_info().packed().read() {
            break (a, k);
        }
    };
    veh.auto_pilot().current_path_node_info().packed().write(a);
    if nodes(u32::from(a >> 10)).is_null() {
        gorc_delete(veh.into());
        return;
    }
    let idx = i32::from(rd::<i16>(nodes(n1).byte_add(n1node as isize), 0x10)) + i32::from(k as i16);
    let lk = g::<GPtr<u32>>((0x96FA94 + (n1 & 0xFFFF) * 4) as usize)
        .read()
        .wrapping_index(idx);
    veh.auto_pilot().current_direction().write((if node_lt(lk.cast(), n1p.cast()) & 0xFF != 0 {
            0xFF
        } else {
            1
        }) as i8);
    // orientation
    let node2 = nodes(n2).byte_add(n2node as isize);
    let node1 = nodes(n1).byte_add(n1node as isize);
    let mut b1 = [0f32; 3];
    let pp1 = get_position(node1, GPtr::from_raw(b1.as_mut_ptr()));
    let mut b2 = [0f32; 3];
    let pp2 = get_position(node2, GPtr::from_raw(b2.as_mut_ptr()));
    let mut dd = [0f32; 3];
    let d = GPtr::<u8>::cast::<f32>(vector_sub(GPtr::<f32>::cast::<u8>(GPtr::from_raw(dd.as_mut_ptr())), pp2.cast::<u8>(), pp1.cast::<u8>()));
    let mut d3 = [d.read(), d.wrapping_index(1).read(), d.wrapping_index(2).read()];
    let (ddx, ddy) = (d.read(), d.wrapping_index(1).read());
    let l = x(ddy).fmul_m(ddy).fadd(x(ddx).fmul_m(ddx)).fsqrt();
    let (d2x, d2y) = if !l.fcom(x(0.0)).test_parity(0x44) {
        (1.0f32, ddy)
    } else {
        let inv = l.fdivr_m(1.0);
        (x(ddx).fmul(inv).to_f32(), inv.fmul_m(ddy).to_f32())
    };
    vector_normalise(GPtr::<f32>::cast::<[f32;3]>(GPtr::from_raw(d3.as_mut_ptr())));
    let mat = |o: isize, v: f32| veh.matrix().get().ptr().byte_add(o).cast::<f32>().write(v);
    let neg = x(d2x).fchs().to_f32();
    mat(0x10, d3[0]);
    mat(0x14, d3[1]);
    mat(0x18, d3[2]);
    mat(0, d2y);
    mat(4, neg);
    mat(8, 0.0);
    mat(0x20, 0.0);
    mat(0x24, 0.0);
    mat(0x28, 1.0);
    // frac2
    let nc = veh.auto_pilot().current_address().packed().read();
    let ln = u32::from(veh.auto_pilot().next_path_node_info().packed().read());
    let lp = |l: u32, buf: &mut [f32; 3]| uncompress(navi_link(l).cast(), GPtr::from_raw(buf.as_mut_ptr()));
    let npos = |n: u32, buf: &mut [f32; 3]| get_position(node_of(n), GPtr::from_raw(buf.as_mut_ptr()));
    let (mut q1, mut q2) = ([0f32; 3], [0f32; 3]);
    let pnc = npos(nc, &mut q1);
    let lnc = lp(ln, &mut q2);
    let d_a = len2d_sub(lnc, pnc).to_f32();
    let nn = veh.auto_pilot().starting_route_node().packed().read();
    let (mut q3, mut q4) = ([0f32; 3], [0f32; 3]);
    let pnn = npos(nn, &mut q3);
    let lnn = lp(ln, &mut q4);
    let d_b = len2d_sub(lnn, pnn);
    let ratio = d_b.fadd_m(d_a).fdivr_m(d_a);
    let lc: u32;
    let ln2: u32;
    let frac2_x = if !jne_mask(ratio, x(frac[0]), 0x41) {
        lc = u32::from(veh.auto_pilot().current_path_node_info().packed().read());
        ln2 = ln;
        let (mut q5, mut q6) = ([0f32; 3], [0f32; 3]);
        let pc = npos(nc, &mut q5);
        let lcc = lp(lc, &mut q6);
        let d_c = len2d_sub(lcc, pc).to_f32();
        let mut q7 = [0f32; 3];
        let pc2 = npos(nc, &mut q7);
        let e = len2d_sub(cp, pc2);
        e.fadd_m(d_c).fdiv(x(d_c).fadd_m(d_a))
    } else {
        pick_next_node_randomly(veh.into());
        let nc = veh.auto_pilot().current_address().packed().read();
        ln2 = u32::from(veh.auto_pilot().next_path_node_info().packed().read());
        let (mut q5, mut q6) = ([0f32; 3], [0f32; 3]);
        let pc = npos(nc, &mut q5);
        let lnc = lp(ln2, &mut q6);
        let mut vb = [0f32; 3];
        let v = GPtr::<u8>::cast::<f32>(vector_sub(GPtr::<f32>::cast::<u8>(GPtr::from_raw(vb.as_mut_ptr())), lnc.cast::<u8>(), pc.cast::<u8>()));
        lc = u32::from(veh.auto_pilot().current_path_node_info().packed().read());
        let (mut q7, mut q8) = ([0f32; 3], [0f32; 3]);
        let pc2 = npos(nc, &mut q7);
        let lcc = lp(lc, &mut q8);
        let d_c = len2d_sub(lcc, pc2).to_f32();
        let mut q9 = [0f32; 3];
        let pc3 = npos(nc, &mut q9);
        let e = len2d_sub(cp, pc3);
        let (vx, vy) = (v.read(), v.wrapping_index(1).read());
        let num = e.fsubr_m(d_c);
        let vl = x(vx).fmul_m(vx).fadd(x(vy).fmul_m(vy)).fsqrt();
        num.fdiv(vl.fadd_m(d_c))
    };
    let mut frac2 = frac2_x.to_f32();
    if !jne_mask(x(0.0), x(frac2), 0x41) {
        frac2 = 0.0;
    } else if !jp5(x(1.0), x(frac2)) {
        frac2 = 1.0;
    }
    // Block H: curve setup
    let lcl = CarPathLink::from(navi_link(lc));
    let lnl = CarPathLink::from(navi_link(ln2));
    let s1 = xi(i32::from(veh.auto_pilot().current_direction().read()));
    let k01 = f32::from_bits(0x3C23_D70A);
    let d1x = xi(i32::from(lcl.dir().x().read())).fmul_m(k01).fmul(s1).to_f32();
    let d1y = xi(i32::from(lcl.dir().y().read())).fmul_m(k01).fmul(s1).to_f32();
    let s2 = xi(i32::from(veh.auto_pilot().next_direction().read()));
    let d2x = xi(i32::from(lnl.dir().x().read())).fmul_m(k01).fmul(s2).to_f32();
    let d2y = xi(i32::from(lnl.dir().y().read())).fmul_m(k01).fmul(s2).to_f32();
    let k54 = f32::from_bits(0x40AC_CCCD);
    let mut lo1 = X87::from_f64_exact(one_way_lane_offset(lcl.into()).to_f64())
        .fadd(xi(i32::from(veh.auto_pilot().current_lane().read())))
        .fmul_m(k54)
        .to_f32();
    let mut lo2 = X87::from_f64_exact(one_way_lane_offset(navi_link(u32::from(veh.auto_pilot().next_path_node_info().packed().read()))).to_f64())
        .fadd(xi(i32::from(veh.auto_pilot().next_lane().read())))
        .fmul_m(k54)
        .to_f32();
    if (veh.sub_kind().read().into_raw() as u32) == 10 {
        let k = f32::from_bits(0x3FBA_9FBF);
        lo1 = x(lo1).fadd_m(k).to_f32();
        lo2 = x(lo2).fadd_m(k).to_f32();
    }
    let nnv = veh.auto_pilot().starting_route_node().packed().read();
    let sb = (rd::<u8>(node_of(nnv), 0x19) >> 4) & 3;
    veh.auto_pilot().field_41().write(sb as i8);
    let m = X87::from_f64_exact(find_speed_multiplier_with_speed_from_nodes(u32::from(sb)));
    veh.auto_pilot().speed_mult().write(m.to_f32());
    let speed = xi(i32::from(veh.auto_pilot().cruise_speed().read())).fmul(m).to_f32();
    veh.auto_pilot().speed().write(speed);
    let lnl = CarPathLink::from(navi_link(u32::from(veh.auto_pilot().next_path_node_info().packed().read())));
    let lcl = CarPathLink::from(navi_link(u32::from(veh.auto_pilot().current_path_node_info().packed().read())));
    let lo2_d2x = x(lo2).fmul_m(d2x).to_f32();
    let end_y = xi(i32::from(lnl.posn().y().read())).fmul_m(0.125).fsub_m(lo2_d2x);
    let lo2_d2y = x(lo2).fmul_m(d2y).to_f32();
    let end_x = xi(i32::from(lnl.posn().x().read())).fmul_m(0.125).fadd_m(lo2_d2y);
    let mut end = [end_x.to_f32(), end_y.to_f32(), 0.0];
    let lo1_d1x = x(lo1).fmul_m(d1x).to_f32();
    let start_y = xi(i32::from(lcl.posn().y().read())).fmul_m(0.125).fsub_m(lo1_d1x);
    let lo1_d1y = x(lo1).fmul_m(d1y).to_f32();
    let start_x = xi(i32::from(lcl.posn().x().read())).fmul_m(0.125).fadd_m(lo1_d1y);
    let mut start = [start_x.to_f32(), start_y.to_f32(), 0.0];
    let scale = X87::from_f64_exact(calc_speed_scale_factor(
        GPtr::from_raw(start.as_mut_ptr()),
        GPtr::from_raw(end.as_mut_ptr()),
        d1x,
        d1y,
        d2x,
        d2y,
    ));
    let ss = ftol32(scale.fmul(x(1000.0).fdiv_m(veh.auto_pilot().speed().read())));
    veh.auto_pilot().speed_scale_factor().write(ss as u32);
    let ss_f = xi(ss);
    let u32f = |v: u32| {
        let f = xi(v as i32);
        if (v as i32) < 0 {
            f.fadd_m(4_294_967_296.0)
        } else {
            f
        }
    };
    let t0 = ftol32(u32f(now()).fsub(x(frac2).fmul(ss_f)));
    veh.auto_pilot().curve_start_time().write(t0);
    let mut d1v = [d1x, d1y, 0.0];
    let mut d2v = [d2x, d2y, 0.0];
    let mut end2 = end;
    let mut start2 = start;
    let tt = u32f(now().wrapping_sub(t0 as u32)).fdiv(ss_f).to_f32();
    let mut speed_out = [0f32; 3];
    calc_curve_point(
        GPtr::from_raw(start2.as_mut_ptr()),
        GPtr::from_raw(end2.as_mut_ptr()),
        GPtr::from_raw(d1v.as_mut_ptr()),
        GPtr::from_raw(d2v.as_mut_ptr()),
        tt,
        ss,
        cp,
        GPtr::from_raw(speed_out.as_mut_ptr()),
    );
    // Block I: final position
    let node1 = nodes(n1).byte_add(n1node as isize);
    let node2 = nodes(n2).byte_add(n2node as isize);
    let (mut r1, mut r2, mut r3) = ([0f32; 3], [0f32; 3], [0f32; 3]);
    let pn2 = get_position(node2, GPtr::from_raw(r1.as_mut_ptr()));
    let pn1 = get_position(node1, GPtr::from_raw(r2.as_mut_ptr()));
    let dv = GPtr::<u8>::cast::<f32>(vector_sub(GPtr::<f32>::cast::<u8>(GPtr::from_raw(r3.as_mut_ptr())), pn1.cast::<u8>(), pn2.cast::<u8>()));
    let mut dir = [
        dv.read(),
        dv.wrapping_index(1).read(),
        dv.wrapping_index(2).read(),
    ];
    let dirp = GPtr::from_raw(dir.as_mut_ptr());
    let mag = X87::from_f64_exact(vector_magnitude(dirp.cast::<u32>()));
    let sc = x(2.0).fdiv(mag).to_f32();
    let (mut r4, mut r5) = ([0f32; 3], [0f32; 3]);
    let scaled = GPtr::<u8>::cast::<f32>(vector_scale(GPtr::<f32>::cast::<u8>(GPtr::from_raw(r4.as_mut_ptr())), dirp.cast::<u8>(), sc));
    let pv = GPtr::<u8>::cast::<f32>(vector_add(GPtr::<f32>::cast::<u8>(GPtr::from_raw(r5.as_mut_ptr())), cp.cast::<u8>(), scaled.cast::<u8>()));
    let mut pp = [
        pv.read(),
        pv.wrapping_index(1).read(),
        pv.wrapping_index(2).read(),
    ];
    let a_z = x(1.0).fsub_m(frac[0]).fmul_m(node_pos(node1)[2]).to_f32();
    let mut gz = f32::from_bits(0x4E6E_6B28);
    pp[2] = x(frac[0]).fmul_m(node_pos(node2)[2]).fadd_m(a_z).to_f32();
    let ppp = GPtr::from_raw(pp.as_mut_ptr());
    if is_boat {
        let mut wlv = [0f32; 1];
        if get_water_level(pp[0], pp[1], pp[2], GPtr::<f32>::cast::<u8>(GPtr::from_raw(wlv.as_mut_ptr())), 1, GPtr::NULL) == 0 {
            gorc_delete(veh.into());
            return;
        }
        gz = wlv[0];
    } else {
        let mut cpt = [0u32; 12];
        let mut ent = [0u32; 1];
        let cpp = GPtr::<u8>::from_raw(cpt.as_mut_ptr().cast());
        let entp = GPtr::from_raw(ent.as_mut_ptr());
        if process_vertical_line_g(ppp.cast::<u8>(), 1000.0, cpp, entp.cast::<u8>(), 1, 0, 0, 0, 1, 0, GPtr::NULL) != 0 {
            gz = rd::<f32>(cpp, 8);
        }
        if process_vertical_line_g(ppp.cast::<u8>(), -1000.0, cpp, entp.cast::<u8>(), 1, 0, 0, 0, 1, 0, GPtr::NULL) != 0 {
            let a = abs_fchs(x(rd::<f32>(cpp, 8)).fsub_m(pp[2]));
            let b = abs_fchs(x(gz).fsub_m(pp[2]));
            if !jp5(a, b) {
                gz = rd::<f32>(cpp, 8);
            }
        }
    }
    if !x(gz).fcom(x(f32::from_bits(0x4E6E_6B28))).test_parity(0x44) {
        gorc_delete(veh.into());
        return;
    }
    if !abs_fchs(x(gz).fsub_m(pp[2])).fcom(x(7.0)).test_any(0x41) {
        gorc_delete(veh.into());
        return;
    }
    if is_boat_model(i32::from(veh.model_index().read() as i16)) {
        ppp.wrapping_index(2).write(gz);
        veh.extended_removal_range().write(0xFF);
    } else {
        ppp.wrapping_index(2).write(
            X87::from_f64_exact(vehicle_get_height_above_road(veh.into()))
                .fadd_m(gz)
                .to_f32(),
        );
    }
    placeable_set_posn_v(veh.into(), ppp);
    veh.move_speed().x().write(0.0);
    veh.move_speed().y().write(0.0);
    veh.move_speed().z().write(0.0);
    let mut spd_l = spd;
    let (mut r6, mut r7) = ([0f32; 3], [0f32; 3]);
    let sdiv = GPtr::<u8>::cast::<f32>(vector_div(
        GPtr::<f32>::cast::<u8>(GPtr::from_raw(r6.as_mut_ptr())),
        GPtr::<f32>::cast::<u8>(GPtr::from_raw(speed_out.as_mut_ptr())),
        60.0,
    ));
    let rel = GPtr::<u8>::cast::<f32>(vector_sub(
        GPtr::<f32>::cast::<u8>(GPtr::from_raw(r7.as_mut_ptr())),
        sdiv.cast::<u8>(),
        GPtr::<f32>::cast::<u8>(GPtr::from_raw(spd_l.as_mut_ptr())),
    ));
    let cp2x = x(coors[0]).fsub_m(cen[0]).to_f32();
    let (relx, rely) = (rel.read(), rel.wrapping_index(1).read());
    let cp2y = x(coors[1]).fsub_m(cen[1]).to_f32();
    let t = ty[0];
    let st = rd::<u8>(veh.into(), 0x36);
    let status = |v: u8| wr::<u8>(veh.into(), 0x36, veh.info().kind().get() | v);
    if t == 13 {
        status(if veh.auto_pilot().car_mission().read() == 1 { 0x10 } else { 0x18 });
    } else if t == 0x18 || is_boat {
        status(0x18);
    } else if st & 0xF8 != 0x18 {
        status(0x10);
    }
    set_clump_alpha(veh.rw_object().read(), 0);
    if g::<u8>(0x969176).read() != 0 && (veh.kind().read().into_raw() as u32) == 0 {
        vehicle_add_upgrade(veh.into(), i32::from(sa_stream::modelinfo::model_indices::MODEL_INDICES_B.ptr().cast::<u16>().wrapping_index(22).read()));
    }
    // Block J: visibility and acceptance
    let k = g::<f32>(0xB6F11C).read();
    let ext = xi(i32::from(veh.extended_removal_range().read())).to_f32();
    if entity_get_is_on_screen(veh.into()) != 0 {
        let dp = len2d_sub(GPtr::from_raw(cen.as_mut_ptr()), pos_of(veh.into())).to_f32();
        let vmax = X87::from_f64_exact(float_max(170.0, ext).to_f64());
        if !vmax.fmul_m(k).fcom(x(dp)).test_parity(0x05) {
            gorc_delete(veh.into());
            return;
        }
        if !x(k).fmul_m(150.0).fcom(x(dp)).test_any(0x41) {
            gorc_delete(veh.into());
            return;
        }
        let cm = sa_world::world::common::CAM_ENTITY.get();
        let camp: GPtr<f32> = if cm.is_null() {
            CAM_VECTOR.ptr().cast()
        } else {
            cm.byte_add(0x30).cast()
        };
        let dc = len2d_sub(camp, pos_of(veh.into()));
        if !x(k).fmul_m(120.0).fcom(dc).test_any(0x41) || top_down || veh.model_index().read() == 0x1E4 {
            gorc_delete(veh.into());
            return;
        }
    } else {
        let dp = len2d_sub(GPtr::from_raw(cen.as_mut_ptr()), pos_of(veh.into())).to_f32();
        let v = X87::from_f64_exact(float_max(ext, 170.0).to_f64())
            .fmul_m(f32::from_bits(0x3BC0_C0C1))
            .fmul_m(45.0);
        if !jp5(v, x(dp)) && !top_down {
            gorc_delete(veh.into());
            return;
        }
    }
    let r = rd::<f32>(
        rd::<GPtr<u8>>(model_info(i32::from(veh.model_index().read() as i16)), 0x14),
        0x24,
    );
    find_objects_kinda_colliding(
        pos_of(veh.into()),
        r,
        1,
        GPtr::from_raw(cnt.as_mut_ptr()),
        2,
        GPtr::NULL,
        0,
        1,
        1,
        0,
        0,
    );
    if cnt[0] != 0 {
        gorc_delete(veh.into());
        return;
    }
    if jp5(x(relx).fmul_m(cp2x).fadd(x(rely).fmul_m(cp2y)), x(0.0)) {
        gorc_delete(veh.into());
        return;
    }
    choose_vehicle_colour(
        model_info(i32::from(veh.model_index().read() as i16)),
        veh.ptr().byte_add(0x434),
        veh.ptr().byte_add(0x435),
        veh.ptr().byte_add(0x436),
        veh.ptr().byte_add(0x437),
        1,
    );
    world_add(veh.into());
    // Block K: post-add
    let vm = veh.model_index().read();
    if vm == 0x213 || vm == 0x214 || (veh.sub_kind().read().into_raw() as u32) == 10 {
        veh.auto_pilot().cruise_speed().write((i32::from(veh.auto_pilot().cruise_speed().read()) / 3) as u8);
    }
    if la_riots_active_here() != 0 {
        let h = rand_at(0x431C30) % 1000;
        veh.health().write(xi(h).to_f32());
    }
    if t == 13 {
        crate::carctrl::last_time_law_enforcer_created().write(now());
    }
    if veh.model_index().read() == 0x1C9 {
        status(0x18);
        veh.auto_pilot().car_driving_style().write(2);
    }
    if (veh.kind().read().into_raw() as u32) == 0 && (0..=0x17).contains(&t) {
        const DAMAGE: [u8; 24] = [
            0, 1, 2, 2, 0, 0, 0, 2, 2, 2, 2, 2, 2, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
        ];
        match DAMAGE[t as usize] {
            0 if random_int_in_range(0, 0x14) == 0 => automobile_set_random_damage(veh.into(), 0),
            1 if random_int_in_range(0, 8) == 0 => automobile_set_random_damage(veh.into(), 1),
            _ => {}
        }
    }
    if (veh.sub_kind().read().into_raw() as u32) == 9 && veh.auto_pilot().car_driving_style().read() == 0 {
        status(0x18);
        veh.auto_pilot().car_driving_style().write(6);
    }
    let chase = !is_boat
        && t != 13
        && player_get_wanted_level(find_player_ped(-1)) == 0
        && (g::<u8>(0x96914F).read() != 0 || !x(crate::carctrl::TIME_NEXT_MAD_DRIVER_CHASE_CREATED.get()).fcom(x(0.0)).test_parity(0x41))
        && !gang_zone
        && create_police_chase(veh.into(), t, n1) != 0;
    if chase {
        let v = if la_riots_active_here() != 0 {
            random_float_in_range(240.0, 480.0).to_f64()
        } else {
            random_float_in_range(600.0, 1200.0).to_f64()
        };
        crate::carctrl::TIME_NEXT_MAD_DRIVER_CHASE_CREATED.set(X87::from_f64_exact(v).to_f32());
    } else if mad {
        let convoy_model = matches!(vm, 0x1CF | 0x1CD | 0x209 | 0x20A | 0x245 | 0x24A);
        if convoy_model
            && LA_RIOTS.get() == 0
            && random_int_in_range(0, 7) == 0
            && create_convoy(veh.into(), t) != 0
        {
            set_up_driver_and_passengers_for_vehicle(veh.into(), t, 1, 1, 0, 0x63);
        } else {
            set_up_driver_and_passengers_for_vehicle(veh.into(), t, 1, 1, 0, 0x63);
            status(0x18);
            veh.auto_pilot().car_driving_style().write(2);
            let cr = ftol32(xi(i32::from(veh.auto_pilot().cruise_speed().read())).fadd_m(10.0)) as u8;
            veh.auto_pilot().cruise_speed().write(cr);
            let crf = xi(i32::from(cr)).to_f32();
            let (mut r8, mut r9, mut r10) = ([0f32; 3], [0f32; 3], [0f32; 3]);
            let top = placeable_get_top_direction(veh.into(), GPtr::from_raw(r8.as_mut_ptr()));
            let a1 = GPtr::<u8>::cast::<f32>(vector_scale(GPtr::<f32>::cast::<u8>(GPtr::from_raw(r9.as_mut_ptr())), top.cast::<u8>(), crf));
            let a2 = GPtr::<u8>::cast::<f32>(vector_scale(GPtr::<f32>::cast::<u8>(GPtr::from_raw(r10.as_mut_ptr())), a1.cast::<u8>(), f32::from_bits(0x3CA3_D70A)));
            veh.move_speed().x().write(a2.read());
            veh.move_speed().y().write(a2.wrapping_index(1).read());
            veh.move_speed().z().write(a2.wrapping_index(2).read());
            if la_riots_active_here() != 0 || g::<u8>(0x96914F).read() != 0 {
                let drv = veh.driver().get();
                if !drv.is_null() {
                    wr::<u32>(drv.into(), 0x478, rd::<u32>(drv.into(), 0x478) | 0x800);
                }
            }
            veh.vehicle_flags2().byte_insert(VehicleFlags2::MAD_DRIVER);
        }
    } else if t == 13 || t == 0x18 {
        add_police_car_occupants(veh.into(), 0);
    } else {
        crate::carctrl::CAR_IS_BEING_CREATED.set(1);
        set_up_driver_and_passengers_for_vehicle(veh.into(), t, 0, 0, 0, 0x63);
        crate::carctrl::CAR_IS_BEING_CREATED.set(0);
    }
    if t == 13 || t == 0x18 {
        change_law_enforcer_state(veh.into(), 1);
    }
    possibly_stream_car_out_after_creation(i32::from(veh.model_index().read() as i16));
    model_info_use_counter(model_info(i32::from(veh.model_index().read() as i16)));
}

use sa_world::bindings::join_car_with_road_system_goto_coors;
use crate::bindings::generate_one_emergency_services_car;


/// `CCarCtrl::ScriptGenerateOneEmergencyServicesCar(uint32 model, CVector target)` (stub 0x42FBC0 -> 0x1570100,
/// AL): false unless the model is loaded; `GenerateOneEmergencyServicesCar(model, target)` (false on null);
/// autopilot destination (+0x3EC) = target; mission (+0x3BA) = 9 when `JoinCarWithRoadSystemGotoCoors(veh,
/// &target, false, k)` succeeds, else 8. `k` is pushed through an obfuscated pair: `[0x15605D4] - [0x6A3589]`
/// with CF clear = 0xFFD66F0B - 0xFFD66F0B = 0 (decoded from the static image). The original passes the address
/// of its own argument slot as `&target`; the port passes a local copy.
#[hook(addr = 0x42FBC0, conv = cdecl, name = "CCarCtrl::ScriptGenerateOneEmergencyServicesCar", expect = "E9 3B 05 14 01")]
pub fn script_generate_one_emergency_services_car(model: u32, tx: f32, ty: f32, tz: f32) -> u8 {
    if !model_loaded(model) {
        return 0;
    }
    let veh = Vehicle::from(generate_one_emergency_services_car(model as i32, tx, ty, tz));
    if veh.is_null() {
        return 0;
    }
    veh.auto_pilot().destination_coors().x().write(tx);
    veh.auto_pilot().destination_coors().y().write(ty);
    veh.auto_pilot().destination_coors().z().write(tz);
    let mut t = [tx, ty, tz];
    let r = join_car_with_road_system_goto_coors(veh.into(), GPtr::<f32>::cast::<u32>(GPtr::from_raw(t.as_mut_ptr())), 0, 0);
    veh.auto_pilot().car_mission().write(if r != 0 { 9 } else { 8 });
    1
}

use sa_world::bindings::automobile_place_on_road_properly;
use sa_world::bindings::bike_place_on_road_properly;
use sa_world::bindings::get_distance_from_centre_of_mass_to_base_of_model;
use crate::bindings::join_car_with_road_system;

use sa_world::bindings::clear_space_for_mission_entity;
use sa_world::bindings::find_ground_z_for_coord;
use sa_world::bindings::mission_cleanup_add as mission_cleanup_add_entity_to_list;

/// The vehicle pool handle `(index << 8) | flags[index]` (index = (veh - objects) / 0xA18).
fn vehicle_handle(veh: GPtr<u8>) -> i32 {
    let pool = sa_core::pool::VEHICLE_POOL.get().cast::<u8>();
    let index = (veh.addr() as i32).wrapping_sub(rd::<i32>(pool, 0)) / 0xA18;
    i32::from(rd::<GPtr<u8>>(pool, 4).wrapping_index(index).read()) + (index << 8)
}

/// `CCarCtrl::CreateCarForScript(int32 model, CVector pos, bool missionCleanup)` (0x431F80, SEH frame): boats are
/// `new CBoat(model, 2)` (null not checked), others `GetNewVehicleDependingOnCarModel(model, 2)`; z <= -100
/// (`test ah, 0x41; jp`) takes `FindGroundZForCoord(x, y)`; z += `GetDistanceFromCentreOfMassToBaseOfModel()`;
/// position set (matrix or placement); non-boats without mission cleanup are placed on the road (automobiles
/// / bikes), trains (+0x590 == 6) get +0x5B9 bit 0; `ClearSpaceForMissionEntity(&pos, veh)`; status 4 (abandoned),
/// +0x428 bit 3 (non-boats clear bit 4 after `JoinCarWithRoadSystem`, boats before), autopilot defaults (boats:
/// speed 20, cruise 20; others: speed 13, cruise 13, style 0, lanes 0, +0x42A bit 1), +0x1C bit 18 with mission
/// cleanup, `CWorld::Add`, `CMissionCleanup::AddEntityToList(handle, 1)` with mission cleanup; +0x3DC bit 0 for
/// boats and for non-boats that are not helis / planes / trains (+0x594 3, 4, 6). The original passes the
/// address of its own argument slots (updated z) to ClearSpaceForMissionEntity; the port passes a local copy.
#[hook(addr = 0x431F80, conv = cdecl, name = "CCarCtrl::CreateCarForScript", expect = "6A FF 68 BB 74 83 00")]
pub fn create_car_for_script(model: i32, px: f32, py: f32, pz: f32, mission_cleanup: u8) -> GPtr<u8> {
    let boat = is_boat_model(model);
    let veh = Vehicle::from(if boat {
        let m = vehicle_new(0x7E8);
        if m.is_null() { m } else { boat_ctor(m, model, 2) }
    } else {
        get_new_vehicle_call(model, 2)
    });
    let mut z = pz;
    if !x(z).fcom(x(-100.0)).test_parity(0x41) {
        z = X87::from_f64_exact(find_ground_z_for_coord(px, py)).to_f32();
    }
    z = X87::from_f64_exact(get_distance_from_centre_of_mass_to_base_of_model(veh.into()))
        .fadd_m(z)
        .to_f32();
    let m = veh.matrix().get();
    if m.is_null() {
        veh.placement().posn().y().write(py);
        veh.placement().posn().x().write(px);
        veh.placement().posn().z().write(z);
    } else {
        wr::<f32>(m.into(), 0x30, px);
        veh.matrix().get().pos().y().write(py);
        veh.matrix().get().pos().z().write(z);
    }
    if !boat && mission_cleanup == 0 {
        match veh.kind().read().into_raw() as u32 {
            0 => automobile_place_on_road_properly(veh.into()),
            9 => bike_place_on_road_properly(veh.into()),
            _ => {}
        }
    }
    if !boat && (veh.kind().read().into_raw() as u32) == 6 {
        wr::<u8>(veh.into(), 0x5B9, rd::<u8>(veh.into(), 0x5B9) | 1);
    }
    let mut pos = [px, py, z];
    clear_space_for_mission_entity(GPtr::<f32>::cast::<u8>(GPtr::from_raw(pos.as_mut_ptr())), veh.into());
    veh.info().status().set(4);
    if boat {
        wr::<u8>(veh.into(), 0x428, (rd::<u8>(veh.into(), 0x428) & 0xEF) | 8);
        join_car_with_road_system(veh.into());
        veh.auto_pilot().car_mission().write(0);
        veh.auto_pilot().temp_action().write(0);
        veh.auto_pilot().speed().write(20.0);
        veh.auto_pilot().cruise_speed().write(0x14);
        if mission_cleanup != 0 {
            Entity::from(veh).flags().write(EntityFlags::from_bits_retain(Entity::from(veh).flags().read().bits() | 0x40000));
        }
        veh.auto_pilot().movement_flags().write(AutoPilotMovementFlags::from_bits_retain(veh.auto_pilot().movement_flags().read().bits() | 1));
        world_add(veh.into());
        if mission_cleanup != 0 {
            mission_cleanup_add_entity_to_list(g(0xA90850), vehicle_handle(veh.into()), 1);
        }
        return veh.into();
    }
    veh.vehicle_flags().byte_insert(VehicleFlags::IS_LOCKED);
    join_car_with_road_system(veh.into());
    veh.auto_pilot().car_mission().write(0);
    veh.auto_pilot().temp_action().write(0);
    veh.auto_pilot().car_driving_style().write(0);
    veh.auto_pilot().speed().write(13.0);
    veh.auto_pilot().cruise_speed().write(0xD);
    veh.auto_pilot().current_lane().write(0);
    veh.auto_pilot().next_lane().write(0);
    veh.vehicle_flags().byte_remove(VehicleFlags::ENGINE_ON);
    veh.vehicle_flags().byte_insert(VehicleFlags::HAS_BEEN_OWNED_BY_PLAYER);
    if mission_cleanup != 0 {
        Entity::from(veh).flags().write(EntityFlags::from_bits_retain(Entity::from(veh).flags().read().bits() | 0x40000));
    }
    world_add(veh.into());
    if mission_cleanup != 0 {
        mission_cleanup_add_entity_to_list(g(0xA90850), vehicle_handle(veh.into()), 1);
    }
    if !matches!( veh.sub_kind().read().into_raw() as u32, 3 | 4 | 6) {
        veh.auto_pilot().movement_flags().write(AutoPilotMovementFlags::from_bits_retain(veh.auto_pilot().movement_flags().read().bits() | 1));
    }
    veh.into()
}

use crate::bindings::join_car_with_road_according_to_mission;

use sa_core::view::Value;
use sa_core::view::View;
use sa_core::views::{Entity, EntityFlags};
use crate::views::{CarPathLink, PathNode, ZoneInfo};

use sa_world::views::{AutoPilotMovementFlags, Vehicle, VehicleFlags, VehicleFlags2};
use sa_stream::views::ColModel;
orig! {
    /// `CEntity` vtable slot 0x10 with one argument (0)
    fn entity_vslot_10(e: GPtr<u8>, a: u32) = thiscall vslot 0x10 => unported;
    /// `CStuckCarCheck::ClearStuckFlagForCar(int32 handle)` (0x463C40, `ret 4`)
    fn stuck_car_check_clear_stuck_flag_for_car(this: GPtr<u8>, handle: i32) = thiscall 0x463C40 => unported;
    /// `CEntity` vtable slot 0x38 `Teleport(CVector, bool)` (`ret 0x10`)
    fn entity_teleport(e: GPtr<u8>, x: f32, y: f32, z: f32, reset_rot: u32) = thiscall vslot 0x38 => unported;
}

/// `CCarCtrl::SetCoordsOfScriptCar(CVehicle* veh, float x, float y, float z, bool resetRotation, bool
/// addBaseDistance)` (0x4342A0): z <= -100 (`test ah, 0x41; jp`) takes `FindGroundZForCoord(x, y)`; with
/// `addBaseDistance` z += `GetDistanceFromCentreOfMassToBaseOfModel()`; vtable slot 0x10 (0);
/// `CStuckCarCheck::ClearStuckFlagForCar(handle)`; `Teleport((x, y, z), resetRotation)` (vtable 0x38); trains
/// (+0x590 == 5) then only `ClearSpaceForMissionEntity`; others are placed on the road (automobiles 0 / 11,
/// bikes 9), `ClearSpaceForMissionEntity`, `JoinCarWithRoadAccordingToMission`; temp action (+0x3BB) = 0.
#[hook(addr = 0x4342A0, conv = cdecl, name = "CCarCtrl::SetCoordsOfScriptCar", expect = "D9 44 24 10 83 EC 0C")]
pub fn set_coords_of_script_car(veh: Vehicle, px: f32, py: f32, pz: f32, reset_rotation: u32, add_base: u8) {
    let handle = vehicle_handle(veh.into());
    let mut z = pz;
    if !x(z).fcom(x(-100.0)).test_parity(0x41) {
        z = X87::from_f64_exact(find_ground_z_for_coord(px, py)).to_f32();
    }
    if add_base != 0 {
        z = X87::from_f64_exact(get_distance_from_centre_of_mass_to_base_of_model(veh.into()))
            .fadd_m(z)
            .to_f32();
    }
    entity_vslot_10(veh.into(), 0);
    stuck_car_check_clear_stuck_flag_for_car(g(0xA90AB0), handle);
    let train = (veh.kind().read().into_raw() as u32) == 5;
    entity_teleport(veh.into(), px, py, z, reset_rotation);
    let mut pos = [px, py, z];
    if train {
        clear_space_for_mission_entity(GPtr::<f32>::cast::<u8>(GPtr::from_raw(pos.as_mut_ptr())), veh.into());
    } else {
        match veh.kind().read().into_raw() as u32 {
            0 | 11 => automobile_place_on_road_properly(veh.into()),
            9 => bike_place_on_road_properly(veh.into()),
            _ => {}
        }
        clear_space_for_mission_entity(GPtr::<f32>::cast::<u8>(GPtr::from_raw(pos.as_mut_ptr())), veh.into());
        join_car_with_road_according_to_mission(veh.into());
    }
    veh.auto_pilot().temp_action().write(0);
}

orig! {
    /// `CCarAI::AddAmbulanceOccupants(CVehicle*)` (0x41C4A0)
    fn add_ambulance_occupants(v: GPtr<u8>) = cdecl 0x41C4A0 => crate::emergency_occupants::add_ambulance_occupants;
    /// `CCarAI::AddFiretruckOccupants(CVehicle*)` (0x41C600)
    fn add_firetruck_occupants(v: GPtr<u8>) = cdecl 0x41C600 => crate::emergency_occupants::add_firetruck_occupants;
}

/// `CCarCtrl::GenerateOneEmergencyServicesCar(uint32 model, CVector target)` (0x42B7D0, entry `push -1; jmp
/// 0x4018AB`, whose stub pushes the SEH handler computed from an obfuscated pair and jumps back to 0x42B7D7; spec
/// CCarCtrl.p2.md, checked against the bytes): up to five `GenerateCarCreationCoors2(player centre, 0.707, 0.707,
/// -1.0, true, 160, 160, ..., false, false)` attempts whose first node is not a water node and whose point has
/// no vehicle / ped within 10.0 (a hit on the fifth attempt is discarded, original quirk); `new CAutomobile(model,
/// 1, true)` (null not checked); position; orientation facing `target` (2D, `1/len` stored f32; a zero length
/// gives (1, dy)); z interpolated between the node heights by `frac`, then the ground of two vertical lines
/// (deleted when none); base distance added, speed cleared, `PlaceOnRoadProperly`, `CWorld::Add`; fire trucks
/// (407) / ambulances (416) set their on-duty flag, count and occupants, police models (427, 523, 596..599) get
/// police occupants, and those three kinds set +0x42D bit 7.
// Unhookable: protection code reads its entry bytes as data (`mov ecx, [0x42B7D3]` at 0x403794; sa-hook
// every_hook_installs_on_the_exe / keycells / patch_refs). Registered for phase B only (`#[native]`, FRONTIER-2:
// the police path's blocker natively).
#[sa_core::native(addr = 0x42B7D0, conv = cdecl, name = "CCarCtrl::GenerateOneEmergencyServicesCar")]
pub fn generate_one_emergency_services_car_port(model: u32, tx: f32, ty: f32, _tz: f32) -> GPtr<u8> {
    // (the original also stores `target.z - coors.z` at [E+0x40]; nothing reads it)
    let c = find_player_centre_of_world(i32::from(sa_world::world::cworld::PLAYER_IN_FOCUS.get())).cast::<f32>();
    let cen = [c.read(), c.wrapping_index(1).read(), c.wrapping_index(2).read()];
    let mut coors = [0f32; 3];
    let mut n1 = [0x0000_FFFFu32; 1];
    let mut n2 = [0x0000_FFFFu32; 1];
    let mut frac = [0f32; 1];
    let cp = GPtr::<f32>::from_raw(coors.as_mut_ptr());
    let k = f32::from_bits(0x3F34_FDF4);
    let mut i: i16 = 0;
    loop {
        if i >= 5 {
            return GPtr::NULL;
        }
        let mut found = false;
        if generate_car_creation_coors2_call(
            cen[0],
            cen[1],
            cen[2],
            k,
            k,
            -1.0,
            1,
            160.0,
            160.0,
            cp,
            GPtr::from_raw(n1.as_mut_ptr()),
            GPtr::from_raw(n2.as_mut_ptr()),
            GPtr::from_raw(frac.as_mut_ptr()),
            0,
            0,
        ) != 0
            && rd::<u8>(node_of(n1[0]), 0x18) & 0x80 == 0
        {
            let mut cnt = [0i16; 2];
            find_objects_kinda_colliding(cp, 10.0, 1, GPtr::from_raw(cnt.as_mut_ptr()), 2, GPtr::NULL, 0, 1, 1, 0, 0);
            found = cnt[0] == 0;
        }
        i += 1;
        if found {
            break;
        }
    }
    if i >= 5 {
        return GPtr::NULL;
    }
    let m = vehicle_new(0x988);
    let veh = Vehicle::from(if m.is_null() {
        m
    } else {
        automobile_ctor(m, (model as i32) as u32, 1, 1)
    });
    let mt = veh.matrix().get();
    if mt.is_null() {
        veh.placement().posn().y().write(coors[1]);
        veh.placement().posn().x().write(coors[0]);
        veh.placement().posn().z().write(coors[2]);
    } else {
        wr::<f32>(mt.into(), 0x30, coors[0]);
        veh.matrix().get().pos().y().write(coors[1]);
        veh.matrix().get().pos().z().write(coors[2]);
    }
    let dx = x(tx).fsub_m(coors[0]).to_f32();
    let dy = x(ty).fsub_m(coors[1]).to_f32();
    let len = x(dy).fmul_m(dy).fadd(x(dx).fmul_m(dx)).fsqrt();
    let (fx, fy) = if !len.fcom(x(0.0)).test_parity(0x44) {
        (x(1.0), x(dy))
    } else {
        let inv = x(1.0).fdiv(len).to_f32();
        (x(inv).fmul_m(dx), x(inv).fmul_m(dy))
    };
    let mat = |o: isize, v: f32| veh.matrix().get().ptr().byte_add(o).cast::<f32>().write(v);
    mat(0x10, fx.to_f32());
    mat(0x14, fy.to_f32());
    mat(0x18, 0.0);
    mat(0, fy.to_f32());
    mat(4, fx.fchs().to_f32());
    mat(8, 0.0);
    mat(0x20, 0.0);
    mat(0x24, 0.0);
    mat(0x28, 1.0);
    let z1 = xi(i32::from(rd::<i16>(node_of(n1[0]), 0xC))).fmul_m(0.125);
    let z2 = xi(i32::from(rd::<i16>(node_of(n2[0]), 0xC))).fmul_m(0.125);
    coors[2] = x(1.0).fsub_m(frac[0]).fmul(z1).fadd(z2.fmul_m(frac[0])).to_f32();
    let mut gz = f32::from_bits(0x4E6E_6B28);
    let mut cpt = [0u32; 12];
    let mut ent = [0u32; 1];
    let cpp = GPtr::<u8>::from_raw(cpt.as_mut_ptr().cast());
    let entp = GPtr::from_raw(ent.as_mut_ptr());
    let cp = GPtr::<f32>::from_raw(coors.as_mut_ptr());
    if process_vertical_line_g(cp.cast::<u8>(), 1000.0, cpp, entp.cast::<u8>(), 1, 0, 0, 0, 1, 0, GPtr::NULL) != 0 {
        gz = rd::<f32>(cpp, 8);
    }
    if process_vertical_line_g(cp.cast::<u8>(), -1000.0, cpp, entp.cast::<u8>(), 1, 0, 0, 0, 1, 0, GPtr::NULL) != 0 {
        let cz = cp.wrapping_index(2).read();
        let a = abs_fchs(x(rd::<f32>(cpp, 8)).fsub_m(cz));
        let b = abs_fchs(x(gz).fsub_m(cz));
        if !jp5(a, b) {
            gz = rd::<f32>(cpp, 8);
        }
    }
    if !x(gz).fcom(x(f32::from_bits(0x4E6E_6B28))).test_parity(0x44) {
        entity_vdelete(veh.into(), 1);
        return GPtr::NULL;
    }
    let z = X87::from_f64_exact(get_distance_from_centre_of_mass_to_base_of_model(veh.into()))
        .fadd_m(gz)
        .to_f32();
    let (px, py) = (cp.read(), cp.wrapping_index(1).read());
    cp.wrapping_index(2).write(z);
    let mt = veh.matrix().get();
    if mt.is_null() {
        veh.placement().posn().y().write(py);
        veh.placement().posn().x().write(px);
        veh.placement().posn().z().write(z);
    } else {
        wr::<f32>(mt.into(), 0x30, px);
        veh.matrix().get().pos().y().write(py);
        veh.matrix().get().pos().z().write(z);
    }
    veh.move_speed().x().write(0.0);
    veh.move_speed().y().write(0.0);
    veh.move_speed().z().write(0.0);
    automobile_place_on_road_properly(veh.into());
    world_add(veh.into());
    match model {
        407 => {
            veh.vehicle_flags().byte_insert(VehicleFlags::IS_FIRE_TRUCK_ON_DUTY);
            let n = crate::carctrl::num_fire_trucks_on_duty();
            n.write(n.read().wrapping_add(1));
            add_firetruck_occupants(veh.into());
        }
        416 => {
            veh.vehicle_flags().byte_insert(VehicleFlags::IS_AMBULANCE_ON_DUTY);
            let n = crate::carctrl::num_ambulances_on_duty();
            n.write(n.read().wrapping_add(1));
            add_ambulance_occupants(veh.into());
        }
        427 | 523 | 596..=599 => add_police_car_occupants(veh.into(), 0),
        _ => return veh.into(),
    }
    veh.vehicle_flags2().byte_insert(VehicleFlags2::SIREN_OR_ALARM);
    veh.into()
}

pub const HOOKS: &[HookReg] = &[
    HOOK_GET_NEW_VEHICLE_DEPENDING_ON_CAR_MODEL,
    HOOK_CHOOSE_MODEL,
    HOOK_GENERATE_CAR_CREATION_COORS2,
    HOOK_POSSIBLY_REMOVE_VEHICLE,
    HOOK_GENERATE_ONE_RANDOM_CAR,
    HOOK_SCRIPT_GENERATE_ONE_EMERGENCY_SERVICES_CAR,
    HOOK_CREATE_CAR_FOR_SCRIPT,
    HOOK_SET_COORDS_OF_SCRIPT_CAR,
];

/// Every `#[native]` of this module.
pub const NATIVES: &[sa_core::abi::NativeReg] = &[NATIVE_GENERATE_ONE_EMERGENCY_SERVICES_CAR_PORT];

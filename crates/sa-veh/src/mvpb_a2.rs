//! Vehicle functions on the MVP call path. Ported from
//! the 1.0 US bytes; gta-reversed and docs/re/specs/VEH as reading aids. Where they differ, the bytes
//! win.

use crate::rdata::NINETY_SIX;
use sa_core::rdata::{FOUR, HALF, ONE, ONE_HUNDRED_FIFTY, ONE_HUNDRED_TWENTY_EIGHT, ONE_OVER_150, ONE_AND_A_QUARTER, PI, THREE, TWO, ONE_FIFTH};
use sa_core::view::View;
use crate::views::{Automobile, Train};
use sa_world::views::Vehicle;
use sa_core::view::Value;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::{hook, orig};

use crate::common::{f32_of, g, rd, wr, x};
use sa_math::x87::X87;

use sa_world::bindings::dm_get_panel_status;
use crate::bindings::vehicle_render;
use sa_world::bindings::matrix_dtor;
use sa_core::bindings::matrix_mul_vec;
use sa_core::bindings::matrix_rotate_y;
use sa_core::bindings::matrix_set_rotate_x;
use sa_core::bindings::matrix_update_rw;
use sa_world::bindings::player_set_wanted_level_no_drop;
use sa_core::bindings::matrix_attach;
use sa_world::bindings::register_corona;
use sa_core::bindings::vector_normalise_and_mag as normalise_and_mag;
use sa_core::views::Matrix;
orig! {
    fn store_car_light_shadow(v: GPtr<u8>, id: u32, tex: GPtr<u8>, pos: GPtr<u8>, fx: f32, fy: f32, sx: f32, sy: f32, r: u32, gg: u32, b: u32, angle: f32) = cdecl 0x70C500 => unported;
}

#[hook(addr = 0x6D0530, conv = thiscall, name = "cTransmission::CalculateGearForSimpleCar", this = "cTransmission", expect = "8B 44 24 04 D9 44 24 04",
       route = "L2", hazards = "none")]
pub fn calculate_gear_for_simple_car(this: Transmission, speed: f32, gear: GPtr<u8>) {
    this.velocity().write(speed);
    let g = u32::from(gear.read());
    let e = this.ptr().byte_add((g * 0xC) as isize);
    if !x(speed).fcom(x(rd::<f32>(e, 4))).test_any(0x41) {
        let n = u32::from(this.number_of_gears().read());
        gear.write(if n as i32 >= (g + 1) as i32 { (g + 1) as u8 } else { n as u8 });
    } else if !x(speed).fcom(x(rd::<f32>(e, 8))).test_parity(0x05) {
        let c = g as i32 - 1;
        gear.write(if c < 0 { 0 } else { c as u8 });
    }
}

#[hook]
impl Train {
    /// `expect` takes the following `nop` too so the 5-byte `jmp` is not mistaken for a `.HOODLUM`
    /// stub.
    #[hook(addr = 0x6F55C0, conv = thiscall, name = "CTrain::Render", this = "CTrain", expect = "E9 9B B8 FD FF 90",
           route = "L2", hazards = "none")]
    pub fn render(self) {
        vehicle_render(self.into());
    }
}

use sa_world::world::common::entity_pos;
use crate::views::Transmission;
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_stream::modelinfo::atomic::LOD_DIST_MULTIPLIER;
use sa_world::world::cworld::PLAYER_IN_FOCUS;
use sa_world::views::VehicleFlags;

/// With `P` = the vehicle struct's first dummy (model info +0x5C, +0/+4/+8), `n` = the matrix
/// forward xy normalised (`inv = 1/sqrt(fy² + fx²)`, or the zero sum itself; nx stored as f32 into
/// the argument slot, ny kept on the x87 stack), `p4 = P.x * 4`, `w = p4 + p4` (f32), `o = (p4 +
/// p4) + 1 + P.y` (x87): the light position is the entity position + `(nx * o, o * ny, +2)` and
/// `CShadows::StoreCarLightShadow(this, this + 0x16, [0xC403F8], &pos, w * nx, w * ny, p4 * ny,
/// -(nx * p4), 45, 45, 45, 7.0)`.
#[hook(addr = 0x6E1600, conv = thiscall, name = "CVehicle::DoHeadLightReflectionTwin", this = "CVehicle", expect = "83 EC 1C 0F BF 41 22",
       route = "L2", hazards = "x87-transcendental",
       note = "the original stores nx into its own matrix argument slot (entry esp+4); the port does not")]
pub fn do_head_light_reflection_twin(this: Vehicle, mat: GPtr<u8>) {
    let matrix = Matrix::from(mat);
    let vs = rd::<GPtr<u8>>(crate::common::model_info((this.model_index().read() as i16) as i32), 0x5C);
    let (px, py) = (rd::<f32>(vs, 0), rd::<f32>(vs, 4));
    let src = entity_pos(this.into());
    let mut pos = [rd::<f32>(src, 0), rd::<f32>(src, 4), rd::<f32>(src, 8)];
    let fy = x(matrix.forward().y().read());
    let fxm = matrix.forward().x().read();
    let s = fy.fmul(fy).fadd(x(fxm).fmul_m(fxm));
    let inv = if !s.fcom(x(0.0)).test_parity(0x44) { s } else { s.fsqrt().fdivr_m(ONE.get()) };
    let nx = f32_of(x(fxm).fmul(inv));
    let ny = inv.fmul(fy);
    let p4 = x(px).fmul_m(FOUR.get());
    let two = p4.fadd(p4);
    let w = f32_of(two);
    let o = two.fadd_m(ONE.get()).fadd_m(py);
    pos[0] = f32_of(x(nx).fmul(o).fadd_m(pos[0]));
    pos[1] = f32_of(o.fmul(ny).fadd_m(pos[1]));
    pos[2] = f32_of(x(pos[2]).fadd_m(TWO.get()));
    let side_y = f32_of(x(nx).fmul(p4).fchs());
    let side_x = f32_of(p4.fmul(ny));
    let front_y = f32_of(x(w).fmul(ny));
    let front_x = f32_of(x(w).fmul_m(nx));
    let tex = g::<GPtr<u8>>(0xC403F8).read();
    store_car_light_shadow(
        this.into(),
        this.ptr().addr() as u32 + 0x16,
        tex,
        GPtr::from_raw(pos.as_mut_ptr()).cast(),
        front_x,
        front_y,
        side_x,
        side_y,
        0x2D,
        0x2D,
        0x2D,
        7.0,
    );
}

/// Of a matrix row as the original computes it (the zero sum itself when it is 0).
fn inv_len_xy(xm: f32, y: X87) -> X87 {
    let s = y.fmul(y).fadd(x(xm).fmul_m(xm));
    if !s.fcom(x(0.0)).test_parity(0x44) { s } else { s.fsqrt().fdivr_m(ONE.get()) }
}

/// With `P` = the vehicle struct's first dummy (model info +0x5C), `P.x` negated (f32) for the left
/// light; `f` = the matrix forward xy and `r` = its right xy, each normalised as in the twin
/// version and stored as f32; `a = |P.x| * 4` (x87), or 1.25 for bikes (+0x594 == 9) and model
/// 0x1D7; `b = a + a`, `o = 1 + b + P.y`: the light position is the entity position + `(f.x * o +
/// r.x * P.x, f.y * o + r.y * P.x, +2)` (each sum stored as f32 in the original's order) and
/// `CShadows::StoreCarLightShadow(this, this + 0x16, [0xC403FC], &pos, b * f.x, f.y * b, a * f.y,
/// -(a * f.x), 45, 45, 45, 7.0)`.
#[hook(addr = 0x6E1440, conv = thiscall, name = "CVehicle::DoHeadLightReflectionSingle", this = "CVehicle", expect = "83 EC 20 56 66 8B 71 22",
       route = "L2", hazards = "x87-transcendental", recs = "driving",
       note = "the original stores f.x / r.x into its own argument slots (entry esp+8 / esp+4); the port does not")]
pub fn do_head_light_reflection_single(this: Vehicle, mat: GPtr<u8>, right: u8) {
    let matrix = Matrix::from(mat);
    let model = this.model_index().read() as i16;
    let vs = rd::<GPtr<u8>>(crate::common::model_info(model as i32), 0x5C);
    let mut px = rd::<f32>(vs, 0);
    let py = rd::<f32>(vs, 4);
    if right == 0 {
        px = f32_of(x(px).fchs());
    }
    let src = entity_pos(this.into());
    let mut pos = [rd::<f32>(src, 0), rd::<f32>(src, 4), rd::<f32>(src, 8)];
    let fxm = matrix.forward().x().read();
    let fy = x(matrix.forward().y().read());
    let inv = inv_len_xy(fxm, fy);
    let fnx = f32_of(x(fxm).fmul(inv));
    let fny = f32_of(inv.fmul(fy));
    let rxm = matrix.right().x().read();
    let ry = x(matrix.right().y().read());
    let inv2 = inv_len_xy(rxm, ry);
    let rnx = f32_of(x(rxm).fmul(inv2));
    let rny = f32_of(ry.fmul(inv2));
    let mut a = x(px).fabs().fmul_m(FOUR.get());
    if (this.sub_kind().read().into_raw() as u32) == 9 || model == 0x1D7 {
        a = x(ONE_AND_A_QUARTER.get());
    }
    let b = a.fadd(a);
    let o = x(ONE.get()).fadd(b).fadd_m(py);
    let x_front = x(fnx).fmul(o).fadd_m(pos[0]);
    pos[1] = f32_of(o.fmul_m(fny).fadd_m(pos[1]));
    pos[2] = f32_of(x(pos[2]).fadd_m(TWO.get()));
    pos[0] = f32_of(x(rnx).fmul_m(px).fadd(x_front));
    pos[1] = f32_of(x(rny).fmul_m(px).fadd_m(pos[1]));
    let side_y = f32_of(a.fmul_m(fnx).fchs());
    let side_x = f32_of(a.fmul_m(fny));
    let front_y = f32_of(x(fny).fmul(b));
    let front_x = f32_of(b.fmul_m(fnx));
    let tex = g::<GPtr<u8>>(0xC403FC).read();
    store_car_light_shadow(
        this.into(),
        this.ptr().addr() as u32 + 0x16,
        tex,
        GPtr::from_raw(pos.as_mut_ptr()).cast(),
        front_x,
        front_y,
        side_x,
        side_y,
        0x2D,
        0x2D,
        0x2D,
        7.0,
    );
}

#[hook]
impl Automobile {
    /// When the player's vehicle (`FindPlayerVehicle(-1, false)`, called again for every access) is
    /// an automobile (+0x590 == 0) with a running alarm (+0x45C not 0/0xFFFF) and not wrecked
    /// (+0x36 & 0xF8 != 0x28), and its squared distance to this car (`(dz² + dx²) + dy²`, x87) is
    /// below 400: `Players[PlayerInFocus].m_pPed->SetWantedLevelNoDrop(1)`.
    #[hook(addr = 0x6ADFF0, conv = thiscall, name = "CAutomobile::ScanForCrimes", this = "CAutomobile", expect = "56 6A 00 6A FF 8B F1",
           route = "L2", hazards = "none")]
    pub fn scan_for_crimes(self) {
        let fpv = || sa_world::world::common::find_player_vehicle(-1, 0);
        if fpv().is_null() || rd::<u32>(fpv(), 0x590) != 0 {
            return;
        }
        let pv = fpv();
        let alarm = rd::<u16>(pv, 0x45C);
        if alarm == 0 || alarm == 0xFFFF || rd::<u8>(pv, 0x36) & 0xF8 == 0x28 {
            return;
        }
        let a = entity_pos(self.into());
        let b = entity_pos(fpv());
        let dx = x(rd::<f32>(b, 0)).fsub_m(rd::<f32>(a, 0));
        let dy = x(rd::<f32>(b, 4)).fsub_m(rd::<f32>(a, 4));
        let dz = x(rd::<f32>(b, 8)).fsub_m(rd::<f32>(a, 8));
        let d = dz.fmul(dz).fadd(dx.fmul(dx)).fadd(dy.fmul(dy));
        if d.fcom(x(400.0)).test_parity(0x05) {
            return;
        }
        let idx = usize::from(PLAYER_IN_FOCUS.get());
        let ped = g::<GPtr<u8>>(0xB7CD98 + idx * 0x190).read();
        player_set_wanted_level_no_drop(ped, 1);
    }
}

/// With a frame, a stack `CMatrix` attached to its modelling matrix (+0x10, not owned); saved = its
/// position; `rx = -fpatan(((L + R) * 0.5) - wz, pos.y - wy)` (+ PI 0x858CB8 when isFront, after
/// the f32 store), `ry = fpatan(L - R, |wx| + |wx|)`, both stored as f32 into the original's L/R
/// argument slots; `SetRotateX(rx)`, `RotateY(ry)`, position += saved, `UpdateRW`, destructor.
#[hook(addr = 0x6DBBB0, conv = thiscall, name = "CVehicle::SetTransmissionRotation", this = "CVehicle", expect = "64 A1 00 00 00 00 6A FF",
       route = "L2", hazards = "x87-transcendental",
       note = "the original keeps rx/ry in its own angle argument slots (entry esp+8/+0xC); the port uses locals")]
#[allow(clippy::too_many_arguments)]
pub fn set_transmission_rotation(_this: Vehicle, frame: GPtr<u8>, l: f32, r: f32, wx: f32, wy: f32, wz: f32, front: u8) {
    if frame.is_null() {
        return;
    }
    let mut mat = [0u32; 18];
    let m = GPtr::from_raw(mat.as_mut_ptr()).cast::<u8>();
    matrix_attach(m, frame.byte_add(0x10), 0);
    let h = x(l).fadd_m(r).fmul_m(HALF.get());
    let saved = [rd::<f32>(m, 0x30), rd::<f32>(m, 0x34), rd::<f32>(m, 0x38)];
    let dlr = x(l).fsub_m(r);
    let dy = x(rd::<f32>(m, 0x34)).fsub_m(wy);
    let mut rx = f32_of(h.fsub_m(wz).fpatan(dy).fchs());
    let ry = f32_of(dlr.fpatan(x(wx).fabs().fadd(x(wx).fabs())));
    if front != 0 {
        rx = f32_of(x(rx).fadd_m(PI.get()));
    }
    matrix_set_rotate_x(m, rx);
    matrix_rotate_y(m, ry);
    for (k, s) in saved.iter().enumerate() {
        let off = 0x30 + 4 * k as isize;
        wr::<f32>(m, off, f32_of(x(rd::<f32>(m, off)).fadd_m(*s)));
    }
    matrix_update_rw(m);
    matrix_dtor(m);
}

/// `Q = P` with `Q.x = P.x - (P.x + P.x)` on the left side; `W = m * Q` (into P's local); `D = cam
/// - W` normalised (`mag` kept); `dot = (-fz * Dz + -fy * Dy) + -fx * Dx` with the matrix forward.
/// `a = dot * 0.5 + 0.2` (x87), `size = (1 - mag * 0.006666) * [0x8D3688] * dot`; trailers (+0x594
/// == 6, model not 0x1C1): `a *= 3` capped at 1, size * 4. `dot = sqrt(dot)`. Red = `ftol(a * 128)`
/// when braking (+0x4A0 > 0, +0x428 bit 5 clear, a driver), else `ftol(a * 96)` when lightOn, else
/// nothing is registered but the corona call still happens with red 0.
/// `CCoronas::RegisterCorona(this + isRight + 2 * id + 8, this, red, 0, 0, 0x80, &Q, size,
/// [0xB6F118] * 150, 1, 0, true, false, 0, dot, false, 0.5, 0, 15, false, false)`; returns whether
/// a red value was computed.
#[hook(addr = 0x6E1780, conv = thiscall, name = "CVehicle::DoTailLightEffect", this = "CVehicle", expect = "83 EC 28 56 8B F1",
       route = "L2", hazards = "x87-transcendental",
       note = "the original keeps mag/dot/size in its own argument slots (entry esp+4/+8/+0xC); the port uses locals")]
#[allow(clippy::too_many_arguments)]
pub fn do_tail_light_effect(this: Vehicle, id: i32, mat: GPtr<u8>, right: u8, forced_off: u8, _flags: u32, light_on: u8) -> u8 {
    let matrix = Matrix::from(mat);
    let mi = this.model_index().read();
    if (mi == 0x1B7 || mi == 0x1DB) && dm_get_panel_status(this.ptr().byte_add(0x5A0), 6) != 0 {
        return 0;
    }
    let vs = rd::<GPtr<u8>>(crate::common::model_info((this.model_index().read() as i16) as i32), 0x5C);
    let pp = vs.byte_add(0xC + id as isize * 0x18);
    let mut p = [rd::<f32>(pp, 0), rd::<f32>(pp, 4), rd::<f32>(pp, 8)];
    let ne = |v: f32| x(v).fcom(x(0.0)).test_parity(0x44);
    if id == 1 && !ne(p[0]) && !ne(p[1]) && !ne(p[2]) {
        return 0;
    }
    let mut q = p;
    if right == 0 {
        q[0] = f32_of(x(p[0]).fadd(x(p[0])).fsubr_m(p[0]));
    }
    let cam = sa_world::world::common::cam_pos();
    let pptr = GPtr::from_raw(p.as_mut_ptr()).cast::<u8>();
    let qptr = GPtr::from_raw(q.as_mut_ptr()).cast::<u8>();
    let w = matrix_mul_vec(pptr.cast::<u8>(), mat, qptr);
    let dz = f32_of(x(cam.wrapping_index(2).read()).fsub_m(rd::<f32>(w, 8)));
    let dy = f32_of(x(cam.wrapping_index(1).read()).fsub_m(rd::<f32>(w, 4)));
    let dx = f32_of(x(cam.read()).fsub_m(rd::<f32>(w, 0)));
    let mut d = [dx, dy, dz];
    let mag = normalise_and_mag(GPtr::from_raw(d.as_mut_ptr()).cast()).to_f32();
    let fx = x(matrix.forward().x().read()).fchs();
    let fy = x(matrix.forward().y().read()).fchs();
    let fz = x(matrix.forward().z().read()).fchs();
    let dot = f32_of(fz.fmul_m(d[2]).fadd(fy.fmul_m(d[1])).fadd(fx.fmul_m(d[0])));
    if forced_off != 0 {
        return 0;
    }
    if x(dot).fcom(x(0.0)).test_any(0x41) {
        return 0;
    }
    let active = usize::from(CAMERA_ACTIVE_CAM.get());
    if g::<u16>(0xB6F1A8 + active * 0x238).read() == 0x10 && sa_world::world::common::find_player_vehicle(-1, 0) == this.ptr() {
        return 0;
    }
    let mut a = x(dot).fmul_m(HALF.get()).fadd_m(ONE_FIFTH.get());
    let mut size = f32_of(
        x(mag)
            .fmul_m(ONE_OVER_150.get())
            .fsubr_m(ONE.get())
            .fmul_m(REAR_SIZE_ROT_MULT.get())
            .fmul_m(dot),
    );
    if (this.sub_kind().read().into_raw() as u32) == 6 && this.model_index().read() != 0x1C1 {
        a = a.fmul_m(THREE.get());
        if !x(ONE.get()).fcom(a).test_parity(0x05) {
            a = x(ONE.get());
        }
        size = f32_of(x(size).fmul_m(FOUR.get()));
    }
    let sdot = f32_of(x(dot).fsqrt());
    let mut red: u32 = 0;
    let mut done = false;
    if !x(this.brake_pedal().read()).fcom(x(0.0)).test_any(0x41)
        && !this.vehicle_flags().byte_intersects(VehicleFlags::IS_HANDBRAKE_ON)
        && !GPtr::<u8>::from(this.driver().read()).is_null()
    {
        red = crate::common::ftol32(a.fmul_m(ONE_HUNDRED_TWENTY_EIGHT.get())) as u32;
        done = true;
    } else if light_on != 0 {
        red = crate::common::ftol32(a.fmul_m(NINETY_SIX.get())) as u32;
        done = true;
    }
    let far = f32_of(x(LOD_DIST_MULTIPLIER.get()).fmul_m(ONE_HUNDRED_FIFTY.get()));
    let cid = (this.ptr().addr() as u32).wrapping_add(u32::from(right)).wrapping_add((id as u32).wrapping_mul(2)).wrapping_add(8);
    register_corona(cid, GPtr::from_addr((this.ptr().addr() as u32) as usize), red, 0, 0, 0x80, qptr, size.to_bits(), far.to_bits(), 1, 0, 1, 0, 0, sdot.to_bits(), 0, 0.5f32.to_bits(), 0, 15.0f32.to_bits(), 0, 0);
    u8::from(done)
}

pub const HOOKS: &[HookReg] = &[
    HOOK_DO_TAIL_LIGHT_EFFECT,
    HOOK_CALCULATE_GEAR_FOR_SIMPLE_CAR,
    HOOK_TRAIN_RENDER,
    HOOK_DO_HEAD_LIGHT_REFLECTION_TWIN,
    HOOK_DO_HEAD_LIGHT_REFLECTION_SINGLE,
    HOOK_AUTOMOBILE_SCAN_FOR_CRIMES,
    HOOK_SET_TRANSMISSION_ROTATION,
];

sa_core::globals! {
    list GLOBALS;
    /// `REAR_SIZE_ROT_MULT`
    pub(crate) static REAR_SIZE_ROT_MULT @ 0x8D3688: f32 = 0.2;
}

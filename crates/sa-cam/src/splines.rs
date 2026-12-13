//! PORT-CAM-2: the cut-scene camera path splines (`CCamPathSplines`): the two evaluators 0x5B2090
//! (vector) / 0x5B2330 (scalar), `CCamera::LoadPathSplines` and `CCam::Process_FlyBy`. Ported from the
//! 1.0 US bytes; `docs/re/specs/CAM/_unattributed-B.md`, `CCamera.md` and `CCam.md` as reading aids
//! (gta-reversed does not reverse any of them).
//!
//! Spline buffers (`TheCamera` +0x960.. 0xB6F988, four pointers, filled by `LoadPathSplines`): float 0 is
//! the point count `n`; scalar splines (0: FOV, 1: roll) use 4 floats per point, vector splines (2:
//! position, 3: look-at) 10 floats per point (`time, p.xyz, ?.xyz, ?.xyz` around the index the callers
//! keep in the statics below). Times are in seconds, compared in milliseconds (`* 1000.0f`).

use sa_core::mem::Global;
use sa_core::abi::HookReg;
use sa_core::mem::GPtr;
use sa_core::timer::TIME_STEP_NON_CLIPPED;
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{Fpu, ftol32, g, jp, rd, wr, x};

sa_core::globals! {
    list GLOBALS;
    /// `Process_FlyBy`'s FOV static (scalar spline 0 output; copied to the cam's FOV +0xB4)
    pub static FLYBY_FOV @ 0xBC4074: f32 = 0.0;
    /// a second copy of the first FOV key, written once by the first `Process_FlyBy` frame, never read there
    pub static FLYBY_FOV2 @ 0xBC4078: f32 = 0.0;
    /// `Process_FlyBy`'s look-at spline (3) index
    pub static FLYBY_IDX_LOOK @ 0xBC407C: i32 = 0;
    /// its position spline (2) index
    pub static FLYBY_IDX_POS @ 0xBC4080: i32 = 0;
    /// its FOV spline (0) index
    pub static FLYBY_IDX_FOV @ 0xBC4084: i32 = 0;
    /// its roll spline (1) index
    pub static FLYBY_IDX_ROLL @ 0xBC4088: i32 = 0;
    /// `.data` f32 (initial 32.0) both evaluators compare the segment duration (ms) against before
    /// stepping the index once more; no writer known
    pub static SPLINE_STEP_DURATION @ 0x8D0F80: f32 = 32.0;
}

/// 1000.0 (0x858C4C): seconds to milliseconds.
const K_1000: Global<f32> = sa_core::rdata::THOUSAND;
/// 1.0 (0x858624), 0.0 (0x858B50), 3.0 (0x858B3C)
const K_ONE: Global<f32> = sa_core::rdata::ONE;
const K_ZERO: Global<f32> = sa_core::rdata::ZERO;
const K_THREE: Global<f32> = sa_core::rdata::THREE;
/// 2^32 (0x858C54): the unsigned-int fix-up after `fild`
const K_2P32: Global<f32> = sa_core::rdata::TWO_TO_THE_32;
/// 0.02 (0x858B38), 0.0174533 (0x8595EC), pi / 2 (0x858FE4)
const K_0_02: Global<f32> = sa_core::rdata::ONE_FIFTIETH;
const K_DEG2RAD: Global<f32> = sa_core::rdata::PI_OVER_180;
const K_HALF_PI: Global<f32> = sa_core::rdata::HALF_PI;

/// `TheCamera.m_vecCutSceneOffset`-area vector (TheCamera +0x884) the vector evaluator adds.
const CUTSCENE_OFFSET: usize = 0xB6F8AC;
/// `TheCamera` +0x960..: the four spline buffers (0 FOV, 1 roll, 2 position, 3 look-at).
const SPLINE_FOV: usize = 0xB6F988;
const SPLINE_ROLL: usize = 0xB6F98C;
const SPLINE_POS: usize = 0xB6F990;
const SPLINE_LOOK: usize = 0xB6F994;
/// `"%d"` (0x859508) and `", \t"` (0x868B10)
const FMT_INT: usize = 0x859508;
const DELIMS: usize = 0x868B10;

pub use sa_core::bindings::atof;
pub use sa_core::bindings::cross_product;
pub use sa_core::bindings::strtok;
pub use sa_core::bindings::vector_normalise;
pub use sa_stream::bindings::load_line;
pub use sa_core::bindings::crt_new as operator_new;
orig! {
    /// `FUN_005b2090` (vector spline evaluator)
    pub fn spline_vector_call(out: GPtr<u8>, spline: GPtr<u8>, time: f32, index: GPtr<i32>) = cdecl 0x5B2090 => spline_vector;
    /// `FUN_005b2330` (scalar spline evaluator)
    pub fn spline_scalar_call(out: GPtr<f32>, spline: GPtr<u8>, time: f32, index: GPtr<i32>) = cdecl 0x5B2330 => spline_scalar;
    /// CRT `sscanf(s, "%d", int*)` (0x8220AD)
    pub fn sscanf_int(s: GPtr<u8>, fmt: GPtr<u8>, out: GPtr<i32>) -> i32 = cdecl 0x8220AD => unported;
}

/// `spline[i]` (`[esi+i*4]`, 32-bit index arithmetic).
fn el(spline: GPtr<u8>, i: i32) -> f32 {
    rd::<f32>(spline, (i as isize).wrapping_mul(4))
}

/// An f32 copied through `fld dword` / `fstp dword` (a signalling NaN comes out quiet).
fn q(v: f32) -> f32 {
    x(v).to_f32()
}

/// The clamp both evaluators apply to the segment fraction in ST0: `> 1 -> 1.0`, else `< 0 -> 0.0`
/// (NaN kept), then `time > end -> 1.0`.
fn clamp_fraction(f: &mut Fpu, time: f32, end: f32) {
    f.fcom_m(K_ONE.get());
    if !f.jne(0x41) {
        f.fstp_st(0);
        f.fld(K_ONE.get());
    } else {
        f.fcom_m(K_ZERO.get());
        if !f.jp(0x05) {
            f.fstp_st(0);
            f.fld(K_ZERO.get());
        }
    }
    f.fld(time);
    f.fcomp_m(end);
    if !f.jne(0x41) {
        f.fstp_st(0);
        f.fld(K_ONE.get());
    }
}

/// Vector spline evaluator (0x5B2090, cdecl(CVector* out, const float* spline, float timeMs, int32*
/// index)). With `n = _ftol2(spline[0])`, `i = *index`:
/// - `segDur = (spline[i] - spline[i-10]) * 1000` stays on the stack (old index);
///   `end = (f32)(spline[10n-9] * 1000)`;
/// - if `time < end`: `(u32)(i-1)/10 > n` sets `*index = 10n-9` (and blocks the next step); else when
///   `segDur <= SPLINE_STEP_DURATION`, `*index += 10` (again limited to `10n-9`);
/// - `u = (time - spline[i'-10]*1000) / segDur` with the new index, clamped (see [`clamp_fraction`]);
/// - the 12 floats around `i'` are copied to locals (`fld`/`fstp`): P = `i'-9..`, A = `i'-3..`,
///   B = `i'+1..`, C = `i'+4..`; when A == P on all three axes (`test ah,0x44`) the result is the
///   linear `(B - P)*u + P`, else the Bezier `((c*C + d*A)*3 + u^3*B) + (1-u)^3*P` with
///   `c = (f32)((1-u)*u^2)`, `d = u * (f32)((1-u)^2)` (unrounded), `u^3` / `(1-u)^3` stored as f32;
/// - then `out += TheCamera +0x884` (memory operand order: `offset + out`).
///
/// The original reuses its argument slots (spline, time, index) for `end`, `(1-u)^3` and `(1-u)*u^2`;
/// the caller does not read them back.
#[hook(addr = 0x5B2090, conv = cdecl, name = "FUN_005b2090", expect = "83 EC 34 56 8B 74 24 40")]
pub fn spline_vector(out: GPtr<u8>, spline: GPtr<u8>, time: f32, index: GPtr<i32>) {
    let n = ftol32(x(el(spline, 0)));
    let idx = index.read();
    let mut f = Fpu::new();
    f.fld(el(spline, idx));
    f.fsub_m(el(spline, idx.wrapping_sub(10)));
    f.fmul_m(K_1000.get());
    let end = x(el(spline, n.wrapping_mul(10).wrapping_sub(9)))
        .fmul_m(K_1000.get())
        .to_f32();
    let last = n.wrapping_mul(10).wrapping_sub(9);
    if !jp(x(time), x(end), 0x05) {
        let mut step = true;
        if (idx.wrapping_sub(1) as u32) / 10 > n as u32 {
            index.write(last);
            step = false;
        }
        f.fcom_m(SPLINE_STEP_DURATION.get());
        if !f.jp(0x41) && step {
            let i = index.read().wrapping_add(10);
            index.write(i);
            if (i.wrapping_sub(1) as u32) / 10 > n as u32 {
                index.write(last);
            }
        }
    }
    let i = index.read();
    f.fld(el(spline, i.wrapping_sub(10)));
    f.fmul_m(K_1000.get());
    f.fsubr_m(time);
    f.fdivrp(1);
    clamp_fraction(&mut f, time, end);

    let p = [
        q(el(spline, i.wrapping_sub(9))),
        q(el(spline, i.wrapping_sub(8))),
        q(el(spline, i.wrapping_sub(7))),
    ];
    let b = [
        q(el(spline, i.wrapping_add(1))),
        q(el(spline, i.wrapping_add(2))),
        q(el(spline, i.wrapping_add(3))),
    ];
    // `fst` of A.x: the value stays on the stack for the first compare
    f.fld(el(spline, i.wrapping_sub(3)));
    let a0 = f.fst();
    let a = [
        a0,
        q(el(spline, i.wrapping_sub(2))),
        q(el(spline, i.wrapping_sub(1))),
    ];
    let c = [
        q(el(spline, i.wrapping_add(4))),
        q(el(spline, i.wrapping_add(5))),
        q(el(spline, i.wrapping_add(6))),
    ];
    f.fcomp_m(p[0]);
    let cubic = f.jp(0x44) || jp(x(a[1]), x(p[1]), 0x44) || jp(x(a[2]), x(p[2]), 0x44);
    let o = |j: usize| out.byte_add(j as isize * 4).cast::<f32>();
    if cubic {
        f.fld_st(0);
        f.fmul_st(1);
        f.fld_st(0);
        f.fmul_st(2);
        let t3 = f.fstp();
        f.fld(K_ONE.get());
        f.fsub_st(2);
        f.fld_st(0);
        f.fmul_st(1);
        let s2 = f.fst();
        f.fmul_st(1);
        let s3 = f.fstp();
        f.fmul_st(1);
        let st2 = f.fstp();
        f.fstp_st(0);
        f.fmul_m(s2); // d = u * (1-u)^2, kept on the stack
        for j in 0..2 {
            f.fld(st2);
            f.fmul_m(c[j]);
            f.fld_st(1);
            f.fmul_m(a[j]);
            f.faddp(1);
            f.fmul_m(K_THREE.get());
            f.fld(t3);
            f.fmul_m(b[j]);
            f.faddp(1);
            f.fld(s3);
            f.fmul_m(p[j]);
            f.faddp(1);
            o(j).write(f.fstp());
        }
        f.fmul_m(a[2]);
        f.fld(st2);
        f.fmul_m(c[2]);
        f.faddp(1);
        f.fmul_m(K_THREE.get());
        f.fld(t3);
        f.fmul_m(b[2]);
        f.faddp(1);
        f.fld(s3);
        f.fmul_m(p[2]);
        f.faddp(1);
        o(2).write(f.fstp());
    } else {
        for j in 0..3 {
            f.fld(b[j]);
            f.fsub_m(p[j]);
            f.fmul_st(1);
            f.fadd_m(p[j]);
            o(j).write(f.fstp());
        }
        f.fstp_st(0);
    }
    for j in 0..3 {
        let off = g::<f32>(CUTSCENE_OFFSET + j * 4).read();
        o(j).write(x(off).fadd_m(o(j).read()).to_f32());
    }
}

/// Scalar spline evaluator (0x5B2330, cdecl(float* out, const float* spline, float timeMs, int32*
/// index)), 4 floats per point: as [`spline_vector`] with step 4 and `end = spline[4n-3]*1000`, except
/// that `segDur` is popped after the index update and recomputed with the new index; then with
/// P = `spline[i-3]`, A = `spline[i-1]`, B = `spline[i+1]`, C = `spline[i+2]`: A == P gives
/// `(B - P)*u + P`, else `((B*u + 3*C*(1-u))*u + 3*A*(1-u)^2)*u + (1-u)^3*P`, all on the stack. No offset.
#[hook(addr = 0x5B2330, conv = cdecl, name = "FUN_005b2330", expect = "53 56 8B 74 24 10")]
pub fn spline_scalar(out: GPtr<f32>, spline: GPtr<u8>, time: f32, index: GPtr<i32>) {
    let n = ftol32(x(el(spline, 0)));
    let idx = index.read();
    let mut f = Fpu::new();
    f.fld(el(spline, idx));
    f.fsub_m(el(spline, idx.wrapping_sub(4)));
    f.fmul_m(K_1000.get());
    let last = n.wrapping_mul(4).wrapping_sub(3);
    let end = x(el(spline, last)).fmul_m(K_1000.get()).to_f32();
    if jp(x(time), x(end), 0x05) {
        f.fstp_st(0);
    } else {
        let mut step = true;
        if (idx.wrapping_sub(1) as u32) >> 2 > n as u32 {
            index.write(last);
            step = false;
        }
        f.fcomp_m(SPLINE_STEP_DURATION.get());
        if !f.jp(0x41) && step {
            let i = index.read().wrapping_add(4);
            index.write(i);
            if (i.wrapping_sub(1) as u32) >> 2 > n as u32 {
                index.write(last);
            }
        }
    }
    let i = index.read();
    f.fld(el(spline, i.wrapping_sub(4)));
    f.fmul_m(K_1000.get());
    f.fsubr_m(time);
    f.fld(el(spline, i));
    f.fsub_m(el(spline, i.wrapping_sub(4)));
    f.fmul_m(K_1000.get());
    f.fdivp(1);
    clamp_fraction(&mut f, time, end);

    f.fld(K_ONE.get());
    f.fsub_st(1); // 1-u
    f.fld_st(0);
    f.fmul_st(1); // (1-u)^2
    f.fld_st(0);
    f.fmul_st(2); // (1-u)^3
    f.fld(el(spline, i.wrapping_sub(1))); // A
    f.fld(el(spline, i.wrapping_add(2))); // C
    f.fld_st(1);
    f.fcomp_m(el(spline, i.wrapping_sub(3)));
    if f.jp(0x44) {
        // stack: C, A, (1-u)^3, (1-u)^2, 1-u, u
        f.fld(el(spline, i.wrapping_add(1)));
        f.fmul_st(6);
        f.fxch(1);
        f.fmul_st(5);
        f.fmul_m(K_THREE.get());
        f.faddp(1);
        f.fmul_st(5);
        f.fxch(1);
        f.fmul_st(3);
        f.fmul_m(K_THREE.get());
        f.faddp(1);
        f.fmul_st(4);
        f.fxch(1);
        f.fmul_m(el(spline, i.wrapping_sub(3)));
        f.faddp(1);
        out.write(f.fstp());
        f.fstp_st(0);
        f.fstp_st(0);
        f.fstp_st(0);
    } else {
        for _ in 0..5 {
            f.fstp_st(0);
        }
        f.fld(el(spline, i.wrapping_add(1)));
        f.fsub_m(el(spline, i.wrapping_sub(3)));
        f.fmul_st(1);
        f.fadd_m(el(spline, i.wrapping_sub(3)));
        out.write(f.fstp());
        f.fstp_st(0);
    }
}

#[hook]
impl Camera {
    /// Frees the old buffers (`DeleteCutSceneCamDataMemory`), then reads lines with
    /// `CFileLoader::LoadLine`, skipping those starting with `#` or empty. Outside a spline (`expect
    /// header` flag, initially set) a line is a point count (`sscanf "%d"`): the next of the four buffers
    /// (+0x960..; more than four headers end the load) gets `operator new(count*16+4)` (splines 0 and 1) or
    /// `count*40+4` (2 and 3), float 0 = `(float)count`. While the count is not zero each line decrements
    /// it and every `strtok(", \t")` token is stored as `(f32)atof(token)` at the running write pointer:
    /// the token count is not checked against the allocation (original bug, kept). A line starting with `;`
    /// (count zero) arms the next header.
    #[hook(addr = 0x5B24D0, conv = thiscall, name = "CCamera::LoadPathSplines", expect = "51 53 55 56 8B F1", this = "CCamera")]
    pub fn load_path_splines(self, file: GPtr<u8>) {
        self.delete_cut_scene_cam_data_memory();
        let mut spline_no: i32 = -1;
        let mut expect_header = true;
        let mut count: i32 = 0;
        let count_ptr = GPtr::<i32>::from_raw(&mut count);
        let mut line = load_line(file);
        if line.is_null() {
            return;
        }
        let mut slot = self.attached_entity().ptr();
        // The original's write pointer starts as the file argument (ESI); it is only used once a header set
        // the count, which also sets the pointer.
        let mut wp: GPtr<u8> = GPtr::NULL;
        loop {
            let c = line.read();
            if c != b'#' && c != 0 {
                if count_ptr.read() != 0 {
                    count_ptr.write(count_ptr.read().wrapping_sub(1));
                    let mut tok = strtok(line, GPtr::from_addr(DELIMS));
                    while !tok.is_null() {
                        wp.cast::<f32>().write(atof(tok) as f32);
                        wp = wp.byte_add(4);
                        tok = strtok(GPtr::NULL, GPtr::from_addr(DELIMS));
                    }
                } else if expect_header {
                    spline_no += 1;
                    slot = slot.byte_add(4);
                    if spline_no > 3 {
                        return;
                    }
                    sscanf_int(line, GPtr::from_addr(FMT_INT), count_ptr);
                    let n = count_ptr.read() as u32;
                    let size = if spline_no == 0 || spline_no == 1 {
                        n.wrapping_shl(4).wrapping_add(4)
                    } else {
                        n.wrapping_mul(40).wrapping_add(4)
                    };
                    let p = operator_new(size);
                    slot.cast::<GPtr<u8>>().write(p);
                    p.cast::<f32>().write(X87::from_i32(count_ptr.read()).to_f32());
                    wp = slot.cast::<GPtr<u8>>().read().byte_add(4);
                    expect_header = false;
                } else if c == b';' {
                    expect_header = true;
                }
            }
            line = load_line(file);
            if line.is_null() {
                return;
            }
        }
    }
}

/// The index advance loop `Process_FlyBy` inlines before each evaluator call: while
/// `(spline[i] - spline[1]) * 1000 <= t` (`test ah,0x41; jnp`), `i += step` and store it.
fn advance(spline: GPtr<u8>, idx: &sa_core::mem::Global<i32>, mut i: i32, step: i32, t: f32) {
    let ge = |i: i32| {
        jp(
            x(el(spline, i)).fsub_m(el(spline, 1)).fmul_m(K_1000.get()),
            x(t),
            0x41,
        )
    };
    if ge(i) {
        return;
    }
    loop {
        i = i.wrapping_add(step);
        idx.set(i);
        if ge(i) {
            return;
        }
    }
}

/// `up.x = cos(a)`, `up.z = sin(a)` with `a = roll * 0.0174533 + pi/2` (on the stack; FCOS / FSIN as
/// sa-math's f64 model).
fn roll_up(this: GPtr<u8>, roll: f32) {
    let cam = Cam::from(this);
    let a = x(roll).fmul_m(K_DEG2RAD.get()).fadd_m(K_HALF_PI.get());
    cam.up().x().write(a.fcos().to_f32());
    cam.up().z().write(a.fsin().to_f32());
}

use sa_core::field::grp as spline_at;
use crate::views::{Cam, Camera};
use sa_core::view::View;
use crate::data::{CAMERA_CUTSCENE_FINISHED, CAMERA_FLYBY_STARTED, CAMERA_POSITION_ALONG_SPLINE};

#[hook]
impl Cam {
    /// Thiscall, `ret 0x10`; the arguments are unused. Nothing when the cut scene finished (TheCamera
    /// +0x1D). Up = (0, 0, 1). The first frame (TheCamera +0x33 clear) zeroes the timer +0x90, sets the
    /// finish time +0x10 = `_ftol2(pos[10n-9] * 1000)`, the indices (roll / FOV 5, position / look-at 11),
    /// the flag, and both FOV statics from `fov[2]`; later frames add `TimeStepNonClipped * 0.02 * 1000` to
    /// +0x90. With `t = (f32)(u32)_ftol2(+0x90)` against `(u32)+0x10` (`fild` + 2^32 fix-ups): before the
    /// end, TheCamera +0x140 = `t / finish`, each spline's index advances ([`advance`]) and the evaluators
    /// give the source (+0x19C), the look-at point (into +0x190), the roll and the FOV static; at or after
    /// the end the indices are set to the last segment, the same four calls run, +0x140 = 1.0 and the
    /// indices are zeroed. Then +0x148 = look-at point, front (+0x190) = normalised `look-at - source`, up
    /// = normalised `front x (up x front)` (`CrossProduct` into a stack temporary), FOV +0xB4 = the static.
    #[hook(addr = 0x5B25F0, conv = thiscall, name = "CCam::Process_FlyBy", expect = "83 EC 24 A0 45 F0 B6 00", this = "CCam")]
    pub fn process_fly_by(self, _target: GPtr<u8>, _orientation: f32, _speed_var: f32, _target_speed_var: f32) {
        if CAMERA_CUTSCENE_FINISHED.get() != 0 {
            return;
        }
        let up = self.up();
        up.x().write(0.0);
        up.y().write(0.0);
        up.z().write(f32::from_bits(0x3F80_0000));
        let pos_idx = if CAMERA_FLYBY_STARTED.get() == 0 {
            self.time_elapsed_float().write(0.0);
            let sp = spline_at(SPLINE_POS);
            let n = ftol32(x(el(sp, 0)));
            self.finish_time().write(ftol32(x(el(sp, n.wrapping_mul(10).wrapping_sub(9))).fmul_m(K_1000.get())) as u32);
            FLYBY_IDX_ROLL.set(5);
            FLYBY_IDX_FOV.set(5);
            let fov = spline_at(SPLINE_FOV);
            CAMERA_FLYBY_STARTED.set(1);
            FLYBY_IDX_POS.set(11);
            FLYBY_IDX_LOOK.set(11);
            let v = q(el(fov, 2));
            FLYBY_FOV2.set(v);
            FLYBY_FOV.set(v);
            11
        } else {
            let t = x(TIME_STEP_NON_CLIPPED.get())
                .fmul_m(K_0_02.get())
                .fmul_m(K_1000.get())
                .fadd_m(self.time_elapsed_float().read());
            self.time_elapsed_float().write(t.to_f32());
            FLYBY_IDX_POS.get()
        };
        let ti = ftol32(x(self.time_elapsed_float().read()));
        let mut tv = X87::from_i32(ti);
        if ti < 0 {
            tv = tv.fadd_m(K_2P32.get());
        }
        let t = tv.to_f32();
        let fi = self.finish_time().read() as i32;
        let mut finish = X87::from_i32(fi);
        if fi < 0 {
            finish = finish.fadd_m(K_2P32.get());
        }
        let source = self.source();
        let front = self.front();
        let mut roll: f32 = 0.0;
        let roll_ptr = GPtr::<f32>::from_raw(&mut roll);
        if !jp(x(t), finish, 0x05) {
            let sp = spline_at(SPLINE_POS);
            CAMERA_POSITION_ALONG_SPLINE.set(x(t).fdiv(finish).to_f32());
            advance(sp, &FLYBY_IDX_POS, pos_idx, 10, t);
            spline_vector_call(source.ptr(), sp, t, FLYBY_IDX_POS.ptr());
            let sl = spline_at(SPLINE_LOOK);
            advance(sl, &FLYBY_IDX_LOOK, FLYBY_IDX_LOOK.get(), 10, t);
            spline_vector_call(front.ptr(), sl, t, FLYBY_IDX_LOOK.ptr());
            let sr = spline_at(SPLINE_ROLL);
            advance(sr, &FLYBY_IDX_ROLL, FLYBY_IDX_ROLL.get(), 4, t);
            spline_scalar_call(roll_ptr, sr, t, FLYBY_IDX_ROLL.ptr());
            roll_up(self.ptr(), roll_ptr.read());
            let sf = spline_at(SPLINE_FOV);
            advance(sf, &FLYBY_IDX_FOV, FLYBY_IDX_FOV.get(), 4, t);
            spline_scalar_call(FLYBY_FOV.ptr(), sf, t, FLYBY_IDX_FOV.ptr());
        } else {
            let sp = spline_at(SPLINE_POS);
            let last10 = |s: GPtr<u8>| {
                ftol32(x(el(s, 0)))
                    .wrapping_sub(1)
                    .wrapping_mul(10)
                    .wrapping_add(1)
            };
            let last4 = |s: GPtr<u8>| ftol32(x(el(s, 0))).wrapping_mul(4).wrapping_sub(3);
            FLYBY_IDX_POS.set(last10(sp));
            FLYBY_IDX_LOOK.set(last10(spline_at(SPLINE_LOOK)));
            FLYBY_IDX_ROLL.set(last4(spline_at(SPLINE_ROLL)));
            FLYBY_IDX_FOV.set(last4(spline_at(SPLINE_FOV)));
            spline_vector_call(source.ptr(), sp, t, FLYBY_IDX_POS.ptr());
            spline_vector_call(front.ptr(), spline_at(SPLINE_LOOK), t, FLYBY_IDX_LOOK.ptr());
            spline_scalar_call(roll_ptr, spline_at(SPLINE_ROLL), t, FLYBY_IDX_ROLL.ptr());
            roll_up(self.ptr(), roll_ptr.read());
            spline_scalar_call(FLYBY_FOV.ptr(), spline_at(SPLINE_FOV), t, FLYBY_IDX_FOV.ptr());
            CAMERA_POSITION_ALONG_SPLINE.ptr().cast::<u32>().write(0x3F80_0000);
            FLYBY_IDX_POS.set(0);
            FLYBY_IDX_LOOK.set(0);
            FLYBY_IDX_ROLL.set(0);
            FLYBY_IDX_FOV.set(0);
        }
        for o in [0, 4, 8] {
            wr::<u32>(self.ptr(), 0x148 + o, rd::<u32>(front.ptr(), o));
        }
        let d = [0, 4, 8].map(|o| x(rd::<f32>(front.ptr(), o)).fsub_m(rd::<f32>(source.ptr(), o)).to_f32());
        for (j, v) in d.iter().enumerate() {
            wr::<f32>(front.ptr(), j as isize * 4, *v);
        }
        vector_normalise(front.ptr().cast::<[f32;3]>());
        let mut tmp = [0u32; 3];
        let mut right = [0u32; 3];
        let tp = GPtr::<u32>::from_raw(tmp.as_mut_ptr()).cast::<u8>();
        let rp = GPtr::<u32>::from_raw(right.as_mut_ptr()).cast::<u8>();
        let r = cross_product(tp, up.into(), front.into());
        for o in [0, 4, 8] {
            wr::<u32>(rp, o, rd::<u32>(r, o));
        }
        let r = cross_product(tp, front.ptr(), rp);
        for o in [0, 4, 8] {
            wr::<u32>(up.ptr(), o, rd::<u32>(r, o));
        }
        vector_normalise(up.ptr().cast::<[f32;3]>());
        self.fov().write(f32::from_bits(FLYBY_FOV.ptr().cast::<u32>().read()));
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_SPLINE_VECTOR,
    HOOK_SPLINE_SCALAR,
    HOOK_CAMERA_LOAD_PATH_SPLINES,
    HOOK_CAM_PROCESS_FLY_BY,
];

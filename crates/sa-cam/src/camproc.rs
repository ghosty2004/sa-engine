//! PORT-CAM-2: small CAM helpers found by the UNK classification (bone-tag map, decimal rounding,
//! member constructors, cull-zone centre), the camera destructors, and mode processors ported by the
//! PORT-CAM-2 agent itself. Ported from the 1.0 US bytes; `docs/re/specs/CAM/*.md` as reading aids.

use sa_core::abi::{Fp, HookReg, stack_footprint};
use sa_core::rdata;
use sa_core::mem::{GPtr, GlobalDesc};
use sa_core::{hook, orig};
use sa_math::x87::X87;

use crate::common::{f32_of, ftol32, g, rd, the_camera, wr, x};
use sa_stream::views::ColModel;
use sa_core::rdata::ZERO;
use sa_core::rdata::HALF;
use sa_core::rdata::PI;
use sa_core::rdata::TWO_PI;
use sa_core::rdata::ONE_FIFTH;
use sa_pop::globals::CINEY_CAM_FRAME;
use sa_core::game::G_HANDLING_DATA_MGR;

/// `_CIpow` (0x822130: `st1 ^ st0`, both operands and the result on the x87 stack)
const CI_POW: usize = 0x822130;

pub use sa_world::bindings::aim_weapon_left_right;
pub use sa_world::bindings::aim_weapon_up_down;
pub use crate::bindings::round_decimals as round_decimals_call;
pub use sa_core::bindings::cross_product;
pub use sa_core::bindings::crt_free_8214bd as crt_free;
pub use sa_core::bindings::eh_vector_dtor;
pub use sa_core::bindings::find_player_ped;
pub use sa_input::bindings::get_pad;
pub use sa_world::bindings::matrix_dtor;
pub use sa_core::bindings::rgba_ctor;
pub use sa_core::bindings::sprite_draw_rect;
pub use sa_core::bindings::vector_normalise;
pub use sa_world::bindings::entity_get_col_model as get_col_model;
pub use sa_world::bindings::pad_get_accelerate as get_accelerate;
pub use sa_world::bindings::pad_get_brake as get_brake;
pub use sa_world::bindings::placeable_dtor;
pub use crate::bindings::idle_set_target;
pub use sa_core::bindings::find_player_vehicle;
pub use sa_pop::bindings::get_boat_pointer;
pub use sa_world::bindings::get_water_level;
orig! {
    /// CRT `modf(double, double*)` (0x8232F0), result (the fraction) in ST0
    pub fn crt_modf(v: f64, ip: GPtr<f64>) -> f64 = cdecl 0x8232F0 => unported;
    /// `CTask::GetSubTask()` (vtable +0x8)
    fn v_get_sub_task(t: GPtr<u8>) -> GPtr<u8> = thiscall vslot 0x8 => unported;
    /// `CTask::GetTaskType()` (vtable +0x10)
    fn v_get_task_type(t: GPtr<u8>) -> i32 = thiscall vslot 0x10 => unported;
    /// `RwRenderStateSet(RwRenderState, void*)` (`RwEngineInstance` +0x20)
    fn rw_render_state_set(state: u32, v: u32) -> u32 = cdecl table 0xC97B24 0x20 => unported;
    impl IdleCam {
        /// ; the float pushed as a dword
        pub fn process_fov_zoom(self, t: u32) = thiscall 0x517BF0 => unported;
    }
}
/// `CTimeCycle::m_CurrentColours` water red / green / blue (0xB7C508 / 0xB7C50C / 0xB7C510).
const WATER_R: usize = 0xB7C508;
const UW_MODE: usize = 0xB6F0B8;
/// Byte enabling the fixed camera's collision push (0xB6EC2C).
const FIXED_CAM_COLLISION: usize = 0xB6EC2C;
/// `CModelInfo::ms_modelInfoPtrs` (0xA9B0C8) and `gHandlingDataMgr` (0xC2B9C8)
const MODEL_INFO_PTRS: usize = 0xA9B0C8;
/// `CWorld::pIgnoreEntity` (0xB7CD68)
const IGNORE_ENTITY: usize = 0xB7CD68;

/// `ConvertPedNode2BoneTag(int32 node)` (0x4D58A0, cdecl): the jump table 0x4D5920 over `node - 1`
/// (0..17), -1 outside it.
#[hook(addr = 0x4D58A0, conv = cdecl, name = "ConvertPedNode2BoneTag", expect = "8B 4C 24 04 83 C8 FF")]
pub fn convert_ped_node_2_bone_tag(node: i32) -> i32 {
    const TAGS: [i32; 18] = [
        3, 5, 0x20, 0x16, 0x22, 0x18, 0x29, 0x33, 0x2B, 0x35, 0x34, 0x2A, 0x21, 0x17, 0x1F, 0x15, 4, 8,
    ];
    match TAGS.get(node.wrapping_sub(1) as u32 as usize) {
        Some(&t) => t,
        None => -1,
    }
}

/// `FUN_0050a0a0` (0x50A0A0, cdecl, ST0): rounds `v` to `n` decimals:
/// `p = _CIpow(10.0, n + 1); t = (v * p (+|-) 5.0) * 0.1` (`+` when `v >= 0` or unordered:
/// `fcomp 0.0; test ah, 5; jp`), `modf(t, &ip)`, result `ip / _CIpow(10.0, n)` (kept on the stack).
/// The two powers come back from `_CIpow` through `fstp qword` (exact for the integral powers of ten
/// up to 10^22; a negative `n + 1` would round the 64-bit result to 53 bits first). The writes to its
/// own argument slots (`fst [esp+0x18]`) are not observable.
#[hook(addr = 0x50A0A0, conv = cdecl, name = "FUN_0050a0a0", expect = "83 EC 08 8B 44 24 10")]
pub fn round_decimals(v: u32, n: i32) -> X87 {
    let vf = f32::from_bits(v);
    let p = sa_core::orig::x87_binary(CI_POW, 10.0, f64::from(n.wrapping_add(1)));
    let a = X87::from_f64_exact(p).fmul_m(vf);
    // fld v; fcomp [0.0]
    let t = if x(vf).fcom(x(rdata::ZERO.get())).test_parity(0x5) {
        a.fadd_m(rdata::FIVE.get())
    } else {
        a.fsub_m(rdata::FIVE.get())
    }
    .fmul_m(rdata::ONE_TENTH.get());
    let mut ip = [0f64; 1];
    // fstp qword [esp]: t holds 24 bits, exact in a double
    crt_modf(t.to_f64(), GPtr::from_raw(ip.as_mut_ptr()));
    let q = sa_core::orig::x87_binary(CI_POW, 10.0, f64::from(n));
    // fld qword ip; fld 10; fild n; call _CIpow; fdivp st(1), st
    X87::from_f64_exact(ip[0]).fdiv(X87::from_f64_exact(q))
}

/// `FUN_0050a120` (0x50A120, cdecl): `v->x/y/z = FUN_0050a0a0(v->x/y/z, n)` (each pushed as a dword,
/// stored with `fstp dword`).
#[hook(addr = 0x50A120, conv = cdecl, name = "FUN_0050a120", expect = "56 8B 74 24 08")]
pub fn round_vector_decimals(v: GPtr<u8>, n: i32) {
    for i in 0..3 {
        let r = round_decimals_call(rd::<u32>(v, 4 * i), n);
        wr::<f32>(v, 4 * i, r as f32);
    }
}

/// `FUN_0050e180` (0x50E180, thiscall): the DW heli-chase tuning block's defaults; EAX = 0 on return.
#[hook(addr = 0x50E180, conv = thiscall, name = "FUN_0050e180", expect = "B8 00 00 48 42", preserve = "ecx")]
pub fn heli_chase_settings_init(this: GPtr<u8>) -> u32 {
    for (o, v) in [
        (0x18, 0x4248_0000u32),
        (0x24, 0x4248_0000),
        (0x1C, 0x41F0_0000),
        (0x20, 0x425C_0000),
        (0x28, 0x3D4C_CCCD),
        (0x2C, 0x428C_0000),
        (0x30, 0x41B0_0000),
        (0x34, 0x3F80_0000),
        (0x38, 0),
        (0x3C, 0x4120_0000),
        (0x48, 0x1E),
        (0x58, 8),
        (0x60, 0x3C),
        (0x68, 0x42C8_0000),
        (0x6C, 0x42DC_0000),
        (0x70, 0x4120_0000),
        (0x74, 0x40A0_0000),
        (0x78, 0x4140_0000),
        (0x94, 0x3F40_0000),
        (0x98, 0xFA0),
    ] {
        wr::<u32>(this, o, v);
    }
    for o in [0x40, 0x5C, 0x80, 0x81] {
        wr::<u8>(this, o, 0);
    }
    wr::<u32>(this, 0x7C, 0x4240_0000);
    wr::<u32>(this, 0x64, 0x3C);
    wr::<u32>(this, 0x44, 0x1E);
    wr::<u8>(this, 0x88, 0);
    0
}

/// `(missed by ghidra: data-code-immediate)` 0x50E470 (thiscall, the 0x10-byte entries at
/// `CCamera+0xCF4`): `+0 = -1, +4 = +8 = 1.0, +0xC = 0`; returns `this`.
#[hook(addr = 0x50E470, conv = thiscall, name = "(missed by ghidra: data-code-immediate)", expect = "8B C1 B9 00 00 80 3F")]
pub fn cam_entry_ctor(this: GPtr<u8>) -> GPtr<u8> {
    wr::<i32>(this, 0, -1);
    wr::<u32>(this, 4, 0x3F80_0000);
    wr::<u32>(this, 8, 0x3F80_0000);
    wr::<u32>(this, 0xC, 0);
    this
}

/// `(missed by ghidra: data-code-immediate)` 0x5097B0 (thiscall, the CCamPathSplines constructor):
/// `+0 = 0`; returns `this`.
#[hook(addr = 0x5097B0, conv = thiscall, name = "(missed by ghidra: data-code-immediate)", expect = "8B C1 C7 00 00 00 00 00")]
pub fn cam_path_splines_ctor(this: GPtr<u8>) -> GPtr<u8> {
    wr::<u32>(this, 0, 0);
    this
}

/// `FUN_0072d6d0` (0x72D6D0, thiscall on a cull zone, `ret 4`): the zone centre from its int16 words
/// (`x = (w8 + w4) * 0.5 + w0`, `y = (wA + w6) * 0.5 + w2`, `z = (wC + wE) * 0.5`, the z sum in an
/// integer register, the others with `fiadd`); returns `out`. Every intermediate value is a small
/// integer or half-integer, exact in 24 bits.
#[hook(addr = 0x72D6D0, conv = thiscall, name = "FUN_0072d6d0", expect = "51 0F BF 51 0C")]
pub fn cull_zone_centre(this: GPtr<u8>, out: Vector) -> GPtr<u8> {
    let w = |o: isize| i32::from(rd::<i16>(this, o));
    let half = rdata::HALF.get();
    let z = X87::from_i32(w(0xC) + w(0xE)).fmul_m(half);
    let y = X87::from_i32(w(0xA))
        .fadd(X87::from_i32(w(0x6)))
        .fmul_m(half)
        .fadd(X87::from_i32(w(0x2)));
    let xx = X87::from_i32(w(0x8))
        .fadd(X87::from_i32(w(0x4)))
        .fmul_m(half)
        .fadd(X87::from_i32(w(0x0)));
    out.x().write(f32_of(xx));
    out.y().write(f32_of(y));
    out.z().write(f32_of(z));
    out.ptr()
}

#[hook]
impl Camera {
    /// Vtable 0x8630E8, `+0x14 = 0`, the queued entries at +0xCF4 (5 x 0x10, dtor 0x509800), the six
    /// CMatrix members (+0xADC .. +0x974, reverse order), the CCamPathSplines (+0x960, 4 x 4, dtor
    /// 0x5097C0), the three CCams (+0x174, 0x238, dtor 0x5097D0), then the CPlaceable base destructor.
    #[hook(addr = 0x50A870, conv = thiscall, name = "CCamera::~CCamera", expect = "6A FF 68 3F C7 83 00")]
    pub fn camera_dtor(self) {
        self.vtable().write(0x8630E8);
        self.matrix().write(None);
        eh_vector_dtor(self.cam_tweak().at(0).ptr(), 0x10, 5, 0x509800);
        for o in [0xADC, 0xA94, 0xA4C, 0xA04, 0x9BC, 0x974] {
            matrix_dtor(self.ptr().byte_add(o));
        }
        eh_vector_dtor(self.path_array().at(0).ptr(), 4, 4, 0x5097C0);
        eh_vector_dtor(self.cams().at(0).ptr(), 0x238, 3, 0x5097D0);
        placeable_dtor(self.ptr());
    }
}

/// `CCamera`'s scalar deleting destructor (0x514010, thiscall, `ret 4`): `~CCamera()`, then
/// `operator delete(this)` when bit 0 of the flags is set; returns `this`.
#[hook(addr = 0x514010, conv = thiscall, name = "CCamera", expect = "56 8B F1 E8 58 68 FF FF")]
pub fn camera_scalar_deleting_dtor(this: GPtr<u8>, flags: u32) -> GPtr<u8> {
    Camera::from(this).camera_dtor();
    if flags & 1 != 0 {
        crt_free(this);
    }
    this
}

/// `__dtor_gHandShaker` (0x8563B0): `eh vector destructor iterator(gHandShaker 0xB6ECA0, 0x94, 6,
/// CHandShaker::~CHandShaker 0x509810)`.
#[hook(addr = 0x8563B0, conv = cdecl, name = "__dtor_gHandShaker", expect = "68 10 98 50 00")]
pub fn dtor_g_hand_shaker() {
    eh_vector_dtor(GPtr::from_addr(0xB6ECA0), 0x94, 6, 0x509810);
}

/// `__dtor_preMirrorMat` (0x8563E0): `preMirrorMat.~CMatrix()` (tail jump).
#[hook(addr = 0x8563E0, conv = cdecl, name = "__dtor_preMirrorMat", expect = "B9 40 FE B6 00")]
pub fn dtor_pre_mirror_mat() {
    matrix_dtor(GPtr::from_addr(0xB6FE40));
}

/// `__dtor_g_b6fec0` (0x8563F0): `eh vector destructor iterator(0xB6FEC0, 0x9C, 1, 0x50E080)`.
#[hook(addr = 0x8563F0, conv = cdecl, name = "__dtor_g_b6fec0", expect = "68 80 E0 50 00")]
pub fn dtor_g_b6fec0() {
    eh_vector_dtor(GPtr::from_addr(0xB6FEC0), 0x9C, 1, 0x50E080);
}

/// `__dtor_TheCamera` (0x856410): `TheCamera.~CCamera()` (tail jump).
#[hook(addr = 0x856410, conv = cdecl, name = "__dtor_TheCamera", expect = "B9 28 F0 B6 00")]
pub fn dtor_the_camera() {
    the_camera().camera_dtor();
}

use sa_core::field::copy3;

#[hook]
impl Cam {
    /// Mode +0x28 = 3; source (+0x19C) = the fixed position (+0x160); front (+0x190) = target - source (f32
    /// per axis) normalised; +0x148 = target; `GetVectorsReadyForRW()`; up (+0x1B4) = (0, 0, 1) plus the
    /// fixed up offset (+0x16C, operand order of the bytes), normalised, then `up = Normalise(front x up) x
    /// front`; FOV 70 (the train FOV when `TheCamera` +0x36 == 1). Under water (`GetWaterLevel` found a
    /// level above the source): `TheCamera`'s under-water colour from the timecycle water colour, scaled to
    /// the 0x8CC7A8 cap when its magnitude exceeds it (`_ftol` each), alpha 0x8CC7A4, mode 2. With 0xB6EC2C
    /// set, the source is pushed out of the world by `ConeCastCollisionResolve(source, target copy, out,
    /// 2.0, 0.1, dist = 1.0)` with `pIgnoreEntity = FindPlayerVehicle(-1, false)` (restored afterwards).
    #[hook(addr = 0x51D470, conv = thiscall, name = "CCam::Process_Fixed", expect = "83 EC 28 53 55 56 57", this = "CCam")]
    pub fn process_fixed(self, target: GPtr<u8>, _f1: u32, _f2: u32, _f3: u32) {
        if (self.direction_was_looking().read() as i32) != 3 {
            self.direction_was_looking().write(3);
        }
        let src = self.source();
        let front = self.front();
        let up = self.up();
        copy3(src.into(), self.cam_fixed_mode_source().into());
        for i in 0..3 {
            let d = f32_of(x(rd::<f32>(target, 4 * i)).fsub_m(rd::<f32>(src.ptr(), 4 * i)));
            wr::<f32>(front.ptr(), 4 * i, d);
        }
        vector_normalise(front.ptr().cast::<[f32;3]>());
        copy3(self.target_coors_for_fudge_inter().ptr(), target);
        self.get_vectors_ready_for_rw();
        up.x().write(0.0);
        up.y().write(0.0);
        up.z().write(f32::from_bits(0x3F80_0000));
        // fld up.x; fadd [+0x16C] / fld [+0x170]; fadd up.y / fld [+0x174]; fadd up.z
        up.x().write(f32_of(x(up.x().read()).fadd_m(self.cam_fixed_mode_up_off_set().x().read())));
        up.y().write(f32_of(x(self.cam_fixed_mode_up_off_set().y().read()).fadd_m(up.y().read())));
        up.z().write(f32_of(x(self.cam_fixed_mode_up_off_set().z().read()).fadd_m(up.z().read())));
        vector_normalise(up.ptr().cast::<[f32;3]>());
        // locals: [esp+0x10] dist, [esp+0x14] target copy, [esp+0x20] cross / cone-cast out, [esp+0x2c] right
        let mut right = [0u32; 3];
        let mut cross = [0u32; 3];
        let rp = GPtr::from_raw(right.as_mut_ptr()).cast::<u8>();
        let cp = GPtr::from_raw(cross.as_mut_ptr()).cast::<u8>();
        cross_product(rp, front.into(), up.into());
        vector_normalise(rp.cast::<[f32;3]>());
        let r = cross_product(cp, rp, front.ptr());
        copy3(up.ptr(), r);
        self.fov().write(f32::from_bits(0x428C_0000));
        if USE_SPECIAL_FOV_TRAIN.get() == 1 {
            self.fov().write(f32::from_bits(FOV_FOR_TRAIN.get()));
        }
        let mut level = [0f32; 1];
        let found = get_water_level(
            src.x().read(),
            src.y().read(),
            src.z().read(),
            GPtr::<f32>::cast::<u8>(GPtr::from_raw(level.as_mut_ptr())),
            1,
            GPtr::from_addr(0),
        );
        // fld src.z; fcomp level; test ah, 5; jp: below the surface only when src.z < level
        if found != 0 && !x(src.z().read()).fcom(x(level[0])).test_parity(0x5) {
            let (wr_, wg, wb) = (
                g::<f32>(WATER_R).read(),
                WATER_G.get(),
                WATER_B.get(),
            );
            let mag = x(wb)
                .fmul_m(wb)
                .fadd(x(wg).fmul_m(wg))
                .fadd(x(wr_).fmul_m(wr_))
                .fsqrt();
            let cap = UW_COLOUR_CAP.get();
            // fcom cap; test ah, 0x41; jne: scale only when mag > cap (ordered)
            if !mag.fcom(x(cap)).test_any(0x41) {
                let s = mag.fdivr_m(cap);
                UW_R.set(ftol32(x(wr_).fmul(s)));
                UW_G.set(ftol32(x(wg).fmul(s)));
                UW_B.set(ftol32(x(wb).fmul(s)));
            } else {
                UW_R.set(ftol32(x(wr_)));
                UW_G.set(ftol32(x(wg)));
                UW_B.set(ftol32(x(wb)));
            }
            UW_A.set(UW_ALPHA.get());
            g::<i32>(UW_MODE).write(2);
        }
        if g::<u8>(FIXED_CAM_COLLISION).read() != 0 {
            let saved = g::<u32>(IGNORE_ENTITY).read();
            let mut dist = [1.0f32; 1];
            let mut tgt = [0u32; 3];
            let tp = GPtr::from_raw(tgt.as_mut_ptr()).cast::<u8>();
            copy3(tp, target);
            let v = find_player_vehicle(-1, 0);
            g::<GPtr<u8>>(IGNORE_ENTITY).write(v);
            if the_camera().cone_cast_collision_resolve(src.into(), tp, sa_core::views::Vector::from(cp), 2.0, 0.1, GPtr::<f32>::cast::<u8>(GPtr::from_raw(dist.as_mut_ptr()))) != 0
            {
                copy3(src.ptr(), cp);
            }
            g::<u32>(IGNORE_ENTITY).write(saved);
        }
    }

    /// Thiscall on a CCam, `ret 4`, AL. The boat "look left/right behind" camera height of the target
    /// entity's handling (`*out = boat->+0x20`, a dword copy) and 1; 0 without a target or boat handling.
    /// No vehicle-type check (any target's model info +0x4A is used).
    #[hook(addr = 0x509CA0, conv = thiscall, name = "FUN_00509ca0", expect = "8B 81 1C 02 00 00", this = "CCam")]
    pub fn get_boat_look_lr_behind_cam_height(self, out: GPtr<u8>) -> u8 {
        let e = self.cam_target_entity().get();
        if e.is_null() {
            return 0;
        }
        let mi = g::<GPtr<u8>>(MODEL_INFO_PTRS)
            .wrapping_index(i32::from(e.model_index().read() as i16))
            .read();
        let b = get_boat_pointer(G_HANDLING_DATA_MGR.ptr().cast(), i32::from(rd::<i16>(mi, 0x4A)) as u8);
        if b.is_null() {
            return 0;
        }
        wr::<u32>(out, 0, rd::<u32>(b, 0x20));
        1
    }
}

use sa_core::field::gf as rc;

/// `FUN_0063a380` (0x63A380, thiscall on a CTaskComplexEnterCarAsDriver, `ret 0x18`): the camera stick
/// modifier while the player gets into a car (only caller `CCam::Process_FollowPed_SA`).
/// Args: `ped`, `dist`, `alpha*`, `beta*`, `stickAlpha*`, `stickBeta*`; `this+0xC` the vehicle, `this+0x29`
/// the stick mode (3 aiming, 2 accelerate, 1 brake; kept between calls). See
/// `docs/re/specs/CAM/CCam.md` (0x63A380); the x87 sequence follows the bytes (FPATAN in sa-math's f64
/// model).
#[hook(addr = 0x63A380, conv = thiscall, name = "FUN_0063a380", expect = "83 EC 08 56 8B F1")]
pub fn enter_car_camera_stick_modifier(
    this: GPtr<u8>,
    ped: Ped,
    dist: f32,
    alpha: GPtr<f32>,
    beta: GPtr<f32>,
    stick_alpha: GPtr<f32>,
    stick_beta: GPtr<f32>,
) {
    let v = rd::<GPtr<u8>>(this, 0xC);
    if v.is_null() || rd::<i32>(v, 0x594) == 3 {
        return;
    }
    let mut pad = get_pad(0);
    if ped.ped_type().read() == 1 {
        pad = get_pad(1);
    }
    if v_get_sub_task(this).is_null() {
        return;
    }
    let mut ok = false;
    for t in [0x322, 0x322, 0x324, 0x334, 0x327, 0x328] {
        if v_get_task_type(v_get_sub_task(this)) == t {
            ok = true;
            break;
        }
    }
    if !ok {
        return;
    }
    // fild; fabs; fcomp 20.0; test ah, 0x41; je -> aiming
    let big = |v: i16| {
        !X87::from_i32(i32::from(v).abs())
            .fcom(x(rc(0x858BA4)))
            .test_any(0x41)
    };
    if big(aim_weapon_left_right(pad, ped.ptr())) || big(aim_weapon_up_down(pad, ped.ptr())) {
        wr::<u8>(this, 0x29, 3);
    } else if get_accelerate(pad) as i16 != 0 {
        wr::<u8>(this, 0x29, 2);
    } else if get_brake(pad) as i16 != 0 {
        wr::<u8>(this, 0x29, 1);
    }
    if rd::<u8>(this, 0x29) == 3 {
        return;
    }
    let m = Matrix::from(rd::<GPtr<u8>>(v, 0x14));
    let h = if !m.is_null() {
        // fld up.x; fchs; fld up.y; fpatan
        x(m.forward().x().read()).fchs().fpatan(x(m.forward().y().read()))
    } else {
        x(rd::<f32>(v, 0x10))
    };
    let h0 = f32_of(h.fsub_m(rc(0x858FE4)));
    let vp = if m.is_null() {
        v.byte_add(4)
    } else {
        m.pos().ptr()
    };
    let pm = ped.matrix().get();
    let pp = if pm.is_null() {
        ped.placement().ptr()
    } else {
        pm.pos().ptr()
    };
    let d = |i: isize| x(rd::<f32>(pp, 4 * i)).fsub_m(rd::<f32>(vp, 4 * i));
    let (dx, dy, dz) = (d(0), d(1), d(2));
    // (dz * right.z + dy * right.y) + dx * right.x, right read from the vehicle matrix (`edi`)
    let lat_st = dz
        .fmul_m(m.right().z().read())
        .fadd(dy.fmul_m(m.right().y().read()))
        .fadd(dx.fmul_m(m.right().x().read()));
    let lat = f32_of(lat_st);
    // fld dist; fpatan: atan2(lat, dist) with the unrounded lat
    let a = f32_of(lat_st.fpatan(x(dist)).fmul_m(ZERO_POINT_SEVEN.get()));
    let cm = get_col_model(v);
    let mut t = x(a);
    // fld -bbox.min.y; fcomp dist; test ah, 0x41; jne
    if !x(ColModel::from(cm).bound_box().min().y().read()).fchs().fcom(x(dist)).test_any(0x41) {
        // fcomp 0.0; fld 8 deg; ...; jne skips the fchs
        let k8 = x(F32_0_13962634.get());
        t = if x(a).fcom(x(ZERO.get())).test_any(0x41) {
            k8
        } else {
            k8.fchs()
        };
    }
    let mode = rd::<u8>(this, 0x29);
    t = if mode == 1 {
        // fld h0; fadd pi; faddp st(1), st
        t.fadd(x(h0).fadd_m(PI.get()))
    } else {
        // fsubr h0
        t.fsubr_m(h0)
    };
    let b = beta.read();
    // fld b; fadd pi; fld st(1); fcompp; test ah, 0x41; jne
    if !t.fcom(x(b).fadd_m(PI.get())).test_any(0x41) {
        t = t.fsub_m(TWO_PI.get());
    } else if !t.fcom(x(b).fsub_m(PI.get())).test_parity(0x5) {
        t = t.fadd_m(TWO_PI.get());
    }
    t = t.fsub_m(beta.read());
    let lat_pos = !x(lat).fcom(x(ZERO.get())).test_any(0x41);
    let negate = if lat_pos == (mode == 1) {
        // 0x63A5DB: fcom -pi/2; test ah, 0x41; jp skips
        !t.fcom(x(rc(0x859998))).test_parity(0x41)
    } else {
        // 0x63A610: fcom pi/2; test ah, 1; jne skips
        !t.fcom(x(rc(0x858FE4))).test_any(0x1)
    };
    if negate {
        t = t.fmul_m(rc(0x858C1C));
    }
    let lim_at = 0x86E684 + 4 * usize::from(mode);
    let gain_at = 0x86E678 + 4 * usize::from(mode);
    if !t.fcom(x(rc(lim_at))).test_any(0x41) {
        t = x(rc(lim_at));
    } else {
        // fld lim; fchs; fstp [dist slot]; fcom it; test ah, 5; jp skips
        let nl = f32_of(x(rc(lim_at)).fchs());
        if !t.fcom(x(nl)).test_parity(0x5) {
            t = x(nl);
        }
    }
    let sb = stick_beta.read();
    stick_beta.write(f32_of(t.fmul_m(rc(gain_at)).fadd_m(sb)));
    if !x(alpha.read()).fcom(x(F32_NEG_0_17453294.get())).test_any(0x41) {
        let gm = 0x86E678 + 4 * usize::from(rd::<u8>(this, 0x29));
        let lm = 0x86E684 + 4 * usize::from(rd::<u8>(this, 0x29));
        let sa = stick_alpha.read();
        stick_alpha.write(f32_of(x(rc(gm)).fmul_m(rc(lm)).fsubr_m(sa)));
    }
}

/// `(float)CTimer::m_snTimeInMilliseconds`: `fild` of the u32 as an int, `+ 2^32` (0x858C54) when
/// negative, stored as f32.
fn time_ms_f32() -> f32 {
    let t = sa_core::timer::TIME_MS.get() as i32;
    let v = X87::from_i32(t);
    f32_of(if t < 0 { v.fadd_m(rdata::TWO_TO_THE_32.get()) } else { v })
}

#[hook]
impl IdleCam {
    /// `ProcessIdleCamTicker()`; nothing (0) until the ticker (+0x94, int) exceeds the threshold (+0x28;
    /// `fild; fcomp; test ah, 0x41; jne`). Then +0x98 = the active cam; when the previous frame (+0x30) is
    /// older than `FrameCounter - 1` (unsigned) the idle cam starts: bit 0 of 0xC0B184 set, `Reset(false)`,
    /// start time +0x2C = now (f32), target = the player ped, +0x78 = 1. +0x30 = `FrameCounter`, `Run()`,
    /// 0xB6EC40 = +0x30; 1.
    #[hook(addr = 0x522C80, conv = thiscall, name = "CIdleCam::Process", expect = "51 56 8B F1 E8 77 75 FE FF", this = "CIdleCam")]
    pub fn process(self) -> u8 {
        self.process_idle_cam_ticker();
        if X87::from_i32(self.idle_ticker_frames().read())
            .fcom(x(self.time_controls_idle_for_idle_to_kick_in().read()))
            .test_any(0x41)
        {
            return 0;
        }
        let now = time_ms_f32();
        let cam = 0xB6F19C + 0x238 * u32::from(CAMERA_ACTIVE_CAM.get());
        self.cam().bits().write(cam);
        let frame = sa_core::timer::FRAME_COUNTER.get();
        if self.last_frame_processed().read() < frame.wrapping_sub(1) {
            let f = g::<u8>(0xC0B184);
            f.write(f.read() | 1);
            self.reset(0);
            self.time_idle_cam_started().write(now);
            let ped = find_player_ped(-1);
            idle_set_target(self.ptr(), ped);
            self.force_a_zoom_out().write(true);
        }
        self.last_frame_processed().write(sa_core::timer::FRAME_COUNTER.get());
        self.run();
        CINEY_CAM_FRAME.set(self.last_frame_processed().read());
        1
    }

    /// `ProcessTargetSelection()`; progress = `(now - start) / duration` (+0x2C, +0x8C; 1.0 when `now -
    /// start >= duration` or unordered: `test ah, 5; jp`); `r = ProcessSlerp(&b, &a)` stored to +0x24;
    /// `ProcessFOVZoom(r)`; `FinaliseIdleCamera(b, a, progress)`.
    #[hook(addr = 0x51D3E0, conv = thiscall, name = "CIdleCam::Run", expect = "A1 84 CB B7 00", this = "CIdleCam")]
    pub fn run(self) {
        let now = time_ms_f32();
        self.process_target_selection();
        let d = x(now).fsub_m(self.time_idle_cam_started().read());
        let dur = self.shake_build_up_time().read();
        let progress = if d.fcom(x(dur)).test_parity(0x5) {
            1.0f32
        } else {
            f32_of(d.fdiv_m(dur))
        };
        // locals [esp+0xc] (second argument) and [esp+0x10] (first), both written by ProcessSlerp
        let mut a = [0f32; 1];
        let mut b = [0f32; 1];
        let r = self.process_slerp(GPtr::from_raw(b.as_mut_ptr()), GPtr::from_raw(a.as_mut_ptr()));
        let r = r.to_f32();
        self.slerp_time().write(r);
        self.process_fov_zoom(r.to_bits());
        self.finalise_idle_camera(b[0], a[0], progress);
    }
}

#[hook]
impl Camera {
    /// `GetScreenRect(&r)` on a local whose +4 / +0xC are pre-set to -1e6 / 1e6; letterbox modes 0 and 2
    /// (+0x90) set +0xA4 = 80; `RwRenderStateSet(1, 0)`; two black rectangles (`CRGBA(0, 0, 0, 255)`):
    /// `(-5, -5, w + 5, r.top)` and `(-5, r.bottom, w + 5, h + 5)` (w / h = `RsGlobal` maximum width /
    /// height, `fild`).
    #[hook(addr = 0x514860, conv = thiscall, name = "CCamera::DrawBordersForWideScreen", expect = "83 EC 24 8D 44 24 14", this = "CCamera")]
    pub fn draw_borders_for_wide_screen(self) {
        let mut r = [0u32; 4];
        r[1] = 0xC974_2400;
        r[3] = 0x4974_2400;
        let rp = GPtr::from_raw(r.as_mut_ptr()).cast::<u8>();
        self.get_screen_rect(rp);
        let mode = self.blur_type().read();
        if mode == 0 || mode == 2 {
            self.motion_blur_add_alpha().write(0x50);
        }
        rw_render_state_set(1, 0);
        let w5 = f32_of(X87::from_i32(RS_MAXIMUM_WIDTH.get().wrapping_add(5)));
        let mut col = [0u32; 1];
        let cp = GPtr::from_raw(col.as_mut_ptr()).cast::<u8>();
        let mut q = [0xC0A0_0000u32, 0xC0A0_0000, w5.to_bits(), r[1]];
        let qp = GPtr::from_raw(q.as_mut_ptr()).cast::<u8>();
        let c = rgba_ctor(cp, 0, 0, 0, 0xFF);
        sprite_draw_rect(qp.cast::<u8>(), c);
        let h5 = f32_of(X87::from_i32(RS_MAXIMUM_HEIGHT.get().wrapping_add(5)));
        let w5 = f32_of(X87::from_i32(RS_MAXIMUM_WIDTH.get().wrapping_add(5)));
        q = [0xC0A0_0000, r[3], w5.to_bits(), h5.to_bits()];
        let qp = GPtr::from_raw(q.as_mut_ptr()).cast::<u8>();
        let c = rgba_ctor(cp, 0, 0, 0, 0xFF);
        sprite_draw_rect(qp.cast::<u8>(), c);
    }
}

pub use crate::bindings::get_look_behind_for_ped as pad_look_behind_for_ped;
pub use sa_world::bindings::entity_register_reference as register_reference;
pub use sa_pop::bindings::clear_cross_hair_immediately;
pub use sa_pop::bindings::get_look_behind_for_car as pad_look_behind_for_car;
pub use sa_pop::bindings::pad_get_look_left as pad_look_left;
pub use sa_pop::bindings::pad_get_look_right as pad_look_right;
pub use sa_world::bindings::placeable_allocate_matrix as allocate_matrix;
pub use sa_stream::bindings::simple_transform_update_matrix;
pub use sa_world::bindings::cam_follow_car_sa;
pub use sa_world::bindings::cam_follow_ped_sa;
pub use sa_world::bindings::get_task_climb;
pub use sa_world::bindings::get_vehicle_appearance;
pub use sa_world::bindings::intel_get_task_fighting as get_task_fighting;
pub use sa_world::bindings::vector_add as vec_add;
pub use sa_core::bindings::get_atan_of_xy as get_atan_of_xy_bits;
pub use sa_world::bindings::vector_div as vec_div_s;
pub use sa_world::bindings::vector_mul_scalar as vec_mul_s;
pub use sa_world::bindings::vector_scale as vec_s_mul;
pub use sa_world::bindings::max_f;
orig! {
    /// `CTaskSimpleClimb::GetCameraTargetPos(CPed*, CVector&)` (0x67A390)
    pub fn climb_get_camera_target_pos(t: GPtr<u8>, ped: GPtr<u8>, out: GPtr<u8>) = thiscall 0x67A390 => unported;
}

use sa_world::collision::sphere_cast::ensure_matrix as entity_matrix;
use sa_world::world::common::entity_pos;

/// `CCam::Process`' orientation of the target entity (`slot` = `&m_pCamTargetEntity`), re-reading the
/// entity and its matrix (inlined `GetMatrix`) at every use as the bytes do: 0 when the forward vector's
/// x and y are both exactly 0 (`fcomp 0.0; test ah, 0x44; jp`), else `GetATanOfXY(fwd.x, fwd.y)`.
fn target_orientation(slot: GPtr<u8>) -> u32 {
    let m = Matrix::from(entity_matrix(slot.cast::<GPtr<u8>>().read()));
    if !x(m.forward().x().read()).fcom(x(0.0)).test_parity(0x44) {
        let m = Matrix::from(entity_matrix(slot.cast::<GPtr<u8>>().read()));
        if !x(m.forward().y().read()).fcom(x(0.0)).test_parity(0x44) {
            return 0;
        }
    }
    let m1 = entity_matrix(slot.cast::<GPtr<u8>>().read());
    let m2 = entity_matrix(slot.cast::<GPtr<u8>>().read());
    (get_atan_of_xy_bits(f32::from_bits(rd::<u32>(m2, 0x10)), f32::from_bits(rd::<u32>(m1, 0x14))) as f32).to_bits()
}

/// A local CVector (three dwords) and its pointer.
fn v3() -> [u32; 3] {
    [0; 3]
}
use sa_core::field::vec3_ptr as vp;
use crate::views::{Cam, Camera, IdleCam};
use sa_core::views::{Matrix, Vector};
use sa_world::views::Ped;
use sa_core::view::View;
use crate::data::{CAMERA_DIRECTION, CAMERA_MODE, CAM_DIRECTLY_BEHIND, CAM_DIRECTLY_IN_FRONT, CROSSHAIR_FLAG, DOING_SPECIAL_INTERP, DW_LAST_MODE, F32_0_10500002, F32_0_13962634, F32_NEG_0_17453294, FIVE_NINTHS, FOV_FOR_TRAIN, FOV_LERP_PROCESSED, FOV_NEW, IDLE_THRESHOLD, IDLE_TICKER, JUST_CAME_OUT_OF_GARAGE, JUST_SWITCHED, MOUSE_FOLLOW_PED_OFF, PLAYER_IS_IN_GARAGE, RESET_OLD_MATRIX, SMOOTH_FIGHT, S_PED_POS, S_PED_VEL, TEN_NINTHS, THE_CAMERA_USE_NEAR_CLIP_SCRIPT, USE_SPECIAL_FOV_TRAIN, UW_A, UW_ALPHA, UW_B, UW_COLOUR_CAP, UW_G, UW_R, VEC_MOVE_LINEAR_PROCESSED, VEC_TRACK_LINEAR_PROCESSED, WAIT_FOR_INTERPOL, WATER_B, WATER_G, ZERO_POINT_EIGHT_NINE_FIVE, ZERO_POINT_SEVEN};
use sa_core::input::CAMERA_ACTIVE_CAM;
use sa_core::platform::{RS_MAXIMUM_HEIGHT, RS_MAXIMUM_WIDTH};
use sa_input::pad::USE_MOUSE_3RD_PERSON;
/// `TheCamera` fields and other globals `CCam::Process` uses (see `docs/re/specs/CAM/CCam.md`).
const IDLE_COUNTER: usize = 0xB6FE34;
const CAMS_ABS: u32 = 0xB6F19C;
const CAMERA_TARGET: usize = 0xB6F980;
const G_CAMERA_DIRECTION: usize = 0x8CC384;
const G_CUR_DIST_FOR_CAM: usize = 0x8CCB84;
const TRANSITION_STATE: usize = 0xB6F080;
const VEC_MOVE_LINEAR: usize = 0xB6FD08;
const VEC_TRACK_LINEAR: usize = 0xB6FCA8;
const SPEED_FX_USER_FLAG: usize = 0x8D5109;
const FIRST_PERSON_RUN_THIS_FRAME: usize = 0xB6EC20;
/// `CTimer::ms_fTimeStep`
const TIME_STEP: usize = 0xB7CB5C;
/// `.data` smoothing bases 0.6 / 0.8 / 0.9
const SMOOTH_POS: usize = 0x8CC394;
const SMOOTH_VEL: usize = 0x8CC398;

#[hook]
impl Cam {
    /// Target point, orientation and speed variation for the mode processor, the look-behind / left / right
    /// direction, the dispatch on `m_nMode` (+0xC), the true alpha / beta, `KeepTrackOfTheSpeed`, the look
    /// processors and the script overrides. See `docs/re/specs/CAM/CCam.md` (0x526FC0); the order of calls,
    /// re-reads and x87 operations follows the bytes. `_CIpow` goes through `orig::x87_binary` and
    /// `GetATanOfXY` through its ST0 as an f64 (both documented roundings, see the module docs of
    /// `camproc`).
    ///
    /// Stack footprint (`footprint`, ADR-001 §5b, PORT-CAM-3): the `CCamera::CalculateDerivedValues` that
    /// `CCamera::Process` calls next (0x52C983) builds `CMatrix::Inverted`'s result in a local whose
    /// RwMatrix `flags` word ([its entry ESP - 0x48]) is never written, and copies it to
    /// `m_mMatInverse.flags` (0xB6FA80), which `RwV3dTransformPoints` tests for `rwMATRIXINTERNALIDENTITY`
    /// (0x20000). That slot is this function's [S - 0xA8] (S = entry ESP): the return address 0x527DB4 of
    /// the `KeepTrackOfTheSpeed` call (PORT-CAM-2 measurement; slot measured with `SA_COV_PEEK` in
    /// PORT-CAM-3). So the hook leaves what the original leaves at its own frame level (from the
    /// disassembly): `sub esp, 0x7C; push esi; push edi` → [S-0x80] = ESI, [S-0x84] = EDI; `push ebx; push
    /// ebp` (0x527092, every path) → [S-0x88] = EBX, [S-0x8C] = EBP; and when `KeepTrackOfTheSpeed` runs
    /// (transition state 0, 0x527D93) its six arguments [S-0x90] .. [S-0xA4] (`this+0xB4`, `this+0xA0`,
    /// `this+0xA4`, `this+0x1B4`, `this+0x148`, `this+0x19C`) and the return address [S-0xA8] = 0x527DB4.
    /// Not reproduced (documented): the locals [S-0x7C, S) and the frames of the callees (the mode
    /// processor, `KeepTrackOfTheSpeed`'s own frame below S-0xA8, the look processors and
    /// `CVector::Normalise` / `GetVectorsReadyForRW` when they run after it: those overwrite [S-0xA8] in
    /// the original), and, while a transition runs (`KeepTrackOfTheSpeed` skipped), the residue the earlier
    /// callees leave at [S-0xA8, S-0x90]: the window holds the pre-call bytes there. The 0x1000-byte window
    /// covers the shim and the original callees it runs.
    #[hook(
        addr = 0x526FC0,
        conv = thiscall,
        name = "CCam::Process",
        expect = "DB 05 34 FE B6 00",
        this = "CCam",
        footprint = 0x1000
    )]
    pub fn process(self) {
        // 1. idle-camera bit and counter
        let flags = g::<u8>(0xC0B184);
        if X87::from_i32(g::<i32>(IDLE_COUNTER).read())
            .fcom(x(IDLE_THRESHOLD.get()))
            .test_any(0x41)
        {
            flags.write(flags.read() & 0xFE);
        }
        let active = CAMS_ABS + 0x238 * u32::from(CAMERA_ACTIVE_CAM.get());
        if g::<i16>(active as usize + 0xC).read() != 4 {
            flags.write(flags.read() & 0xFE);
            IDLE_TICKER.set(0);
        }
        let slot = self.cam_target_entity().ptr();
        let mut svw: u32 = 0; // speedVarWanted [B+0x10]
        let mut orientation: u32 = 0; // [B+0x14]
        if self.cam_target_entity().get().is_null() {
            let t = g::<GPtr<u8>>(CAMERA_TARGET).read();
            slot.cast::<GPtr<u8>>().write(t);
            register_reference(t.into(), slot);
        }
        if CROSSHAIR_FLAG.get() == 1 {
            let p = find_player_ped(-1);
            let keep = !p.is_null() && {
                let v = rd::<GPtr<u8>>(p, 0x58C);
                !v.is_null() && rd::<i16>(v, 0x22) == 0x208
            };
            if !keep {
                clear_cross_hair_immediately(0);
            }
        }
        // 2. collision-check frame counter
        let n = (self.frame_num_were_at().read() as i32).wrapping_add(1);
        self.frame_num_were_at().write(n as u32);
        if n > (self.do_collision_check_every_num_of_frames().read() as i32) {
            self.frame_num_were_at().write(1);
        }
        self.collision_checks_on().write_raw(u8::from(self.frame_num_were_at().read() as i32 == self.do_collision_checks_on_frame_num().read() as i32));
        // 3. target point
        let mut tgt = v3();
        if self.cam_looking_at_vector().read() {
            for (i, d) in tgt.iter_mut().enumerate() {
                *d = rd::<u32>(self.ptr(), 0x154 + 4 * i as isize);
            }
        } else {
            let t = self.cam_target_entity().get();
            if rd::<u8>(t.ptr(), 0x36) & 7 == 2 {
                process_vehicle_target(self.ptr(), slot, &mut tgt, &mut orientation, &mut svw);
            } else {
                let tz = if t == find_player_ped(-1) {
                    process_player_target(self.ptr(), &mut tgt)
                } else {
                    let p = entity_pos(t.ptr());
                    tgt[0] = rd::<u32>(p, 0);
                    tgt[1] = rd::<u32>(p, 4);
                    rd::<u32>(p, 8)
                };
                tgt[2] = tz;
                orientation = target_orientation(slot);
                svw = 0;
                self.speed_var().write(0.0);
            }
        }
        // 4. look direction
        self.direction_was_looking().write(g::<u32>(G_CAMERA_DIRECTION).read());
        let is_active = CAMS_ABS + 0x238 * u32::from(CAMERA_ACTIVE_CAM.get()) == self.ptr().addr() as u32;
        CAMERA_DIRECTION.set(3);
        if is_active {
            let mut ok = g::<u8>(TRANSITION_STATE).read() == 0;
            let mode = self.mode().read() as i16;
            let t = self.cam_target_entity().get();
            if matches!(mode, 0x12 | 0x10 | 0x16 | 3) && rd::<u8>(t.ptr(), 0x36) & 7 == 2 {
                ok = !t.is_null() && {
                    get_vehicle_appearance(t.ptr()) as i32 == 3 || get_vehicle_appearance(self.cam_target_entity().get().ptr()) as i32 == 5
                };
                let clear3 = || {
                    g::<u8>(TRANSITION_STATE).write(0);
                    DOING_SPECIAL_INTERP.set(0);
                    WAIT_FOR_INTERPOL.set(0);
                };
                if pad_look_behind_for_car(get_pad(0)) != 0 {
                    clear3();
                    if (self.direction_was_looking().read() as i32) != 0 {
                        JUST_SWITCHED.set(1);
                    }
                    CAMERA_DIRECTION.set(0);
                } else {
                    let dir = if pad_look_left(get_pad(0)) != 0 && !ok {
                        clear3();
                        1
                    } else if pad_look_right(get_pad(0)) != 0 && !ok {
                        clear3();
                        2
                    } else {
                        3
                    };
                    if (self.direction_was_looking().read() as i32) != dir {
                        JUST_SWITCHED.set(1);
                    }
                    CAMERA_DIRECTION.set(dir);
                }
            } else {
                let ped_behind = if mode == 4 && rd::<u8>(t.ptr(), 0x36) & 7 == 3 {
                    if pad_look_behind_for_ped(get_pad(0)) != 0 {
                        if (self.direction_was_looking().read() as i32) != 0 && ok {
                            JUST_SWITCHED.set(1);
                        }
                        CAMERA_DIRECTION.set(0);
                        Some(true)
                    } else {
                        Some(false)
                    }
                } else if mode == 0x35 {
                    Some(false)
                } else {
                    None
                };
                if ped_behind == Some(false) {
                    if (self.direction_was_looking().read() as i32) != 3 {
                        g::<u32>(G_CUR_DIST_FOR_CAM).write(0x3F80_0000);
                    }
                    CAMERA_DIRECTION.set(3);
                }
            }
        }
        // 5. switch resets
        if JUST_SWITCHED.get() != 0 {
            g::<u32>(G_CUR_DIST_FOR_CAM).write(0x3F80_0000);
            RESET_OLD_MATRIX.set(1);
        }
        let mode = self.mode().read() as i16;
        if !matches!(mode, 3 | 0x12 | 0x16 | 0x10 | 0x31) {
            g::<u8>(SPEED_FX_USER_FLAG).write(0);
        }
        g::<u8>(FIRST_PERSON_RUN_THIS_FRAME).write(0);
        // 6. dispatch
        let tp = vp(&mut tgt);
        let sv = self.speed_var().read().to_bits();
        let (o, w) = (orientation, svw);
        match mode {
            3 | 18 | 22 => cam_follow_car_sa(self.ptr(), tp, o, sv, w, 0),
            4 => {
                if USE_MOUSE_3RD_PERSON.get() != 0 && MOUSE_FOLLOW_PED_OFF.get() == 0 {
                    self.process_follow_ped_with_mouse(tp, o, sv, w);
                } else {
                    cam_follow_ped_sa(self.ptr(), tp, o, sv, w, 0);
                }
            }
            8 => self.process_rocket(tp, o, sv, w, 0),
            51 => self.process_rocket(tp, o, sv, w, 1),
            7 | 34 | 45 | 46 => self.process_m16_1st_person(tp, o, sv, w),
            53 | 55 | 65 => self.process_aim_weapon(tp, o, sv, w),
            14 => { self.process_wheel_cam(tp, o, sv, w); },
            15 => self.process_fixed(tp, o, sv, w),
            35 => self.process_special_fixed_for_syphon(tp, f32::from_bits(o), f32::from_bits(sv), f32::from_bits(w)),
            16 => self.process_1st_person(tp, o, sv, w),
            17 => self.process_fly_by(tp, f32::from_bits(o), f32::from_bits(sv), f32::from_bits(w)),
            29 => {
                self.process_peds_dead_baby();
                PLAYER_IS_IN_GARAGE.set(0);
                JUST_CAME_OUT_OF_GARAGE.set(0);
            }
            48 => self.process_cam_two_player(),
            49 => self.process_cam_two_player_in_car_and_shooting(),
            50 => self.process_cam_two_player_separate_cars(),
            54 => self.process_cam_two_player_separate_cars_top_down(),
            44 => self.process_editor(tp, o, sv, w),
            39..=43 | 52 => self.process_1rst_person_ped_on_pc(tp, o, sv, w),
            32 => {
                self.process_arrest_cam_one();
            }
            47 => self.process_attached_cam(),
            56 => {
                self.process_dw_heli_chase_cam(0);
            }
            57 => {
                self.process_dw_cam_man_cam(0);
            }
            58 => {
                self.process_dw_birdy_cam(0);
            }
            59 => {
                self.process_dw_plane_spotter_cam(0);
            }
            60 | 61 => THE_CAMERA_USE_NEAR_CLIP_SCRIPT.set(0),
            62 => {
                self.process_dw_plane_cam1(0);
            }
            63 => {
                self.process_dw_plane_cam2(0);
            }
            64 => {
                self.process_dw_plane_cam3(0);
            }
            33 => {}
            _ => {
                for (o, v) in [
                    (0x19C, [0u32, 0, 0]),
                    (0x190, [0, 0x3F80_0000, 0]),
                    (0x1B4, [0, 0, 0x3F80_0000]),
                ] {
                    for (i, d) in v.iter().enumerate() {
                        wr::<u32>(self.ptr(), o + 4 * i as isize, *d);
                    }
                }
            }
        }
        // 7. true alpha / beta, speeds
        let mode = self.mode().read() as i16;
        if !(0x38..=0x40).contains(&mode) {
            DW_LAST_MODE.set(-1);
        }
        CAMERA_MODE.set(i32::from(mode));
        let src = self.source();
        let fudge = self.target_coors_for_fudge_inter();
        let d = |i: isize| f32_of(x(rd::<f32>(src.ptr(), 4 * i)).fsub_m(rd::<f32>(fudge.ptr(), 4 * i)));
        let (dx, dy, dz) = (d(0), d(1), d(2));
        let beta = get_atan_of_xy_bits(f32::from_bits(dx.to_bits()), f32::from_bits(dy.to_bits())) as f32;
        self.true_beta().write(beta);
        let h = f32_of(x(dy).fmul_m(dy).fadd(x(dx).fmul_m(dx)).fsqrt());
        let alpha = get_atan_of_xy_bits(f32::from_bits(h.to_bits()), f32::from_bits(dz.to_bits())) as f32;
        self.true_alpha().write(alpha);
        stack_footprint(&[
            (-0x7C, Fp::Val(svw)),
            (-0x78, Fp::Val(orientation)),
            (-0x80, Fp::Esi),
            (-0x84, Fp::Edi),
            (-0x88, Fp::Ebx),
            (-0x8C, Fp::Ebp),
        ]);
        if g::<u8>(TRANSITION_STATE).read() == 0 {
            let a = |o: u32| Fp::Val(self.ptr().addr() as u32 + o);
            stack_footprint(&[
                (-0x90, a(0xB4)),
                (-0x94, a(0xA0)),
                (-0x98, a(0xA4)),
                (-0x9C, a(0x1B4)),
                (-0xA0, a(0x148)),
                (-0xA4, a(0x19C)),
                (-0xA8, Fp::Val(0x527DB4)),
            ]);
            self.keep_track_of_the_speed(src.into(), fudge.into(), self.up().into(), self.true_alpha().ptr().cast(), self.true_beta().ptr().cast(), self.fov().ptr().cast());
        }
        // 8. look processors
        for i in 0..3 {
            wr::<u32>(self.ptr(), 0x1A8 + 4 * i, rd::<u32>(src.ptr(), 4 * i));
        }
        self.looking_right().write(false);
        self.looking_left().write(false);
        self.looking_behind().write(false);
        if CAMS_ABS + 0x238 * u32::from(CAMERA_ACTIVE_CAM.get()) == self.ptr().addr() as u32 {
            match CAMERA_DIRECTION.get() {
                0 => {
                    self.look_behind();
                }
                1 => {
                    self.look_right(0);
                }
                2 => {
                    self.look_right(1);
                }
                _ => {}
            }
            self.direction_was_looking().write(g::<u32>(G_CAMERA_DIRECTION).read());
        }
        // 9. script overrides
        if FOV_LERP_PROCESSED.get() != 0 {
            self.fov().write(f32::from_bits(FOV_NEW.get()));
            FOV_LERP_PROCESSED.set(0);
        }
        if VEC_MOVE_LINEAR_PROCESSED.get() != 0 {
            for i in 0..3 {
                wr::<u32>(src.ptr(), 4 * i as isize, g::<u32>(VEC_MOVE_LINEAR + 4 * i).read());
            }
            VEC_MOVE_LINEAR_PROCESSED.set(0);
        }
        if VEC_TRACK_LINEAR_PROCESSED.get() != 0 {
            let front = self.front();
            for i in 0..3 {
                let v =
                    f32_of(x(g::<f32>(VEC_TRACK_LINEAR + 4 * i).read()).fsub_m(rd::<f32>(src.ptr(), 4 * i as isize)));
                wr::<f32>(front.ptr(), 4 * i as isize, v);
            }
            vector_normalise(front.ptr().cast::<[f32;3]>());
            self.get_vectors_ready_for_rw();
            VEC_TRACK_LINEAR_PROCESSED.set(0);
        }
    }
}

/// `CCam::Process` step 3 for a vehicle target: target point, orientation, the 2D-normalised heading
/// against the move speed, speed variation, and the directly-behind flag.
fn process_vehicle_target(
    this: GPtr<u8>,
    slot: GPtr<u8>,
    tgt: &mut [u32; 3],
    orientation: &mut u32,
    svw: &mut u32,
) {
    let ent = || slot.cast::<GPtr<u8>>().read();
    let p = entity_pos(ent());
    for (i, d) in tgt.iter_mut().enumerate() {
        *d = rd::<u32>(p, 4 * i as isize);
    }
    *orientation = target_orientation(slot);
    let mut f = v3();
    f[0] = rd::<u32>(entity_matrix(ent()), 0x10);
    f[1] = rd::<u32>(entity_matrix(ent()), 0x14);
    vector_normalise(GPtr::<u8>::cast::<[f32;3]>(vp(&mut f)));
    let (fx, fy) = (f32::from_bits(f[0]), f32::from_bits(f[1]));
    let l = x(fy).fmul_m(fy).fadd(x(fx).fmul_m(fx)).fsqrt();
    // fcom 0.0; test ah, 0x44; jnp: skip only when exactly 0
    if l.fcom(x(0.0)).test_parity(0x44) {
        let inv = l.fdivr_m(1.0);
        f[0] = f32_of(x(fx).fmul(inv)).to_bits();
        f[1] = f32_of(inv.fmul_m(fy)).to_bits();
    }
    let veh = ent();
    let a = x(f32::from_bits(f[0])).fmul_m(rd::<f32>(veh, 0x44));
    let b = x(f32::from_bits(f[1])).fmul_m(rd::<f32>(veh, 0x48));
    let positive = !b.fadd(a).fcom(x(0.0)).test_any(0x41);
    let sp = b.fmul(b).fadd(a.fmul(a)).fsqrt();
    *svw = if positive {
        let v = sp.fmul_m(TEN_NINTHS.get());
        if x(1.0).fcom(v).test_parity(0x5) {
            f32_of(v).to_bits()
        } else {
            0x3F80_0000
        }
    } else {
        let v = sp.fmul_m(FIVE_NINTHS.get());
        let h = HALF.get();
        let m = if x(h).fcom(v).test_parity(0x5) { v } else { x(h) };
        f32_of(m.fchs()).to_bits()
    };
    let sv = x(f32::from_bits(*svw))
        .fmul_m(F32_0_10500002.get())
        .fadd(x(rd::<f32>(this, 0xD4)).fmul_m(ZERO_POINT_EIGHT_NINE_FIVE.get()));
    wr::<f32>(this, 0xD4, f32_of(sv));
    if rd::<i32>(this, 0x28) != 3 {
        let skip = pad_look_behind_for_car(get_pad(0)) != 0
            && pad_look_left(get_pad(0)) == 0
            && pad_look_right(get_pad(0)) == 0;
        if !skip {
            CAM_DIRECTLY_BEHIND.set(1);
        }
    }
}

/// `CCam::Process` step 3 for the player ped: the (climb-adjusted) position, smoothed through the
/// statics `sPedPos` / `sPedVel` when it moved by at most 3 units, the time step is >= 0.2 and no
/// mouse / directly-behind / in-front camera is active. Writes `tgt.x/y` and returns `tgt.z`.
fn process_player_target(this: GPtr<u8>, tgt: &mut [u32; 3]) -> u32 {
    let mut pv = v3();
    let pos = entity_pos(find_player_ped(-1));
    for (i, d) in pv.iter_mut().enumerate() {
        *d = rd::<u32>(pos, 4 * i as isize);
    }
    let pp = vp(&mut pv);
    let intel = |p: GPtr<u8>| rd::<GPtr<u8>>(p, 0x47C);
    if !get_task_climb(intel(find_player_ped(-1))).is_null() {
        let i = intel(find_player_ped(-1));
        let ped = find_player_ped(-1);
        let task = get_task_climb(i);
        climb_get_camera_target_pos(task, ped, pp);
    }
    let spos = S_PED_POS.ptr();
    let svel = S_PED_VEL.ptr();
    let pf = |i: usize| f32::from_bits(pv[i]);
    let dx = x(rd::<f32>(spos, 0)).fsub_m(pf(0));
    let dy = x(rd::<f32>(spos, 4)).fsub_m(pf(1));
    let dz = x(rd::<f32>(spos, 8)).fsub_m(pf(2));
    let d2 = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx));
    let ts_bits = g::<u32>(TIME_STEP).read();
    let ts = f32::from_bits(ts_bits);
    let smooth = d2.fcom(x(g::<f32>(0x85EED4).read())).test_any(0x41)
        && x(ts).fcom(x(ONE_FIFTH.get())).test_parity(0x5)
        && Cam::from(this).using_3rd_person_mouse_cam() == 0
        && CAM_DIRECTLY_BEHIND.get() == 0
        && CAM_DIRECTLY_IN_FRONT.get() == 0;
    let (nx, ny, nz, vel): (u32, u32, u32, [u32; 3]);
    if !smooth {
        (nx, ny, nz, vel) = (pv[0], pv[1], pv[2], [0, 0, 0]);
    } else if !get_task_fighting(intel(find_player_ped(-1))).is_null() && rd::<i16>(this, 0xC) == 0x35 {
        let p = f32_of(X87::from_f64_exact(sa_core::orig::x87_binary(
            CI_POW,
            f64::from(SMOOTH_FIGHT.get()),
            f64::from(ts),
        )));
        let (mut t1, mut t2, mut t3) = (v3(), v3(), v3());
        let one_minus = f32_of(x(1.0).fsub_m(p));
        vec_s_mul(vp(&mut t1), f32::from_bits(one_minus.to_bits()), pp);
        vec_s_mul(vp(&mut t2), f32::from_bits(p.to_bits()), spos);
        let r = vec_add(vp(&mut t3), vp(&mut t2), vp(&mut t1));
        (nx, ny, nz, vel) = (rd::<u32>(r, 0), rd::<u32>(r, 4), rd::<u32>(r, 8), [0, 0, 0]);
    } else {
        let pw = |base: usize| {
            X87::from_f64_exact(sa_core::orig::x87_binary(
                CI_POW,
                f64::from(g::<f32>(base).read()),
                f64::from(ts),
            ))
        };
        let a = f32_of(pw(SMOOTH_POS).fsubr_m(1.0));
        let b = f32_of(pw(SMOOTH_VEL).fsubr_m(1.0));
        let (mut t50, mut t44, mut t5c, mut t68, mut t74, mut t80) = (v3(), v3(), v3(), v3(), v3(), v3());
        vec_mul_s(vp(&mut t50), svel, f32::from_bits(ts_bits));
        let pred = vec_add(vp(&mut t44), spos, vp(&mut t50));
        let r = vec_s_mul(vp(&mut t5c), f32::from_bits(f32_of(x(1.0).fsub_m(a)).to_bits()), pred);
        let ap = vec_s_mul(vp(&mut t68), f32::from_bits(a.to_bits()), pp);
        let nn = vec_add(vp(&mut t74), ap, r);
        let (n0, n1) = (rd::<u32>(nn, 0), rd::<u32>(nn, 4));
        let mut dd = v3();
        dd[0] = f32_of(x(f32::from_bits(n0)).fsub_m(rd::<f32>(spos, 0))).to_bits();
        dd[1] = f32_of(x(f32::from_bits(n1)).fsub_m(rd::<f32>(spos, 4))).to_bits();
        dd[2] = f32_of(x(pf(2)).fsub_m(rd::<f32>(spos, 8))).to_bits();
        let vb = vec_s_mul(vp(&mut t74), f32::from_bits(f32_of(x(1.0).fsub_m(b)).to_bits()), svel);
        let mx = max_f(f32::from_bits(0x3F80_0000), f32::from_bits(ts_bits)).to_f64() as f32;
        let bd = vec_s_mul(vp(&mut t68), f32::from_bits(b.to_bits()), vp(&mut dd));
        let q = vec_div_s(vp(&mut t5c), bd, f32::from_bits(mx.to_bits()));
        let v = Vector::from(vec_add(vp(&mut t80), q, vb));
        (nx, ny, nz, vel) = (n0, n1, pv[2], [v.x().read().to_bits(), v.y().read().to_bits(), 0]);
    }
    tgt[0] = nx;
    tgt[1] = ny;
    g::<[u32; 3]>(S_PED_POS.addr() as usize).write([nx, ny, nz]);
    g::<[u32; 3]>(S_PED_VEL.addr() as usize).write(vel);
    nz
}
pub use sa_world::bindings::entity_clean_up_old_reference as clean_up_old_reference;
pub use sa_core::bindings::world_get_is_line_of_sight_clear as get_is_line_of_sight_clear;

/// `CIdleCam::SetTarget(CEntity*)` (0x50A280, `ret 4`). The entry `jmp 0x403961` is a protection
/// fragment that loads `eax = [rol([0x156077C], [0x5E4224] & 31)]` = `[0xB7CB84]`
/// (`CTimer::m_snTimeInMilliseconds`, for the `+ 2^32` sign test) and jumps back. The previous look-at
/// point (+4) becomes the old target's (+0x18) or `cam.source + cam.front` of the active cam (+0x98;
/// f32 per axis); the target reference (+0) moves to `e` (or is cleared); +0x10 and +0x34 = now (f32),
/// +0x54 = 0, +0x79 = 0.
///
/// Not hooked: the protection code reads its entry bytes as data (`sbb ebx, [0x50A281]` at 0x4039BB,
/// sa-hook `every_hook_installs_on_the_exe`); callers reach it through `orig!` (original body).
#[cfg_attr(sa_phase_a, allow(dead_code))]
pub fn idle_cam_set_target(this: IdleCam, e: GPtr<u8>) {
    let now = time_ms_f32();
    let old = this.target().get();
    if !old.is_null() {
        for i in 0..3 {
            wr::<u32>(this.ptr(), 4 + 4 * i, rd::<u32>(this.ptr(), 0x18 + 4 * i));
        }
    } else {
        let cam = this.cam().get();
        for i in 0..3 {
            let v = f32_of(x(rd::<f32>(cam.ptr(), 0x19C + 4 * i)).fadd_m(rd::<f32>(cam.ptr(), 0x190 + 4 * i)));
            wr::<f32>(this.ptr(), 4 + 4 * i, v);
        }
    }
    if !e.is_null() {
        if !old.is_null() {
            clean_up_old_reference(old.ptr().into(), this.ptr().cast::<u8>());
        }
        this.target().set(e.into());
        register_reference(e.into(), this.ptr());
    } else if !old.is_null() {
        clean_up_old_reference(old.ptr().into(), this.ptr().cast::<u8>());
        this.target().write(None);
    }
    this.time_slerp_started().write(now);
    this.time_last_target_selected().write(now);
    this.target_los_counter().write(0);
    this.has_zoomed_in().write(false);
}

#[hook]
impl IdleCam {
    /// 0 without a target, 1 for the player ped; otherwise the distance from the active cam's source to the
    /// look-at point must lie in [+0x44, +0x4C] (`test ah, 5; jp` / `test ah, 0x41; je`), then 1 when +0x24
    /// < 1.0 (or unordered) or the line of sight is clear (`pIgnoreEntity` = the target), else the blocked
    /// counter +0x54 is incremented and the old value compared with +0x50 (`jg` -> 0).
    #[hook(addr = 0x517770, conv = thiscall, name = "CIdleCam::IsTargetValid", expect = "83 EC 0C 53 8B 5C 24 14", this = "CIdleCam")]
    pub fn is_target_valid(self, e: GPtr<u8>) -> u8 {
        if e.is_null() {
            return 0;
        }
        if e == find_player_ped(-1) {
            return 1;
        }
        let mut p = v3();
        self.get_look_at_position_on_target(e, vp(&mut p));
        let src = self.cam().get().source();
        let d = |i: usize| x(rd::<f32>(src.ptr(), 4 * i as isize)).fsub_m(f32::from_bits(p[i]));
        let (dx, dy, dz) = (d(0), d(1), d(2));
        let dist = dz.fmul(dz).fadd(dy.fmul(dy)).fadd(dx.fmul(dx)).fsqrt();
        if !dist.fcom(x(self.dist_too_close().read())).test_parity(0x5) {
            return 0;
        }
        if !dist.fcom(x(self.dist_too_far().read())).test_any(0x41) {
            return 0;
        }
        if x(self.slerp_time().read()).fcom(x(1.0)).test_any(0x1) {
            return 1;
        }
        let saved = g::<u32>(IGNORE_ENTITY).read();
        g::<GPtr<u8>>(IGNORE_ENTITY).write(e);
        let clear = get_is_line_of_sight_clear(src.ptr(), vp(&mut p), 1, 0, 0, 1, 0, 0, 1);
        g::<u32>(IGNORE_ENTITY).write(saved);
        if clear != 0 {
            return 1;
        }
        let n = self.target_los_counter().read();
        self.target_los_counter().write(n.wrapping_add(1));
        if n > self.target_los_framesto_reject().read() { 0 } else { 1 }
    }
}

/// This module's registrations.
pub const HOOKS: &[HookReg] = &[
    HOOK_CONVERT_PED_NODE_2_BONE_TAG,
    HOOK_ROUND_DECIMALS,
    HOOK_ROUND_VECTOR_DECIMALS,
    HOOK_HELI_CHASE_SETTINGS_INIT,
    HOOK_CAM_ENTRY_CTOR,
    HOOK_CAM_PATH_SPLINES_CTOR,
    HOOK_CULL_ZONE_CENTRE,
    HOOK_CAMERA_CAMERA_DTOR,
    HOOK_CAMERA_SCALAR_DELETING_DTOR,
    HOOK_DTOR_G_HAND_SHAKER,
    HOOK_DTOR_PRE_MIRROR_MAT,
    HOOK_DTOR_G_B6FEC0,
    HOOK_DTOR_THE_CAMERA,
    HOOK_CAM_PROCESS_FIXED,
    HOOK_CAM_GET_BOAT_LOOK_LR_BEHIND_CAM_HEIGHT,
    HOOK_ENTER_CAR_CAMERA_STICK_MODIFIER,
    HOOK_IDLE_CAM_PROCESS,
    HOOK_IDLE_CAM_RUN,
    HOOK_CAMERA_DRAW_BORDERS_FOR_WIDE_SCREEN,
    HOOK_IDLE_CAM_IS_TARGET_VALID,
    HOOK_CAM_PROCESS,
];

/// This module's globals (none).
pub const GLOBALS: &[GlobalDesc] = &[];

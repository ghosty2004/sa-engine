//! Platform-independent rules of the local player's remaining behaviour: world bounds, drunk handling, camera
//! RPC arguments, spectating targets and ClientCheck replies. The game side is in `behaviourclient.rs`.
//!
//! Spec: docs/re/subsystems/player-state.md (RPCs 17, 33, 35, 81, 82, 90, 158), remote-players-sync.md (124, 126,
//! 127, 212), session-misc.md ("103 ClientCheck"); measurements in docs/phase3/m8b-notes.md and trace-notes.md.
//! samp.dll addresses here are build B where only B was read (table: docs/re/addresses/behaviour.md).

/// World bounds set by RPC 17; ±20000 means no bounds (the InitGame default).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub max_x: f32,
    pub min_x: f32,
    pub max_y: f32,
    pub min_y: f32,
}

impl Default for Bounds {
    fn default() -> Self {
        Self { max_x: 20000.0, min_x: -20000.0, max_y: 20000.0, min_y: -20000.0 }
    }
}

/// Text, time and style of the out-of-bounds message (shown with `CMessages::AddBigMessage`).
/// The misspelling is samp's.
pub const BOUNDS_TEXT: &str = "Stay within the ~r~world boundries";
pub const BOUNDS_TEXT_MS: u32 = 1000;
pub const BOUNDS_TEXT_STYLE: u32 = 5;

/// Push-back of an entity outside the bounds: the new move speed and the new matrix z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PushBack {
    pub speed: [f32; 3],
    pub z: f32,
}

/// The entity is outside the bounds (x > maxX, x < minX, y > maxY or y < minY). Mirrors samp.dll B 0x1009F5F0.
pub fn outside(pos: [f32; 3], b: &Bounds) -> bool {
    pos[0] > b.max_x || pos[0] < b.min_x || pos[1] > b.max_y || pos[1] < b.min_y
}

/// Strict compares in the order x > maxX, x < minX, y > maxY, y < minY. A non-zero speed on that axis becomes
/// ∓0.2 towards the inside and speed z 0.1; the matrix is re-set with z + 0.04 in every case.
/// Mirrors samp.dll B 0x1009F450.
pub fn push_back(pos: [f32; 3], speed: [f32; 3], b: &Bounds) -> Option<PushBack> {
    let mut s = speed;
    let (axis, sign) = if pos[0] > b.max_x {
        (0, -1.0)
    } else if pos[0] < b.min_x {
        (0, 1.0)
    } else if pos[1] > b.max_y {
        (1, -1.0)
    } else if pos[1] < b.min_y {
        (1, 1.0)
    } else {
        return None;
    };
    if s[axis] != 0.0 {
        s[axis] = 0.2 * sign;
        s[2] = 0.1;
    }
    Some(PushBack { speed: s, z: pos[2] + 0.04 })
}

/// Drunk level above which the effects run.
pub const DRUNK_THRESHOLD: i32 = 2000;
/// The wobble is applied at most once per this many ms (strictly more must have elapsed).
pub const DRUNK_WOBBLE_MS: u32 = 200;

/// `SET_PLAYER_DRUNKENNESS` value for a level above the threshold: `ftol(level · 0.02)` in single precision
/// (GTA's D3D device leaves the x87 FPU at 24-bit precision, so 2100 gives 42, not 41), clamped: > 250 → 250,
/// < 5 → 0.
pub fn drunk_value(level: i32) -> i32 {
    let v = crate::anims::ftol(level as f32 * 0.02f32);
    if v > 250 {
        250
    } else if v < 5 {
        0
    } else {
        v
    }
}

/// Steering wobble added to the vehicle's turn speed z: with `r = rand() % 40`, nothing below 20, positive above
/// 30, negative otherwise; magnitude 0.012, or 0.015 from level 5000 on.
pub fn drunk_wobble(rand: i32, level: i32) -> f32 {
    let r = rand % 40;
    if r < 20 {
        return 0.0;
    }
    let m = if level >= 5000 { 0.015 } else { 0.012 };
    if r > 30 { m } else { -m }
}

/// The wobble applies only while the vehicle moves faster than 0.05 on x or y.
pub fn drunk_moving(speed: [f32; 3]) -> bool {
    speed[0].abs() > 0.05 || speed[1].abs() > 0.05
}

/// samp's drunk handling (RPC 35 sets the level): every alive frame above [`DRUNK_THRESHOLD`] the player's
/// drunkenness follows the level ([`drunk_value`]) and a driver's vehicle wobbles; the level counts down by one a
/// frame. Mirrors samp.dll B 0x100ADE00.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Drunk {
    /// The level (RPC 35, the 205 stats packet).
    pub level: i32,
    rand: MsvcRand,
    /// The tick count of the last wobble decision (0 = never).
    wobble_tick: u32,
}

/// What one drunk frame asks of the game.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DrunkStep {
    /// `SET_PLAYER_DRUNKENNESS` value.
    pub drunkenness: i32,
    /// Added to the driven vehicle's turn speed z.
    pub wobble: Option<f32>,
}

impl Drunk {
    /// One alive frame at tick count `now_ms`; `driving` is the move speed of the vehicle the player drives (none
    /// on foot or as a passenger). The wobble is decided at most every [`DRUNK_WOBBLE_MS`], and applied only while
    /// the vehicle moves ([`drunk_moving`]).
    pub fn tick(&mut self, now_ms: u32, driving: Option<[f32; 3]>) -> DrunkStep {
        if self.level <= DRUNK_THRESHOLD {
            if self.level > 0 {
                self.level -= 1;
            }
            return DrunkStep { drunkenness: 0, wobble: None };
        }
        let drunkenness = drunk_value(self.level);
        let mut wobble = None;
        if let Some(speed) = driving
            && (self.wobble_tick == 0 || now_ms.wrapping_sub(self.wobble_tick) > DRUNK_WOBBLE_MS)
        {
            let w = drunk_wobble(self.rand.next_rand(), self.level);
            if drunk_moving(speed) {
                wobble = Some(w);
            }
            self.wobble_tick = now_ms;
        }
        self.level -= 1;
        DrunkStep { drunkenness, wobble }
    }

    /// Not spawned: a positive level drops to 0 and the frame runs once (drunkenness 0).
    pub fn not_spawned(&mut self) -> Option<DrunkStep> {
        if self.level <= 0 {
            return None;
        }
        self.level = 0;
        Some(self.tick(0, None))
    }
}

/// MSVC CRT `rand()` as linked statically into samp.dll: per-thread seed, initially 1. Mirrors samp.dll B 0x100CB096.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MsvcRand(pub u32);

impl Default for MsvcRand {
    fn default() -> Self {
        Self(1)
    }
}

impl MsvcRand {
    pub fn next_rand(&mut self) -> i32 {
        self.0 = self.0.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        ((self.0 >> 16) & 0x7FFF) as i32
    }
}

/// Cut argument of RPC 158 / 82: 0 or > 2 becomes 2 (jump cut).
pub fn camera_cut(cut: u8) -> u8 {
    if cut == 0 || cut > 2 { 2 } else { cut }
}

/// samp's coordinate validator: −20000 < x, y < 20000 and −10000 < z < 100000. Mirrors samp.dll B 0x100B4B60.
pub fn valid_position(p: [f32; 3]) -> bool {
    p[0] > -20000.0 && p[0] < 20000.0 && p[1] > -20000.0 && p[1] < 20000.0 && p[2] > -10000.0 && p[2] < 100000.0
}

/// The spectated target (RPC 126 player, RPC 127 vehicle).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpecTarget {
    #[default]
    None,
    Player(u16),
    Vehicle(u16),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spectate {
    pub on: bool,
    pub target: SpecTarget,
    pub applied: bool,
    /// GTA camera mode for the target (4/14/15 for players, 3/14/15 for vehicles).
    pub mode: u8,
}

impl Spectate {
    /// RPC 124. Returns true when the spawn routine has to run (leaving spectator mode while spectating).
    /// Mirrors samp.dll B 0x100041A0.
    pub fn toggle(&mut self, enable: bool) -> bool {
        let spawn = self.on && !enable;
        *self = Spectate { on: enable, target: SpecTarget::None, applied: false, mode: self.mode };
        spawn
    }

    /// RPC 126: id < 1004 of a player in use whose state is neither 0 nor wasted (`spectatable`).
    /// Mirrors samp.dll B 0x10004260.
    pub fn player(&mut self, id: u16, mode: u8, spectatable: impl FnOnce(u16) -> bool) {
        self.mode = mode;
        if id < 1004 && spectatable(id) {
            self.target = SpecTarget::Player(id);
            self.applied = false;
        }
    }

    /// RPC 127: id < 2000 of an existing vehicle. Mirrors samp.dll B 0x10004210.
    pub fn vehicle(&mut self, id: u16, mode: u8, exists: impl FnOnce(u16) -> bool) {
        self.mode = mode;
        if id < 2000 && exists(id) {
            self.target = SpecTarget::Vehicle(id);
            self.applied = false;
        }
    }
}

/// Camera of the "no target" spectator view: fixed at (50, 50, 50) looking at (60, 60, 50), jump cut.
pub const SPEC_NO_TARGET_POS: [f32; 3] = [50.0, 50.0, 50.0];
pub const SPEC_NO_TARGET_LOOK: [f32; 3] = [60.0, 60.0, 50.0];
/// The local ped is parked this far above the camera every spectator tick.
pub const SPEC_PED_ABOVE: f32 = 20.0;
/// Its health is forced to this every spectator tick.
pub const SPEC_PED_HEALTH: f32 = 100.0;
/// Spectating from a vehicle first warps the ped out of it (`WARP_CHAR_FROM_CAR_TO_COORD`) to here.
pub const SPEC_WARP_OUT: [f32; 3] = [0.0, 0.0, 10.0];

/// ClientCheck (RPC 103): requests outside these limits get no reply.
pub fn client_check_in_limits(offset: u16, count: u16) -> bool {
    offset <= 0x100 && (2..=0x100).contains(&count)
}

/// ClientCheck checksum: the XOR of every byte masked with 0xCC. The handler applies it to `count` bytes of the
/// client's own process memory (types 5, 0x45, 0x46, 0x47). Mirrors samp.dll 0x1000EA80.
pub fn client_check_sum(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0, |acc, b| acc ^ (b & 0xCC))
}

/// Type 5: the address must lie in [0x400000, 0x856E00] (gta_sa.exe's image), else no reply.
pub fn client_check_exe_range(arg: u32) -> bool {
    (0x40_0000..=0x85_6E00).contains(&arg)
}

/// Type 0x45: the offset into the client's own module must be ≤ 800000, else no reply.
pub const CLIENT_CHECK_MODULE_LIMIT: u32 = 800_000;

/// Type 0x47: `HAS_MODEL_LOADED` is polled this many times, 1 ms apart, after the request.
pub const CLIENT_CHECK_LOAD_POLLS: u32 = 1000;

/// Type 0x48 reply argument: samp's QueryPerformanceCounter clock in ms, low 28 bits, with 0x30000000 set.
pub fn client_check_time_arg(ms: u64) -> u32 {
    (ms as u32 & 0x0FFF_FFFF) | 0x3000_0000
}

/// RPC 89's moves argument of `GIVE_MELEE_ATTACK_TO_CHAR`. Mirrors samp.dll B 0x100AE0E0.
pub const FIGHTING_STYLE_MOVES: u8 = 6;

/// RPC 82: the cut argument of the camera move, or `None` when the move is ignored (a time <= 0). Mirrors samp.dll
/// B 0x1001A0A0.
pub fn interpolation_cut(time_ms: i32, cut: u8) -> Option<u8> {
    (time_ms > 0).then(|| camera_cut(cut))
}

/// RPC 13: the height above the ground the player is put at.
pub const FIND_Z_ABOVE: f32 = 1.5;

/// RPC 33: the shop name up to its NUL, and whether the game loads that shop (names of at most 8 characters, the
/// empty one included). Mirrors samp.dll B 0x10017E00.
pub fn shop_name(raw: &[u8]) -> (&[u8], bool) {
    let name = &raw[..raw.iter().position(|&b| b == 0).unwrap_or(raw.len())];
    (name, name.len() <= 8)
}

/// RPC 111's debug chat line. Mirrors samp.dll B 0x10018A70.
pub fn widescreen_line(on: u8) -> String {
    format!("Widescreen = {on}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outside_is_strict() {
        let b = Bounds { max_x: 1720.0, min_x: 1680.0, max_y: -2580.0, min_y: -2620.0 };
        assert!(!outside([1720.0, -2600.0, 0.0], &b));
        assert!(outside([1720.01, -2600.0, 0.0], &b));
        assert!(outside([1679.9, -2600.0, 0.0], &b));
        assert!(outside([1700.0, -2579.9, 0.0], &b));
        assert!(outside([1700.0, -2620.1, 0.0], &b));
        assert!(!outside([1700.0, -2620.0, 0.0], &b));
    }

    #[test]
    fn push_back_cases() {
        let b = Bounds { max_x: 10.0, min_x: -10.0, max_y: 10.0, min_y: -10.0 };
        assert_eq!(push_back([0.0, 0.0, 5.0], [1.0, 1.0, 0.0], &b), None);
        assert_eq!(push_back([10.0, 0.0, 5.0], [1.0, 1.0, 0.0], &b), None, "strict compare");
        let p = push_back([11.0, 20.0, 5.0], [0.3, 0.5, -0.1], &b).unwrap();
        assert_eq!(p.speed, [-0.2, 0.5, 0.1], "x is tested first");
        assert_eq!(p.z, 5.04);
        let p = push_back([-11.0, 0.0, 5.0], [0.0, 0.5, -0.1], &b).unwrap();
        assert_eq!(p.speed, [0.0, 0.5, -0.1], "zero speed on the axis: unchanged");
        let p = push_back([0.0, -11.0, 1.0], [0.0, -0.5, 0.0], &b).unwrap();
        assert_eq!(p.speed, [0.0, 0.2, 0.1]);
        let p = push_back([0.0, 11.0, 1.0], [0.0, 0.5, 0.0], &b).unwrap();
        assert_eq!(p.speed, [0.0, -0.2, 0.1]);
    }

    #[test]
    fn drunk_values_match_the_measurements() {
        assert_eq!(drunk_value(5000), 100);
        assert_eq!(drunk_value(2100), 42);
        assert_eq!(drunk_value(4999), 99);
        assert_eq!(drunk_value(50000), 250);
        assert_eq!(drunk_wobble(19, 3000), 0.0);
        assert_eq!(drunk_wobble(31, 3000), 0.012);
        assert_eq!(drunk_wobble(30, 3000), -0.012);
        assert_eq!(drunk_wobble(71, 5000), 0.015);
        assert!(drunk_moving([0.06, 0.0, 0.0]));
        assert!(!drunk_moving([0.05, -0.05, 1.0]));
    }

    #[test]
    fn msvc_rand_sequence() {
        let mut r = MsvcRand::default();
        assert_eq!([r.next_rand(), r.next_rand(), r.next_rand()], [41, 18467, 6334]);
    }

    #[test]
    fn camera_rules() {
        assert_eq!([0, 1, 2, 3].map(camera_cut), [2, 1, 2, 2]);
        assert!(valid_position([0.0, 0.0, 0.0]));
        assert!(!valid_position([20000.0, 0.0, 0.0]));
        assert!(!valid_position([0.0, 0.0, -10000.0]));
    }

    #[test]
    fn drunk_frames() {
        let mut d = Drunk { level: 2001, ..Drunk::default() };
        // above the threshold: the drunkenness follows the level; the first driving frame decides a wobble
        let s = d.tick(500, Some([1.0, 0.0, 0.0]));
        assert_eq!(s.drunkenness, drunk_value(2001));
        assert_eq!(d.level, 2000);
        assert_eq!(d.wobble_tick, 500);
        // at the threshold: drunkenness 0, the level still counts down
        assert_eq!(d.tick(600, None), DrunkStep { drunkenness: 0, wobble: None });
        assert_eq!(d.level, 1999);
        // the wobble waits strictly more than DRUNK_WOBBLE_MS
        let mut d = Drunk { level: 6000, ..Drunk::default() };
        d.tick(1000, Some([0.0; 3]));
        let r = d.rand;
        d.tick(1000 + DRUNK_WOBBLE_MS, Some([1.0, 0.0, 0.0]));
        assert_eq!(d.rand, r);
        assert_eq!(d.not_spawned(), Some(DrunkStep { drunkenness: 0, wobble: None }));
        assert_eq!((d.level, d.not_spawned()), (0, None));
    }

    #[test]
    fn spectate_targets() {
        let mut s = Spectate { mode: 4, ..Spectate::default() };
        assert!(!s.toggle(true));
        s.player(1004, 15, |_| true);
        assert_eq!((s.target, s.mode), (SpecTarget::None, 15));
        s.player(3, 4, |_| true);
        assert_eq!(s.target, SpecTarget::Player(3));
        s.applied = true;
        s.vehicle(2000, 3, |_| true);
        assert_eq!((s.target, s.applied), (SpecTarget::Player(3), true));
        s.vehicle(7, 3, |_| true);
        assert_eq!((s.target, s.applied), (SpecTarget::Vehicle(7), false));
        assert!(s.toggle(false));
        assert_eq!(s, Spectate { mode: 3, ..Spectate::default() });
    }

    #[test]
    fn client_check_rules() {
        assert!(client_check_in_limits(0, 4));
        assert!(!client_check_in_limits(257, 4));
        assert!(!client_check_in_limits(0, 300));
        assert!(!client_check_in_limits(0, 1));
        assert_eq!(client_check_time_arg(0x1234_5678_9ABC), 0x3678_9ABC);
        // Measured on the original: gta_sa.exe's header "MZ\x90\0" (type 5, 0x400000/0/4) gives 0x84.
        assert_eq!(client_check_sum(b"MZ\x90\x00"), 0x84);
        assert_eq!(client_check_sum(&[0x33, 0x33]), 0);
        assert!(client_check_exe_range(0x40_0000) && client_check_exe_range(0x85_6E00));
        assert!(!client_check_exe_range(0x3F_FFFF) && !client_check_exe_range(0x85_6E01));
    }

    #[test]
    fn camera_shop_and_widescreen_rules() {
        assert_eq!(interpolation_cut(0, 1), None);
        assert_eq!(interpolation_cut(3000, 1), Some(1));
        assert_eq!(interpolation_cut(3000, 0), Some(2));
        assert_eq!(shop_name(b"AMMUN1\0junk"), (&b"AMMUN1"[..], true));
        assert_eq!(shop_name(b"TOOLONGNAME"), (&b"TOOLONGNAME"[..], false));
        assert_eq!(shop_name(b""), (&b""[..], true));
        assert_eq!(widescreen_line(1), "Widescreen = 1");
    }
}

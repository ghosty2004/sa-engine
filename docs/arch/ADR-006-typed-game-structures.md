# ADR-006: typed game structures instead of raw offsets

Status: **accepted** (2026-12-05, user; proposed the same day by the main session at the user's request: "the Rust code must read like a story written by
an expert Rust programmer"). ROADMAP task: READ-1. Related: ADR-001 (`GPtr`, `globals!`, `orig!`), ADR-003 (one
definition per concept, layers, gate checks), ADR-005 / PURE-2 (who owns the game's data), STD-3 (64-bit through
pointer compression).

## 1. Problem

The ports reach the game's objects through byte offsets and its globals through raw addresses:

```rust
if at::<u32>(e, 0x474).read() & 0x80_0000 != 0 { return; }
let wanted = rd::<GPtr<u8>>(rd::<GPtr<u8>>(ped, 0x480), 0);
if rd::<i32>(wanted, 0x2C) > 2 && g::<u8>(0xB7CD74).read() == 0 { ... }
```

Measured on master (2026-12-05): about 33,000 `at` / `rd` / `wr` calls with a literal offset in 783 files, plus the
`g::<T>(0x...)` global reads. The code is correct and verified, but a reader has to know the 1.0 US layout by heart:
it does not say what it does. The goal is the same code reading as

```rust
if ped.flags().contains(PedFlags::WAITING_FOR_SCRIPT_BRAIN) { return; }
if ped.player_data().wanted().level() > 2 && !player_in_focus().is_remote() { ... }
```

## 2. Constraints that do not change

- **Memory layout.** The game's memory stays where and how the original has it (ADR-001): phase A runs ports inside
  the original exe, verify-all compares against it, MOD-1 loads ASI mods that read the original offsets, saves keep
  their format, STD-3 keeps 32-bit offsets into an arena. Typed structures are *views* of that memory, never a second
  copy and never a different layout.
- **1:1 bodies.** A port keeps every read, write and call the original makes, in the same order. The rewrite renames;
  it never reorders, merges, caches or skips an access (a cached field would miss a write the original code or a mod
  makes in between).
- **Zero cost.** A typed accessor compiles to the same load or store as `rd::<T>(p, off)`. This is checked, not
  assumed (§6).
- **No references into game memory.** The original code (phase A), other threads of the game and mods write the same
  bytes, so `&` / `&mut` to game objects would be unsound aliasing. Accessors read and write through `GPtr` as today.

## 3. Decision

### 3.1 Where the layouts come from

`catalog/fields.csv` (new, generated, committed): one row per field of every class and struct the ports touch:
class, field (gta-reversed name), Rust name, offset, size, type, bit range for bitfields, array length, source file and
line. `tools/catalog/fields.py` produces it by compiling gta-reversed's headers with clang for the original's ABI
(`-target i686-pc-windows-msvc -fms-extensions`, `-Xclang -fdump-record-layouts`), so offsets, padding, bitfield
packing and base classes are the compiler's, not hand-counted. Checks, all fatal:

- every record size equals the `VALIDATE_SIZE` in `catalog/layouts.csv` (781 sizes) and every `VALIDATE_OFFSET`;
- every literal offset the ports use today on an object of a known class lands on the start of a field of that class
  (or inside an array element / a nested struct): a port reading the middle of a field is either a bug or a union the
  generator has to know about, and is reported.

Fields gta-reversed leaves unnamed (`pad`, `field_4C`) get a name from `catalog/field-names.csv`, a small hand-kept
overrides file (also for flag names and enums), each entry with the evidence for the name (the original function that
uses it). A field nobody can name yet keeps an honest name such as `unknown_0x4c`, never a guess.

### 3.2 What the code sees

For each class, a generated view type in the crate that owns the class (ADR-003 §3.2; the base classes `Placeable`,
`Entity`, `Physical` in the lowest crate that uses them):

```rust
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Ped(GPtr<u8>);

impl Ped {
    pub fn flags(self) -> Field<PedFlags> { self.field(0x46C) }
    pub fn intelligence(self) -> Field<Option<PedIntelligence>> { self.field(0x47C) }
    pub fn player_data(self) -> Field<Option<PlayerPedData>> { self.field(0x480) }
    ...
}

impl Deref for Ped { type Target = Physical; ... }   // single inheritance: ped.position(), ped.matrix()
```

- `Field<T>` (sa-core) is a typed place: `read()`, `write(v)`, `update(|v| ...)`; `Field<Array<T, N>>` indexes; bitfields
  are `Bits<T>` with `get` / `set`; flag words are `bitflags` types (`PedFlags`), enums are Rust enums with an
  `Unknown(n)` arm when the original stores values outside the named set.
- Pointer fields are typed (`Option<Ped>`, `Option<Vehicle>`), so `ped.player_data().read()?.wanted()` chains without a
  cast.
- `repr(transparent)` over `GPtr<u8>`: a view has the ABI of the raw pointer, so `#[hook]` signatures can take `this:
  Ped` without changing a calling convention.
- Globals get the same treatment through ADR-001's `globals!`: `PLAYER_IN_FOCUS`, `THE_CAMERA: Camera`, ... named in
  their owning crate instead of `g::<u8>(0xB7CD74)`. Functions already have names through `orig!` and the bindings.
- Idiomatic Rust throughout (user, 2026-12-05): names of the game's concepts in Rust style (`flags`, `player_data`,
  `move_speed`, `PedFlags::IN_VEHICLE`), never Hungarian or gta-reversed spellings, and no comments that restate a
  field: the generated views carry no per-field doc comments. The mapping to gta-reversed's names, offsets and source
  lines lives in `catalog/fields.csv` (data, not code), where tools and readers who need it look it up.
- **Ported methods are methods of the view** (user, 2026-12-05). A class's member functions are an inherent `impl`
  of its view, in the crate that owns the class (so that crate also holds the view; the bases stay in the lowest
  crate that needs them). A static member is an associated function (`Wanted::set_maximum_wanted_level(n)`); a
  plain C function stays a free function. No extension traits as the normal pattern, no second definition.

```rust
#[hook]
impl Wanted {
    #[hook(addr = 0x562760, conv = thiscall, name = "CWanted::UpdateCrimesQ", expect = "55 56 57 8B F9", this = "CWanted")]
    pub fn update_crimes_q(self) {
        for crime in self.queued_crimes().iter() {
            ...
            self.report_crime_now(ty, crime.coors(), crime.police_dont_really_care().read_raw());
        }
    }
}

wanted.update_crimes_q();               // a caller, as `orig!` calls did: the original or the registered port
```

  `#[hook]` on the `impl` expands each `#[hook(...)]` method into two: `name` keeps the signature and calls the
  original function (phase A: its address; phases B/C: the registered entry, else the port), as an `orig!`
  declaration does, and `name_port` holds the body (the port itself: what the hook entry, calls the original
  inlines, the oracle specs and the bindings' targets use). `self` is `this` (one i686 word, the same calling
  convention); the registration constant is `HOOK_<VIEW>_<METHOD>` at module level, listed in the module's `HOOKS`
  as before. Original methods not ported yet are declared the same way:
  `orig! { impl AePoliceScannerAudioEntity { pub fn add_audio_event(self, ...) = thiscall 0x4E71E0 => unported; } }`.
- A function that must return a view of a higher crate (`FindPlayerPed` returns a `PlayerPed`, owned by sa-ped)
  moves to the owner of that type (`sa_ped::players`); crates below call it through their generated binding, which
  returns the raw pointer and reaches the port through the registry, as any call upwards does. The binding in the
  owner's crate has the port's typed signature (`find_player_wanted(-1) -> Option<Wanted>`), so its callers need no
  `Wanted::from(...)`.

### 3.3 How the code moves over

Subsystem by subsystem, each step a pure refactor:

1. **Signatures.** `this` and pointer arguments get their class type (`fn process_control(this: Ped)`); the catalogue
   knows the class of every `CPed::*` method, and the bindings generator (`tools/gen/bindings.py`) emits typed
   bindings from the same data.
2. **Mechanical rewrite.** `tools/gen/typed_fields.py` (or a `syn`-based tool if text matching is not reliable enough)
   rewrites `at::<T>(x, OFF)` / `rd` / `wr` where `x` has a known class and `OFF` names a field of it, and `g::<T>(ADDR)`
   where `ADDR` is a named global. It never guesses: an access it cannot place is left and listed.
3. **By hand.** The listed leftovers, the readable shapes (`flags().contains(...)` instead of `& 0x80_0000`), local
   names, and the comments that only restated an offset.
4. **Gate.** A new writer-gate step `rawoffsets`: changed lines may not add a literal-offset access or a raw global
   address in a crate already moved (the allow-list only shrinks, like `dupes` and `cfg`).

### 3.4 Order

1. Generator and checks (`fields.py`, `fields.csv`, the overrides file, the generated views in one pilot crate).
2. Pilot: a small, well-understood area end to end (the wanted level / player info / HUD reads), shown to the user
   before anything else moves.
3. Then the subsystems, largest raw-offset count first, as parallel lanes (each lane one crate or a few).
4. Globals in the same pass as the fields of the crate that owns them.

## 4. Options considered

| | A. Typed views over `GPtr` (**chosen**) | B. `#[repr(C)]` structs and `&mut` | C. Idiomatic Rust data (owned structs, `Vec`, no arena) |
|---|---|---|---|
| Layout | unchanged | unchanged | different |
| phase A, verify-all, ASI mods, saves | keep working | keep working | lost |
| Soundness with the original / mods writing | as today | aliasing UB | n/a |
| Readability | names, types, flags | same plus `.field` syntax | best |
| Cost | generator + rewrite, mechanical | same | a rewrite of the game |

C is the end state of a project that no longer needs the original as its oracle; it is a separate decision for after
verification is complete (it gives up 1:1 checking, phase A and ASI mods).

## 5. What it costs

- Generator and checks: 1–2 agent-days. Pilot: 1 day. Subsystems: about 783 files; the mechanical step does most of
  it, the hand step is the long tail; estimated 8–15 agent-days in parallel lanes, verified as it goes.
- Compile time grows a little (generated view types); the views are only for classes the ports touch.

## 6. Verification

- verify-all IDENTICAL 13/13 for every merged step (phase A runs the same ports).
- **Same machine code:** for each moved crate, the release build's disassembly of every port function before and after
  the rewrite is compared (`tools/verify/codegen_same.py`, new); differences are only allowed where the rewrite changed
  the source on purpose (none expected).
- The checks of §3.1 (sizes, offsets, every used offset on a field start).
- writer gate including the new `rawoffsets` step.

## 7. As built: generator, core types, pilot (2026-12-05)

- **`tools/catalog/fields.py`** compiles `StdInc.h` and every header under `source/game_sa` with clang for
  `i686-pc-windows-msvc` (`-fms-extensions`, the host's 32-bit libstdc++, the mingw-w64 Windows headers; missing
  third-party headers stubbed, one header fixed through a VFS overlay, one stale fragment left out, each with its
  reason in the script) and parses `-fdump-record-layouts-complete`. Field sizes the dump does not give (enums,
  typedefs, unnamed types) come from a second TU of `decltype(Class::field)` probes. 882 classes (the 781
  `VALIDATE_SIZE` classes and what they embed or derive from), 7,084 fields; 763 sizes / offsets of
  `catalog/layouts.csv` compared, 0 differ; 32 types are not compiled (local to a `.cpp`). Of 7,711 literal
  offsets the ports use on `this` of a `#[hook(this = ...)]`, 37 do not start a field: hooks whose `this` names
  the base class while the code reads the derived class (CVehicle hooks reading CAutomobile / CHeli fields, CEntity
  hooks reading CObject / CPhysical ones, `CPed` cop hooks reading CCopPed), plus a few reads inside a field. In
  `tools/catalog/run_all.sh` after `layouts.py`; writer gate step `fields` (`--check`).
- **`catalog/field-names.csv`**: Rust names, flag-word types (`@0xOFF` for a flag block without a union member),
  enums (`RustName:cppEnum`) and integer types where the original's code treats a field differently from
  gta-reversed's declaration (the chaos level is compared signed), each with the original function as evidence.
- **sa-core `view`**: `View` (`view!` declares one: `#[repr(transparent)]` over `GPtr<u8>`, `Copy`, `From` both
  ways, `Deref` to the direct base and `From` to every base (`view_upcasts!`), the hook / `orig!` ABI traits),
  `Field<T>` (`read` / `write` / `update`; `bool` over a C++ bool byte with `read_raw` / `write_raw` where the
  original copies the byte; `Option<View>` for a pointer, `get` / `set` for the unchecked forms), `Bits`, `Array`,
  `bitflags` flag words (`flags_value!`), `OrNull` (an `Option<View>` the original dereferences without a test),
  `Global::place` (a global object or array as a view).
- **`tools/gen/views_rs.py`** writes `src/views.rs` for the crates in its `CRATES` table and
  `sa-macros/src/view_types.rs` (`#[hook]` counts a view argument as one i686 stack word). A class lives in the
  lowest crate that uses it and the classes with ported methods in their owning crate: sa-core (vectors, matrix,
  placeable, entity, physical), sa-world (ped, vehicle) and sa-ped (player ped, cop, player info, player data,
  wanted, queued crime, the police scanner's audio classes). The `FindPlayer*` family moved from sa-world's
  `cworld.rs` to `sa_ped::players` with them (§3.2); sa-world keeps `PLAYER_IN_FOCUS` and the player slots.
- **Methods**: `#[hook]` on an `impl` block and `orig! { impl View { ... } }` (§3.2); `tools/gen/bindings.py` names
  a method port through its crate's `views` and gives a binding in the port's crate the port's typed signature;
  `tools/verify/convcheck.py` counts `self` as the `this` word.
- **Named globals cost nothing across crates.** `globals!` declares each `Global` as a `const` (was a `static`):
  another crate reading a `static` descriptor loaded the address from it at run time (two loads through the DLL
  import table in phase A), where the original code and the raw `g::<T>(addr)` had a constant address.
- **`orig!`** converts arguments and results between a binding's `GPtr<u8>` and a port's view (`orig::pass`,
  `From`), so a port takes `this: Wanted` while the generated bindings keep their signatures.
- **Pilot**: `sa-ped` `wanted.rs`, `player_info.rs`, the wanted / player-data part of `player_ped.rs`,
  `player_sprint_results.rs` (as methods of `Wanted`, `PlayerInfo`, `PlayerPedData`, `PlayerPed`), `players.rs`
  (`FindPlayer*`, `players()`, from sa-world's `cworld.rs`); `sa-hud` `DrawWanted`, the
  health / armour / breath bars, `DrawPlayerInfo`'s money and breath reads. 1,226 → 927 raw accesses in those
  files (wanted.rs 147 → 2, player_info.rs 78 → 2, cworld.rs 44 → 7). PURE-2 for the area: seven objects
  (`MAXIMUM_WANTED_LEVEL`, `MAXIMUM_CHAOS_LEVEL`, the sprint threshold and table, the weapon-radius tuning;
  152 bytes) left `sa-image` (`catalog/image-owned.csv`; sa-game fills them from the `globals!` initial values).
- **Same machine code** (`tools/verify/codegen_same.py`): the release phase A build's functions of each moved
  file, before and after, compared instruction by instruction and, where they differ, by their memory accesses and
  calls. See the WORKLOG entry for the result and the reasons of each difference.

## 8. User decisions (2026-12-05)

- Idiomatic Rust names, no explanatory comments on fields (§3.2); the gta-reversed mapping stays in the catalogue.
- The pilot is the wanted level / player info / HUD area (§3.4).
- Ported methods are methods of the view's `impl`, and views live in the crate that owns the class (§3.2):
  `wanted.update_crimes_q()`, not a free function taking `this: Wanted`.

# sa-pack: the engine and a game folder in one executable

`sa-pack` (crate `crates/sa-pack`) makes one file that runs the game: the native `sa-game` engine with a game folder
appended to it. The packed executable needs no `--game DIR`; started without arguments it runs with the default
arguments stored in it (`--window --persistent-documents` unless chosen otherwise).

> [!WARNING]
> A pack built from a GTA San Andreas install holds **Rockstar's files** (and `gta_sa.exe` when the folder has it).
> It is for your own use on your own machine: never share it, upload it or commit it (CLAUDE.md rules). Write packs
> under `target/` (gitignored).

## Use

```sh
make pack GAME=/path/to/gta-sa               # target/pack/sa-gta (builds the engine first)
target/pack/sa-gta                           # window, persistent documents folder
target/pack/sa-gta --window --start-in-world # any sa-game option; arguments replace the stored defaults

cargo run --release -p sa-pack -- build --game DIR -o OUT [--engine FILE | --features LIST] \
    [--exclude PATH]... [--args "ARGS"] [--libs DIR | --no-libs] [--verify]
cargo run --release -p sa-pack -- list OUT   # default arguments and the packed files
```

| option | meaning |
|---|---|
| `--game DIR` | the folder to pack (it must have `models/gta3.img`) |
| `-o OUT` | the executable to write (written to `OUT.partial`, renamed when complete) |
| `--engine FILE` | a built `sa-game` instead of building one (`cargo build --release --target i686-unknown-linux-gnu -p sa-game`) |
| `--features LIST` | features of the engine build (default `mods`); `--no-mods` builds without mod support |
| `--exclude PATH` | leave out a file or folder of DIR (relative, case-insensitive, repeatable), e.g. `--exclude movies` |
| `--args "ARGS"` | default arguments, whitespace separated, no quoting; `--args ""` for none |
| `--libs DIR` | shared libraries to pack (default: `target/play/lib32` when it exists, the 32-bit X11 and xkbcommon libraries `--window` needs); `--no-libs` packs none |
| `--verify` | read every packed file back and compare it with DIR |

`--game DIR` on the packed executable still wins over the packed folder.

## Mods

Mods are never packed: like the original's plug-ins, they are files beside the game that the player adds and
removes. Without `--mods`, the packed executable loads the mod folders in `./mods` (the current folder), else in
`mods` beside the executable; `--mods DIR` still chooses another folder. The resolution mod:

```sh
mods/build.sh                                   # target/mods/resolution/{mod.toml,resolution.wasm,config.toml}
mkdir -p target/pack/mods && cp -r target/mods/resolution target/pack/mods/
target/pack/sa-gta                              # "sa-game: mods from .../target/pack/mods"
```

`config.toml` in the mod's folder chooses the resolution (`"auto"` = the desktop, or `"WIDTHxHEIGHT"`) and full
screen.

## Format

`sa_platform::pack` (one definition of the format, its writer `PackWriter` and its reader `PackFs`):

```text
[sa-game executable]
[file data, back to back, in index order]
[index]   u32 file count, per file: u16 path length, path (UTF-8, '/' separated, as stored),
          u64 absolute offset, u64 length; u32 argument count, per argument: u16 length, argument
          (files under ".sa-pack/lib/" are the packed libraries, not part of the game folder)
[footer]  "SAPACK\0\x01", u64 index offset, u64 index length, u64 payload start   (32 bytes, little-endian)
```

The kernel maps only the ELF's own segments, so the appended data costs nothing at start; `sa-game` reads the footer
of its own file (`std::env::current_exe`) and serves the folder through `PackFs`, a read-only `GameFs` with the
game's case-insensitive paths. Each opened file is a window on the executable, read with `pread` (64-bit offsets, so
packs over 4 GiB work in the 32-bit process). Files are stored, not compressed: the IMG archives are read at random
offsets by the streaming code. The documents folder (settings, saves) stays outside, as with `--game`.

## Libraries

`sa-game` is a 32-bit process, and winit loads `libxkbcommon` (Wayland and X11) and the X11 client libraries at run
time; most 64-bit systems lack the 32-bit copies (without them: `XKBNotFound` on Wayland, "Failed to load one of
xlib's shared libraries" on X11). The pack carries them: on start, the packed `sa-game` writes them once to
`~/.cache/sa-engine/pack-libs/<content key>/` and restarts itself with that folder first on `LD_LIBRARY_PATH` (the
loader reads it only at process start; `SA_PACK_LIBS` marks the restarted process). A failure there is reported and
the run goes on without them.

## Platforms

Linux i686 only: the packer's output is the native `sa-game`. The format is platform-neutral (a PE executable can
carry the same trailing payload), but `sa-game` has no native Windows build yet (ROADMAP `WIN-NATIVE`).
The packed executable still needs the 32-bit system libraries outside the play package's set: libc, libwayland
(Wayland), the Vulkan loader and driver, ALSA with `--features audio`.

## Verification (2026-12-05)

`wine/gta-sa` (414 files, 4.57 GiB) → 4.62 GiB executable, `--verify` clean. The same deterministic run
(`--fixed-step 33 --frames 400 --present-dir`) from the folder and from the pack, the pack run started from `/`:
201 presented frames byte-identical, the same run report (416 ok, 772143 calls served natively).
With the libraries (24 from `target/play/lib32`), on an isolated headless gamescope display: the plain `sa-game
--window` without `LD_LIBRARY_PATH` fails to load xlib's libraries; the packed `sa-gta --window` restarts with the
extracted folder on its search path (`LD_DEBUG=libs`), reaches the main menu and exits cleanly after 25 s.
With mods (`--features mods`, `target/pack/mods/resolution`, started from `/`): "mods from .../target/pack/mods",
the resolution mod loaded, the main menu at the display's 1280x720.

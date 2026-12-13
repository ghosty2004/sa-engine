//! The native backend's entry (ADR-003 §3.1): the command line, the boot from the install folder on disk and
//! the offscreen / windowed run of [`crate::app::Session`] (the web backend is [`super::web`]).

use std::path::PathBuf;

use sa_platform::fs::GameFs;
use sa_platform::native::{NativeFs, cache_dir, documents_dir};
use sa_platform::pack::PackFs;

use crate::app::{
    Args, INIT_FAILED, Session, TEMP_DOCS, boot_with, frame_intervals, frame_time_summary, synthetic_input,
};
use super::{game_window, screen};
use crate::{d3d9, det, native};

pub fn parse_args() -> Result<Args, String> {
    let mut a = Args {
        game: PathBuf::new(),
        frames: None,
        window: false,
        exit_after: None,
        auto_input: false,
        frame_times: None,
        screenshot: None,
        report: None,
        documents: None,
        mods: None,
        image: None,
    };
    let mut system_heap = false;
    // `SA_GAME_PERF=FILE` is `--perf FILE`
    let mut perf: Option<PathBuf> = std::env::var_os("SA_GAME_PERF").filter(|v| !v.is_empty()).map(PathBuf::from);
    // an executable made by sa-pack carries the game folder and, for a start without arguments, its own
    // default arguments (docs/tools/sa-pack.md)
    let packed = PackFs::from_current_exe().map_err(|e| format!("the packed game folder: {e}"))?;
    let mut cli: Vec<String> = std::env::args().skip(1).collect();
    if cli.is_empty()
        && let Some(p) = &packed
    {
        cli = p.args().to_vec();
    }
    let mut it = cli.into_iter();
    while let Some(k) = it.next() {
        let mut val = || it.next().ok_or(format!("{k} needs a value"));
        match k.as_str() {
            "--game" => a.game = PathBuf::from(val()?),
            "--frames" => a.frames = Some(val()?.parse().map_err(|e| format!("--frames: {e}"))?),
            "--window" => a.window = true,
            "--system-heap" => system_heap = true,
            "--exit-after" => a.exit_after = Some(val()?.parse().map_err(|e| format!("--exit-after: {e}"))?),
            "--auto-input" => a.auto_input = true,
            "--frame-times" => a.frame_times = Some(PathBuf::from(val()?)),
            "--perf" => perf = Some(PathBuf::from(val()?)),
            "--screenshot" => a.screenshot = Some(PathBuf::from(val()?)),
            "--report" => a.report = Some(PathBuf::from(val()?)),
            "--present-dir" => d3d9::set_present_dir(PathBuf::from(val()?)),
            "--documents" => a.documents = Some(PathBuf::from(val()?)),
            "--persistent-documents" => a.documents = Some(documents_dir()),
            "--start-in-world" => native::set_start_in_world(),
            "--mods" => a.mods = Some(val()?),
            "--image" => a.image = Some(crate::arena::ImageKind::parse(&val()?)?),
            "--fixed-step" => det::set_fixed_step(val()?.parse().map_err(|e| format!("--fixed-step: {e}"))?),
            "-h" | "--help" => {
                println!(
                    "sa-game [--game DIR] [--frames N] [--report FILE] [--present-dir DIR] [--documents DIR | --persistent-documents] [--start-in-world] [--fixed-step MS] [--frame-times FILE] [--perf FILE] [--mods DIR[,DIR...]] [--image exe|builtin|check] [--window [--exit-after SECONDS] [--auto-input] | --screenshot OUT.png]\n\
                     --game DIR is required unless the executable carries a packed game folder (sa-pack), which a\n\
                     start without arguments runs with the pack's default arguments; without --mods it then loads the\n\
                     mods in ./mods, else in the mods folder beside the executable (builds with --features mods).\n\
                     The user documents folder (settings, saves) is a fresh temporary folder per run unless\n\
                     --documents DIR or --persistent-documents ($XDG_DATA_HOME/sa-engine/documents) is given.\n\
                     --window runs the game in a native window with the window's keyboard and mouse; --auto-input adds\n\
                     the offscreen mode's synthetic input (Enter through the menus, SA_GAME_WALK).\n\
                     --fixed-step MS: deterministic mode (the game clock advances MS per main-loop iteration, streaming\n\
                     reads complete within their iteration; scripted input: SA_GAME_KEYS, SA_GAME_WALK, SA_GAME_MOUSE, SA_GAME_LMB, SA_GAME_POINTER).\n\
                     The game heap comes from the deterministic mode's fixed-address region at 0x18000000 (one heap\n\
                     layout everywhere, in the original's address range); --system-heap uses the C library's allocator\n\
                     instead (its addresses read as huge floats where the game reads stale pointers: not 1:1).\n\
                     --mods DIR[,DIR...] loads the WebAssembly mods in each DIR, in that order (a mod folder with mod.toml, or a\n\
                     folder of them; build with\n\
                     --features mods; docs/mods/getting-started.md).\n\
                     --image: where the arena's initial data comes from: exe (the data sections of DIR/gta_sa.exe, 1.0 US),\n\
                     builtin (the built-in image, no exe read) or check (the built-in image, compared byte for byte with\n\
                     DIR/gta_sa.exe first). Default: exe when DIR has gta_sa.exe, else builtin.\n\
                     --perf FILE (or SA_GAME_PERF=FILE): per-frame phase times and counters of every in-game frame to FILE\n\
                     (CSV) and a summary table at exit (docs/perf/measure.md)."
                );
                std::process::exit(0);
            }
            _ => return Err(format!("unknown option {k}")),
        }
    }
    if a.game.as_os_str().is_empty() && packed.is_none() {
        return Err("--game DIR is required (the GTA San Andreas install)".into());
    }
    // a packed executable loads its mods the way the original loads its plug-ins: from a folder beside it
    if packed.is_some() && a.mods.is_none() && cfg!(feature = "mods") {
        a.mods = packed_mods_dir();
    }
    // decided before the first game allocation: a block must be freed by the allocator that made it. Every run (window
    // or offscreen) takes the fixed-address region, which keeps the game heap in the original's address range
    // (platform.md section 23); --system-heap opts out.
    det::set_fixed_heap(!system_heap);
    // before the GPU device and the registry exist (the timestamp feature, the probes)
    if let Some(p) = perf {
        crate::perf::enable(crate::perf::Output::File(p));
    }
    // the run report lists the registry's dispatch counts (counting is off otherwise: it costs on every dispatch)
    if a.report.is_some() {
        sa_core::orig::registry::set_counting(true);
    }
    Ok(a)
}

/// The mods folder of a packed executable without `--mods`: `mods` in the current folder, else `mods` beside the
/// executable (docs/tools/sa-pack.md). The mods are never packed: they stay files the player adds and removes.
fn packed_mods_dir() -> Option<String> {
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("mods")));
    let dir = [Some(PathBuf::from("mods")), beside].into_iter().flatten().find(|d| d.is_dir())?;
    let dir = std::path::absolute(&dir).unwrap_or(dir);
    println!("sa-game: mods from {}", dir.display());
    Some(dir.display().to_string())
}

/// The platform setup and the boot (WinMain up to its main loop).
pub fn boot(args: &Args) -> Result<Session, String> {
    // --game DIR, else the game folder packed into this executable (parse_args requires one of them)
    let (game, game_label): (Box<dyn GameFs>, String) = if args.game.as_os_str().is_empty() {
        let exe = std::env::current_exe().map_err(|e| format!("the running executable: {e}"))?;
        let pack = PackFs::from_file(&exe)
            .map_err(|e| format!("{}: {e}", exe.display()))?
            .ok_or_else(|| format!("{} carries no packed game folder: pass --game DIR", exe.display()))?;
        (Box::new(pack), format!("{} (packed)", exe.display()))
    } else {
        let fs = NativeFs::new(&args.game).map_err(|e| format!("--game {}: {e}", args.game.display()))?;
        (Box::new(fs), args.game.display().to_string())
    };
    if !game.exists("models/gta3.img") {
        return Err(format!("{game_label} does not look like a GTA San Andreas folder (no models/gta3.img)"));
    }
    let docs = match &args.documents {
        Some(d) => d.clone(),
        None => {
            let d = std::env::temp_dir().join(format!("sa-game-documents-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            TEMP_DOCS.with(|t| *t.borrow_mut() = Some(d.clone()));
            d
        }
    };
    std::fs::create_dir_all(&docs).map_err(|e| format!("{}: {e}", docs.display()))?;
    let docs_fs = NativeFs::new(&docs).map_err(|e| e.to_string())?;
    let default = if game.exists("gta_sa.exe") && !game.is_dir("gta_sa.exe") {
        crate::arena::ImageKind::Exe
    } else {
        crate::arena::ImageKind::Builtin
    };
    let image = args.image.unwrap_or(default).image(|| {
        game.read("gta_sa.exe").map_err(|e| format!("{game_label}/gta_sa.exe: {e} (--image builtin runs without it)"))
    })?;
    boot_with(
        game,
        Box::new(docs_fs),
        image,
        &game_label,
        &docs.display().to_string(),
        args.mods.as_deref(),
    )
}

pub fn remove_temp_docs() {
    if let Some(d) = TEMP_DOCS.with(|t| t.borrow_mut().take()) {
        let _ = std::fs::remove_dir_all(d);
    }
}

/// The offscreen run: the boot, then `--frames` iterations (3 by default) with the synthetic input.
pub fn run_offscreen(args: &Args) -> Result<Session, String> {
    let mut s = boot(args)?;
    for _ in 0..args.frames.unwrap_or(3) {
        if !s.iterate(synthetic_input(s.script_clock())) {
            break;
        }
    }
    Ok(s)
}

/// Set (to the library folder) in the environment of the restart below, so it happens once.
const PACK_LIBS_ENV: &str = "SA_PACK_LIBS";

/// When this executable carries shared libraries (sa-pack `--libs`, e.g. 32-bit libxkbcommon for the window),
/// extracts them to the cache folder and restarts itself with that folder first on `LD_LIBRARY_PATH`: the dynamic
/// loader reads the variable only when a process starts. Returns when there is nothing to do; on a failure the run
/// goes on without them.
fn restart_with_packed_libs() {
    if std::env::var_os(PACK_LIBS_ENV).is_some() {
        return;
    }
    let Ok(Some(pack)) = PackFs::from_current_exe() else { return };
    let dir = match pack.extract_libs(&cache_dir().join("pack-libs")) {
        Ok(Some(d)) => d,
        Ok(None) => return,
        Err(e) => {
            eprintln!("sa-game: the packed libraries: {e} (going on without them)");
            return;
        }
    };
    let Ok(exe) = std::env::current_exe() else { return };
    let mut paths = vec![dir.clone()];
    paths.extend(std::env::var_os("LD_LIBRARY_PATH").iter().flat_map(std::env::split_paths));
    let Ok(lib_path) = std::env::join_paths(paths) else { return };
    use std::os::unix::process::CommandExt;
    let e = std::process::Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env("LD_LIBRARY_PATH", lib_path)
        .env(PACK_LIBS_ENV, &dir)
        .exec();
    eprintln!("sa-game: restart with the packed libraries: {e} (going on without them)");
}

pub fn main() {
    restart_with_packed_libs();
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("sa-game: {e}");
            std::process::exit(2);
        }
    };
    let session = if args.window { game_window::run(&args) } else { run_offscreen(&args) };
    match session {
        Ok(s) => {
            let md = s.report();
            if let Some(p) = &args.report
                && let Err(e) = std::fs::write(p, md)
            {
                eprintln!("sa-game: {}: {e}", p.display());
            }
            if let Some(ft) = frame_time_summary() {
                println!("sa-game: frame pacing (in-game presents): {ft}");
            }
            crate::perf::finish();
            #[cfg(feature = "mods")]
            if let Some(m) = crate::mods::summary() {
                print!("{}", m.lines().map(|l| format!("sa-game: {l}\n")).collect::<String>());
            }
            if let Some(p) = &args.frame_times {
                let text: String = frame_intervals().iter().map(|v| format!("{v:.3}\n")).collect();
                if let Err(e) = std::fs::write(p, text) {
                    eprintln!("sa-game: {}: {e}", p.display());
                }
            }
            let r = match &args.screenshot {
                Some(p) if !args.window => screen::screenshot(p).map(|()| println!("sa-game: wrote {}", p.display())),
                _ => Ok(()),
            };
            remove_temp_docs();
            if let Err(e) = r {
                eprintln!("sa-game: {e}");
                std::process::exit(1);
            }
            if INIT_FAILED.load(std::sync::atomic::Ordering::SeqCst) {
                std::process::exit(4);
            }
        }
        Err(e) => {
            remove_temp_docs();
            eprintln!("sa-game: {e}");
            std::process::exit(1);
        }
    }
}

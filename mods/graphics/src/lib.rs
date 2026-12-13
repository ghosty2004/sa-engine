//! The graphics mod: multisample anti-aliasing, anisotropic filtering, the game's frame limit (API 1.20,
//! docs/mods/api.md) and a frame-rate counter. The settings live in the mod's storage, one key each (natively the files
//! `sa-engine/mods/graphics/KEY` under the user's data directory, in the browser the page's IndexedDB):
//!
//! | key | values | default |
//! |---|---|---|
//! | `msaa` | samples per pixel: `1` (off), `2`, `4`, `8`, `16` | `1` |
//! | `anisotropy` | `game` (the game's own sampler states: most world textures at 16x), or the anisotropy of every filtered texture, `1` (none) to `16` | `game` |
//! | `frame_limit` | `game` (the game's own limiter, left alone), `unlimited` (the menu's Frame Limiter off), or the rate it caps at, `1` to `1000` | `game` |
//! | `fps_overlay` | `on` (the frames per second and the mean frame time of the last half second, top left) or `off` | `off` |
//!
//! Missing keys are written with their defaults, so the defaults change nothing. A value the platform lacks (an MSAA
//! count the adapter does not have, anisotropy on WebGL2 without the extension) degrades to the nearest one the
//! platform has; the mod logs what is in use once the game's device exists.
//!
//! A sibling of the resolution mod rather than part of it: the video mode is a setting of the original's, chosen in
//! the settings phase from a file the mod ships (`files = "own"`), while these are renderer extras and the frame
//! limiter, kept in storage (which persists in the browser too) and wanted independently of the resolution. Build:
//! `mods/build.sh`.

use sa_mod::graphics::{self, Setting};
use sa_mod::{Mod, Overlay, Rgba, storage, time};

/// The mod's settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Settings {
    msaa: u32,
    anisotropy: u32,
    frame_limit: FrameLimit,
    fps_overlay: bool,
}

/// The `frame_limit` key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FrameLimit {
    Game,
    Unlimited,
    Fps(u32),
}

impl FrameLimit {
    fn parse(s: &str) -> Option<FrameLimit> {
        match s {
            "game" => Some(FrameLimit::Game),
            "unlimited" => Some(FrameLimit::Unlimited),
            n => n
                .parse()
                .ok()
                .filter(|f| (1..=1000).contains(f))
                .map(FrameLimit::Fps),
        }
    }

    fn text(self) -> String {
        match self {
            FrameLimit::Game => "game".into(),
            FrameLimit::Unlimited => "unlimited".into(),
            FrameLimit::Fps(n) => n.to_string(),
        }
    }
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            msaa: 1,
            anisotropy: graphics::GAME as u32,
            frame_limit: FrameLimit::Game,
            fps_overlay: false,
        }
    }
}

/// A level key (`msaa`, `anisotropy`): 1 to [`graphics::MAX_LEVEL`].
fn parse_level(s: &str) -> Option<u32> {
    s.parse()
        .ok()
        .filter(|n| (1..=graphics::MAX_LEVEL as u32).contains(n))
}

/// The `anisotropy` key: `game` ([`graphics::GAME`]) or a level.
fn parse_anisotropy(s: &str) -> Option<u32> {
    if s == "game" {
        Some(graphics::GAME as u32)
    } else {
        parse_level(s)
    }
}

/// The `fps_overlay` key.
fn parse_on_off(s: &str) -> Option<bool> {
    match s {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

fn on_off(b: bool) -> &'static str {
    if b { "on" } else { "off" }
}

fn anisotropy_text(n: u32) -> String {
    if n == graphics::GAME as u32 {
        "game".into()
    } else {
        n.to_string()
    }
}

impl Settings {
    /// The settings from `read` (a key's text, `None` when missing); returns them and the keys that were missing
    /// or invalid, with their default text.
    fn load(read: impl Fn(&str) -> Option<String>) -> (Settings, Vec<(&'static str, String)>) {
        let d = Settings::default();
        let mut fill = Vec::new();
        let mut key = |k: &'static str, default: String| -> String {
            match read(k) {
                Some(v) => v.trim().to_string(),
                None => {
                    fill.push((k, default.clone()));
                    default
                }
            }
        };
        let msaa = key("msaa", d.msaa.to_string());
        let anisotropy = key("anisotropy", anisotropy_text(d.anisotropy));
        let frame_limit = key("frame_limit", d.frame_limit.text());
        let fps_overlay = key("fps_overlay", on_off(d.fps_overlay).into());
        let s = Settings {
            msaa: parse_level(&msaa).unwrap_or(d.msaa),
            anisotropy: parse_anisotropy(&anisotropy).unwrap_or(d.anisotropy),
            frame_limit: FrameLimit::parse(&frame_limit).unwrap_or(d.frame_limit),
            fps_overlay: parse_on_off(&fps_overlay).unwrap_or(d.fps_overlay),
        };
        (s, fill)
    }
}

/// The frame-rate counter: frames counted over windows of [`FpsCounter::WINDOW_US`].
#[derive(Default)]
struct FpsCounter {
    /// The current window's start (host clock, microseconds) and the frames ended in it since.
    start_us: Option<u64>,
    frames: u32,
    /// The last full window's text.
    text: String,
}

impl FpsCounter {
    const WINDOW_US: u64 = 500_000;

    /// One overlay frame at `now_us`.
    fn frame(&mut self, now_us: u64) {
        let Some(start) = self.start_us else {
            self.start_us = Some(now_us);
            return;
        };
        self.frames += 1;
        let span = now_us.saturating_sub(start);
        if span >= Self::WINDOW_US {
            let fps = f64::from(self.frames) * 1e6 / span as f64;
            let ms = span as f64 / 1e3 / f64::from(self.frames);
            self.text = format!("{fps:.0} fps  {ms:.1} ms");
            self.start_us = Some(now_us);
            self.frames = 0;
        }
    }
}

#[derive(Default)]
struct Graphics {
    settings: Settings,
    /// What is in use was logged (once the device exists).
    reported: bool,
    fps: FpsCounter,
}

/// The counter's text size and margins (overlay pixels).
const FPS_SIZE: f32 = 14.0;
const FPS_PAD: f32 = 3.0;
const FPS_MARGIN: f32 = 6.0;

fn warn(text: &str) {
    sa_mod::log(sa_mod::level::WARN, &format!("graphics: {text}"));
}

impl Mod for Graphics {
    fn init(&mut self) -> Result<(), String> {
        let read = |k: &str| match storage::read(k) {
            Ok(v) => v.map(|b| String::from_utf8_lossy(&b).into_owned()),
            Err(e) => {
                warn(&format!("storage {k}: {e:?}; the default"));
                None
            }
        };
        let (settings, missing) = Settings::load(read);
        for (k, v) in missing {
            if storage::write(k, v.as_bytes()).is_err() {
                warn(&format!("could not store {k}"));
            }
        }
        self.settings = settings;
        Ok(())
    }

    fn settings(&mut self) {
        let s = self.settings;
        sa_mod::info(&format!(
            "graphics: MSAA {}x, anisotropy {}, frame limit {}, FPS overlay {}",
            s.msaa,
            anisotropy_text(s.anisotropy),
            s.frame_limit.text(),
            on_off(s.fps_overlay)
        ));
        let asks = [
            (Setting::Msaa, s.msaa, 1),
            (Setting::Anisotropy, s.anisotropy, graphics::GAME as u32),
        ];
        for (setting, value, default) in asks {
            if value != default
                && let Err(e) = graphics::set(setting, value)
            {
                warn(&format!("{setting:?} {value}: {e:?}"));
            }
        }
        let fps = match s.frame_limit {
            FrameLimit::Game => None,
            FrameLimit::Unlimited => Some(0),
            FrameLimit::Fps(n) => Some(n),
        };
        if let Some(fps) = fps
            && let Err(e) = graphics::set(Setting::FrameLimit, fps)
        {
            warn(&format!("frame limit {fps}: {e:?}"));
        }
    }

    fn overlay(&mut self, _frame: u32, o: &mut Overlay) {
        if self.settings.fps_overlay {
            self.fps.frame(time::now().monotonic_us);
            draw_fps(o, &self.fps.text);
        }
        if self.reported {
            return;
        }
        // the renderer's values exist once the game's device does; the requests apply in the overlay phase before
        // this call
        let (Ok(msaa), Ok(aniso)) = (
            graphics::value(Setting::Msaa),
            graphics::value(Setting::Anisotropy),
        ) else {
            return;
        };
        self.reported = true;
        let counts = graphics::msaa_counts().unwrap_or_default();
        let max_aniso = graphics::support(Setting::Anisotropy).unwrap_or(1);
        sa_mod::info(&format!(
            "graphics: in use MSAA {msaa}x (the platform has {counts:?}), anisotropy {} (at most {max_aniso}x), frame limit {}",
            anisotropy_text(aniso),
            match graphics::value(Setting::FrameLimit) {
                Ok(0) => "off".to_string(),
                Ok(n) => format!("{n} fps"),
                Err(e) => format!("{e:?}"),
            }
        ));
        let s = self.settings;
        if msaa != s.msaa {
            warn(&format!("MSAA {}x is not available here: {msaa}x", s.msaa));
        }
        if aniso != s.anisotropy {
            warn(&format!(
                "anisotropy {}x is not available here: {aniso}x",
                s.anisotropy
            ));
        }
    }
}

/// The counter's text in a dark box at the top left (the font has fixed cells: its width is known before drawing).
fn draw_fps(o: &mut Overlay, text: &str) {
    if text.is_empty() {
        return;
    }
    let w = text.chars().count() as f32 * FPS_SIZE;
    let (x, y) = (FPS_MARGIN + FPS_PAD, FPS_MARGIN + FPS_PAD);
    let _ = o.rect(x - FPS_PAD, y - FPS_PAD, w + 2.0 * FPS_PAD, FPS_SIZE + 2.0 * FPS_PAD, Rgba::new(0, 0, 0, 0xA0));
    let _ = o.text(x, y, FPS_SIZE, Rgba::new(0xFF, 0xFF, 0x60, 0xFF), text);
}

sa_mod::entry!(Graphics);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_keys_take_the_defaults() {
        let (s, fill) = Settings::load(|_| None);
        assert_eq!(s, Settings::default());
        assert_eq!(fill.len(), 4);
        assert!(fill.contains(&("fps_overlay", "off".to_string())));
        assert!(fill.contains(&("frame_limit", "game".to_string())));
    }

    #[test]
    fn values_parse_and_bad_ones_fall_back() {
        let kv = |k: &str| match k {
            "msaa" => Some("4\n".to_string()),
            "anisotropy" => Some("32".to_string()),
            "fps_overlay" => Some("sometimes".to_string()),
            _ => Some("unlimited".to_string()),
        };
        let (s, fill) = Settings::load(kv);
        assert!(fill.is_empty());
        assert_eq!(
            s,
            Settings {
                msaa: 4,
                anisotropy: graphics::GAME as u32,
                frame_limit: FrameLimit::Unlimited,
                fps_overlay: false,
            }
        );
        assert_eq!(parse_anisotropy("game"), Some(0));
        assert_eq!(parse_on_off("on"), Some(true));
        assert_eq!(parse_anisotropy("8"), Some(8));
        assert_eq!(FrameLimit::parse("60"), Some(FrameLimit::Fps(60)));
        assert_eq!(FrameLimit::parse("0"), None);
        assert_eq!(
            FrameLimit::parse(&FrameLimit::Fps(144).text()),
            Some(FrameLimit::Fps(144))
        );
    }

    #[test]
    fn the_counter_reports_each_half_second() {
        let mut c = FpsCounter::default();
        for i in 0..=30u64 {
            c.frame(1_000_000 + i * 20_000);
        }
        assert_eq!(c.text, "50 fps  20.0 ms");
        assert_eq!(c.frames, 5);
    }
}

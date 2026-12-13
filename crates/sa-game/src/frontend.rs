//! The front end shared by every platform backend (ADR-003 §3.1, §3.6): the native window ([`crate::platform::game_window`],
//! winit) and the browser worker ([`crate::platform::web`], wasm32) are two backends of this one front end. A backend turns its
//! platform's events into calls of [`FrontEnd`]'s input methods, drives the main loop by calling
//! [`FrontEnd::iterate`] (or [`FrontEnd::take`] / [`FrontEnd::after`]) once per main-loop iteration, and asks
//! [`in_menu`] whether the pointer is the game's (captured, relative motion) or the menu's (free, absolute positions).
//!
//! The input pipeline: platform events → [`InputState`] (here) → the Win32 message queue and the DirectInput state
//! ([`Session::iterate`]) → the game. Its rules, the same on every backend:
//!
//! - relative mouse motion and wheel lines accumulate until the game's `GetDeviceState` reads them (kept by
//!   `Session::iterate`; this pipeline hands each motion over once);
//! - the game reads its input only in the iterations that run a frame (the ones that present); between two frames
//!   the main loop may run many iterations that only peek messages (always in the browser, where the frame limiter
//!   does not sleep). So a key or mouse button pressed since the last frame stays pending until an iteration
//!   presents, and one released before any frame saw it held is released after the next frame instead (a quick tap
//!   or click, or one shorter than a slow frame, still reaches `CPad`). Window-message events go to the queue once.
//!
//! No platform `cfg` here: those belong to the backends.

use sa_platform::input::{GamepadState, InputEvent, InputState, Key, MouseButton};

use crate::app::{Session, merge_input, synthetic_input};

/// The game's client size in pixels before its device exists (its default video mode, 800 x 600).
pub const CLIENT_WIDTH: u32 = 800;
pub const CLIENT_HEIGHT: u32 = 600;

/// The game's client size in pixels: the back buffer of its video mode (`GetClientRect`), which the drawable shows
/// stretched; [`CLIENT_WIDTH`] x [`CLIENT_HEIGHT`] before the device exists.
pub fn client_size() -> (u32, u32) {
    crate::d3d9::with_device(|d| sa_platform::gpu::D3d9Device::back_buffer_size(d)).unwrap_or((CLIENT_WIDTH, CLIENT_HEIGHT))
}

/// A position in a drawable of `size` pixels as the game's client pixels (`client`, the back buffer stretched over
/// the drawable).
pub fn to_client(x: i32, y: i32, size: (u32, u32), client: (u32, u32)) -> (i32, i32) {
    (
        (x as i64 * client.0 as i64 / size.0.max(1) as i64) as i32,
        (y as i64 * client.1 as i64 / size.1.max(1) as i64) as i32,
    )
}

/// The menus (front end, or the pause menu over the game: `FrontEndMenuManager.m_bMenuActive` with gGameState
/// IDLE), or a mod taking the mouse: the game / the mod draws its own cursor (or the platform's, [`cursor_shown`]) at
/// the `WM_MOUSEMOVE` position, so the backend does not capture the pointer and sends absolute positions and clicks.
/// Elsewhere the game owns the pointer (DirectInput exclusive mode: captured, relative motion).
pub fn in_menu() -> bool {
    crate::winmain::game_state() != crate::winmain::STATE_IDLE
        || sa_core::game::MENU_ACTIVE.get().get()
        || mod_takes_pointer()
}

/// Whether a mod takes the mouse or shows the platform's cursor (`input_capture`).
fn mod_takes_pointer() -> bool {
    #[cfg(feature = "mods")]
    return crate::mods::takes_pointer();
    #[cfg(not(feature = "mods"))]
    false
}

/// Whether a mod shows the platform's cursor (`input_capture`).
pub fn cursor_shown() -> bool {
    #[cfg(feature = "mods")]
    return crate::mods::cursor_visible();
    #[cfg(not(feature = "mods"))]
    false
}

/// Frames presented so far (every `Present`): an iteration that presents ran a game frame.
fn presents() -> u32 {
    crate::d3d9::PRESENTS.load(std::sync::atomic::Ordering::Relaxed)
}

/// A key or a mouse button: what the release rule above applies to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Held {
    Key(Key),
    Button(MouseButton),
}

impl Held {
    fn is_held(self, i: &InputState) -> bool {
        match self {
            Held::Key(k) => i.held.contains(&k),
            Held::Button(b) => i.mouse_held.contains(&b),
        }
    }

    fn press(self, i: &mut InputState) {
        match self {
            Held::Key(k) => i.key_down(k),
            Held::Button(b) => i.mouse_down(b),
        }
    }

    fn release(self, i: &mut InputState) {
        match self {
            Held::Key(k) => i.key_up(k),
            Held::Button(b) => i.mouse_up(b),
        }
    }
}

/// The input gathered since the last main-loop iteration and the release rule above.
#[derive(Default)]
pub struct FrontEnd {
    /// Platform input not yet handed to an iteration (held keys and buttons persist).
    pending: InputState,
    /// Keys and buttons released before a frame saw them held, with the present count when they went down.
    deferred_up: Vec<(Held, u32)>,
    /// The present count when each held key and button went down.
    down_at: Vec<(Held, u32)>,
    /// The offscreen mode's synthetic input is added to every iteration (`--auto-input`, `SA_WEB_AUTO_INPUT`).
    auto_input: bool,
}

impl FrontEnd {
    pub fn new(auto_input: bool) -> FrontEnd {
        FrontEnd {
            auto_input,
            ..FrontEnd::default()
        }
    }

    /// A key going down (`repeat`: auto-repeat while held) or up.
    pub fn key(&mut self, k: Key, down: bool, repeat: bool) {
        if down && repeat {
            self.pending.key_repeat(k);
        } else {
            self.press_or_release(Held::Key(k), down);
        }
    }

    /// A key or button going down or up, with the release rule above.
    fn press_or_release(&mut self, h: Held, down: bool) {
        let now = presents();
        if down {
            self.deferred_up.retain(|&(x, _)| x != h);
            self.down_at.retain(|&(x, _)| x != h);
            self.down_at.push((h, now));
            h.press(&mut self.pending);
            return;
        }
        let at = self.down_at.iter().find(|&&(x, _)| x == h).map(|&(_, a)| a);
        self.down_at.retain(|&(x, _)| x != h);
        // no frame since it went down: release it after the next one
        match at {
            Some(at) if at >= now && h.is_held(&self.pending) => self.deferred_up.push((h, at)),
            _ => h.release(&mut self.pending),
        }
    }

    /// A character the layout produced (`WM_CHAR`).
    pub fn text(&mut self, c: char) {
        self.pending.events.push(InputEvent::Char(c));
    }

    /// Relative pointer motion (device units; DirectInput's mouse axes).
    pub fn mouse_motion(&mut self, dx: f64, dy: f64) {
        self.pending.mouse_delta.0 += dx;
        self.pending.mouse_delta.1 += dy;
    }

    /// Absolute pointer position in the game's client pixels (`WM_MOUSEMOVE`, which the menus read for their cursor).
    pub fn mouse_pos(&mut self, x: i32, y: i32) {
        self.pending.events.push(InputEvent::MouseMove { x, y });
    }

    /// A mouse button going down or up.
    pub fn mouse_button(&mut self, b: MouseButton, down: bool) {
        self.press_or_release(Held::Button(b), down);
    }

    /// Wheel lines (positive = away from the user).
    pub fn wheel(&mut self, lines: f32) {
        self.pending.wheel_lines(lines);
    }

    /// Focus lost: every held key and button is released.
    pub fn blur(&mut self) {
        self.deferred_up.clear();
        self.down_at.clear();
        self.pending.release_all();
    }

    /// Any other platform event, passed to the message queue as it is (focus, resize, close).
    pub fn event(&mut self, e: InputEvent) {
        self.pending.events.push(e);
    }

    /// The connected game pads (polled by the backend).
    pub fn set_pads(&mut self, pads: Vec<GamepadState>) {
        self.pending.pads = pads;
    }

    /// The input of the next main-loop iteration, and the present count before it (for [`FrontEnd::after`]). Keys
    /// and buttons whose release was deferred are released now if a frame has run since they went down.
    pub fn take(&mut self, n: u32) -> (InputState, u32) {
        let now = presents();
        let pending = &mut self.pending;
        self.deferred_up.retain(|&(h, at)| {
            if now > at {
                h.release(pending);
                false
            } else {
                true
            }
        });
        let out = pending.clone();
        pending.events.clear();
        // the mouse motion and the wheel are handed over once: `Session::iterate` keeps them until the game's
        // `GetDeviceState` reads them (DirectInput semantics), so passing the pending sum again would count it twice
        pending.mouse_delta = (0.0, 0.0);
        pending.wheel = 0.0;
        let input = if self.auto_input { merge_input(&out, &synthetic_input(n)) } else { out };
        (input, now)
    }

    /// After the iteration [`FrontEnd::take`] fed: when it ran a frame (presented), the keys pressed for it are done.
    pub fn after(&mut self, presents_before: u32) {
        if presents() != presents_before {
            self.pending.end_frame();
        }
    }

    /// One main-loop iteration of `s` with the pending input; false once the loop has stopped.
    pub fn iterate(&mut self, s: &mut Session) -> bool {
        let (input, before) = self.take(s.script_clock());
        let more = s.iterate(input);
        self.after(before);
        more
    }
}

// Host tests: the pipeline's rules (no session needed; PRESENTS stays 0 unless a test moves it).
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;

    #[test]
    fn a_tap_between_frames_reaches_the_next_frame() {
        let mut f = FrontEnd::new(false);
        let p0 = presents();
        f.key(Key::W, true, false);
        f.key(Key::W, false, false);
        // released before any frame: still held for the next iteration, its release deferred
        let (i, before) = f.take(0);
        assert!(i.held.contains(&Key::W));
        assert_eq!(before, p0);
        crate::d3d9::PRESENTS.fetch_add(1, Ordering::Relaxed);
        f.after(before);
        let (i, _) = f.take(1);
        assert!(!i.held.contains(&Key::W));
        assert!(i.events.contains(&InputEvent::KeyUp { key: Key::W }));
    }

    #[test]
    fn a_click_between_frames_reaches_the_next_frame() {
        let mut f = FrontEnd::new(false);
        f.mouse_button(MouseButton::Left, true);
        f.mouse_button(MouseButton::Left, false);
        // released before any frame: still down in the DirectInput state of the next iteration
        let (i, before) = f.take(0);
        assert!(i.mouse_held.contains(&MouseButton::Left));
        assert_eq!(i.events, [InputEvent::MouseDown(MouseButton::Left)]);
        crate::d3d9::PRESENTS.fetch_add(1, Ordering::Relaxed);
        f.after(before);
        let (i, _) = f.take(1);
        assert!(!i.mouse_held.contains(&MouseButton::Left));
        assert_eq!(i.events, [InputEvent::MouseUp(MouseButton::Left)]);
    }

    #[test]
    fn motion_is_handed_over_once() {
        let mut f = FrontEnd::new(false);
        f.mouse_motion(3.0, -1.0);
        f.wheel(1.0);
        let (i, _) = f.take(0);
        assert_eq!((i.mouse_delta, i.wheel), ((3.0, -1.0), 1.0));
        let (i, _) = f.take(1);
        assert_eq!((i.mouse_delta, i.wheel), ((0.0, 0.0), 0.0));
        assert!(i.events.is_empty());
    }

    #[test]
    fn client_positions_scale_to_the_video_mode() {
        let c = (CLIENT_WIDTH, CLIENT_HEIGHT);
        assert_eq!(to_client(1600, 1200, (1600, 1200), c), (800, 600));
        assert_eq!(to_client(400, 300, (800, 600), c), (400, 300));
        assert_eq!(to_client(5, 5, (0, 0), c), (4000, 3000));
        assert_eq!(to_client(960, 540, (1920, 1080), (1280, 720)), (640, 360));
    }
}

//! The graphics settings (API 1.20): multisample anti-aliasing and anisotropic filtering, which the renderer applies
//! (the platform takes the requests at the next frame boundary, [`crate::Host::take_render_requests`], and reports
//! what is in use, [`crate::Host::set_renderer`]), and the game's frame limiter, applied through the menu's own state
//! (ADR-004 §4.1: a setting the original has).

use sa_mod_api::{Call, graphics, status};

use crate::api::{CallCtx, guarded};

/// The renderer's graphics settings as the platform reports them once the game's D3D device exists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Renderer {
    /// The supported multisample counts, each count's own bit.
    pub msaa_counts: u32,
    /// 1 where the platform has no anisotropic filtering.
    pub max_anisotropy: u32,
    /// The back buffer's samples per pixel in use.
    pub msaa: u32,
    /// The anisotropy in use (0: the game's sampler states).
    pub anisotropy: u32,
}

/// A renderer setting a mod asked for, for the platform to apply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderRequest {
    /// `set_graphics(MSAA, n)`: samples per pixel.
    Msaa(u32),
    /// `set_graphics(ANISOTROPY, n)`: the anisotropy (0: the game's).
    Anisotropy(u32),
}

/// Renderer requests one call may queue.
pub const MAX_REQUESTS: usize = 16;

/// The calls of this module: `None` for any other call.
pub fn calls(ctx: &mut CallCtx, call: Call) -> Option<i32> {
    let renderer =
        |f: fn(&Renderer) -> u32| ctx.renderer.as_ref().map_or(status::WRONG_PHASE, |r| f(r) as i32);
    Some(match call {
        Call::graphics_support { setting } => match setting {
            graphics::MSAA => renderer(|r| r.msaa_counts),
            graphics::ANISOTROPY => renderer(|r| r.max_anisotropy),
            graphics::FRAME_LIMIT => sa_access::FRAME_LIMIT_MAX as i32,
            _ => status::BAD_ARG,
        },
        Call::graphics_value { setting } => match setting {
            graphics::MSAA => renderer(|r| r.msaa),
            graphics::ANISOTROPY => renderer(|r| r.anisotropy),
            graphics::FRAME_LIMIT => match &ctx.game {
                Some(g) => {
                    let g = g.0.borrow();
                    if g.frame_limiter() {
                        g.frame_limit() as i32
                    } else {
                        graphics::UNLIMITED
                    }
                }
                None => status::WRONG_PHASE,
            },
            _ => status::BAD_ARG,
        },
        Call::set_graphics { setting, value } => match setting {
            graphics::MSAA | graphics::ANISOTROPY => {
                let lowest = if setting == graphics::MSAA {
                    1
                } else {
                    graphics::GAME
                };
                if !(lowest..=graphics::MAX_LEVEL).contains(&value) {
                    return Some(status::BAD_ARG);
                }
                if ctx.render_requests.len() >= MAX_REQUESTS {
                    return Some(status::FAILED);
                }
                let v = value as u32;
                ctx.render_requests.push(if setting == graphics::MSAA {
                    RenderRequest::Msaa(v)
                } else {
                    RenderRequest::Anisotropy(v)
                });
                status::OK
            }
            graphics::FRAME_LIMIT => set_frame_limit(ctx, value),
            _ => status::BAD_ARG,
        },
        _ => return None,
    })
}

/// `set_graphics(FRAME_LIMIT, value)`: the menu's Frame Limiter off (0) or on at `value` fps; what it was before the
/// mod's first change is kept for the host to give back.
fn set_frame_limit(ctx: &mut CallCtx, value: i32) -> i32 {
    let Some(fps) = u32::try_from(value)
        .ok()
        .filter(|&f| f <= sa_access::FRAME_LIMIT_MAX)
    else {
        return status::BAD_ARG;
    };
    if ctx.in_hook() {
        return status::WRONG_PHASE;
    }
    let Some(game) = ctx.game.clone() else {
        return status::WRONG_PHASE;
    };
    let mut g = game.0.borrow_mut();
    if ctx.changes.frame_limit.is_none() {
        ctx.changes.frame_limit = Some(g.frame_limit());
    }
    if ctx.changes.frame_limiter.is_none() {
        ctx.changes.frame_limiter = Some(g.frame_limiter());
    }
    if fps == 0 {
        g.set_frame_limiter(false);
        return status::OK;
    }
    match guarded(&mut ctx.logs, "set_graphics(FRAME_LIMIT)", || {
        g.set_frame_limit(fps)
    }) {
        Ok(()) => {
            g.set_frame_limiter(true);
            status::OK
        }
        Err(s) => s,
    }
}

#[cfg(test)]
mod tests {
    use sa_mod_api::{Val, graphics, import_index, status};

    use super::{RenderRequest, Renderer};
    use crate::api::{CallCtx, Game, SliceMem, dispatch};
    use crate::manifest::Permissions;

    #[test]
    fn settings_degrade_report_and_need_render() {
        let mut ctx = CallCtx::default();
        let i = |n| import_index(n).unwrap();
        let call = |ctx: &mut CallCtx, n, a: &[i32]| {
            dispatch(
                ctx,
                &mut SliceMem(&mut []),
                i(n),
                &a.iter().map(|&v| Val::I32(v)).collect::<Vec<_>>(),
            )
            .unwrap()
        };
        assert_eq!(
            call(&mut ctx, "set_graphics", &[graphics::MSAA, 4]),
            status::DENIED
        );
        ctx.permissions = Permissions {
            render: true,
            ..Default::default()
        };
        // before the device: the renderer's settings are queued, not readable
        assert_eq!(
            call(&mut ctx, "graphics_support", &[graphics::MSAA]),
            status::WRONG_PHASE
        );
        assert_eq!(call(&mut ctx, "set_graphics", &[graphics::MSAA, 4]), status::OK);
        assert_eq!(
            call(&mut ctx, "set_graphics", &[graphics::ANISOTROPY, 17]),
            status::BAD_ARG
        );
        assert_eq!(
            call(&mut ctx, "set_graphics", &[graphics::ANISOTROPY, 8]),
            status::OK
        );
        assert_eq!(call(&mut ctx, "set_graphics", &[9, 1]), status::BAD_ARG);
        assert_eq!(
            ctx.render_requests,
            [RenderRequest::Msaa(4), RenderRequest::Anisotropy(8)]
        );
        ctx.renderer = Some(Renderer {
            msaa_counts: 1 | 4,
            max_anisotropy: 1,
            msaa: 4,
            anisotropy: 0,
        });
        assert_eq!(call(&mut ctx, "graphics_support", &[graphics::MSAA]), 5);
        assert_eq!(call(&mut ctx, "graphics_value", &[graphics::ANISOTROPY]), 0);
        // the frame limiter, through the game's menu state, given back by the changes' undo
        assert_eq!(
            call(&mut ctx, "set_graphics", &[graphics::FRAME_LIMIT, 60]),
            status::WRONG_PHASE
        );
        ctx.game = Some(Game::new(sa_access::fake::game()));
        let g = ctx.game.clone().unwrap();
        g.0.borrow_mut().set_frame_limiter(true);
        assert_eq!(
            call(&mut ctx, "set_graphics", &[graphics::FRAME_LIMIT, 1001]),
            status::BAD_ARG
        );
        assert_eq!(
            call(
                &mut ctx,
                "set_graphics",
                &[graphics::FRAME_LIMIT, graphics::UNLIMITED]
            ),
            status::OK
        );
        assert_eq!(call(&mut ctx, "graphics_value", &[graphics::FRAME_LIMIT]), 0);
        assert_eq!(
            call(&mut ctx, "set_graphics", &[graphics::FRAME_LIMIT, 60]),
            status::OK
        );
        assert_eq!(call(&mut ctx, "graphics_value", &[graphics::FRAME_LIMIT]), 60);
        std::mem::take(&mut ctx.changes).undo(&mut g.0.borrow_mut());
        assert!(g.0.borrow().frame_limiter());
    }
}

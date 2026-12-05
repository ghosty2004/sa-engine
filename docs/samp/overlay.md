# SAMP-UI: the SA:MP overlay drawn by the engine

Status (2026-11-14, SAMP-UI-DEDUP, §10): there is one SA:MP UI, samp-rs's own (samp-ui + samp-client `ui::render` /
`ui::session` / `ui::host`), drawn through `sa_samp_api::ui::UiBackend`. The engine-only UI crate `sa-samp-ui`
described in §1–§9 is gone; those sections stay as the history of the first slice (2026-11-12) and of what was measured
with it. Since 2026-11-18 (ADR-004 §4.1d) the engine backend `sa-samp/src/overlay` and `sa-game --samp-ui-demo` are gone
too: the samp mod draws the same UI through the mod API's overlay (`samp-rs/crates/samp-overlay`,
[README.md](README.md)).

Inputs: `docs/samp/game-adapter.md` §4.10 (overlay surface), `docs/samp/native-plan.md` §3 (dispatch points),
samp-rs's `samp-ui` crate (`samp-rs/crates/samp-ui`: its specification of samp.dll's UI
layout, colours, colour codes and wrapping) and `samp-client/src/ui/render/*.rs` (how samp-rs draws today).

## 1. Why the engine draws the UI

samp-rs draws its UI with Direct3D 9 + D3DX through a device proxy that replaces `_RwD3DDevice` (0xC97C28).
Native sa-game (Linux, later wasm32) has no D3D9 device and must not grow a second GPU path. So the UI is
split in two:

| part | where | what |
|---|---|---|
| state, layout, input | `crates/sa-samp-ui` (new, renderer-independent, no engine dependency) | chat (100 entries, page of 10), input line + history, dialogs, nametags, labels, textdraws, kill list, scoreboard, cursor; produces a **draw list** (rectangles, UI-font text runs, game-font text, triangles) |
| engine renderer | `crates/sa-samp/src/overlay/` (new module of the native backend) | draws the list at `FramePhase::After2d` (textdraws) and `FramePhase::Present` (the rest) through `orig!` calls to the ports; owns the glyph atlas raster and the sprite cache |
| dispatch point | `crates/sa-core/src/mvpb_app.rs` (one line) | `FramePhase::Present` in the `Game::Idle` port, after `CFont::DrawFonts` / the fade / the after-fade HUD and before `RwCameraEndUpdate` (samp's D3D9 `Present` hook draws there) |
| API | `crates/sa-samp-api/src/ui.rs` (new, additive) | `SampUi` trait + spec types + `UiEvent`; `GameAdapter::ui()` (default `None`) |
| host | `crates/sa-game/src/samp_input.rs`, `samp_ui_demo.rs` (new) | platform input → window events → UI; the demo |

samp-rs keeps its D3D renderer on the original exe (`GameAdapter::ui()` is `None` there). On the native
backend it feeds the RPC state into `game.ui()` instead of its own `samp-ui` model and drains the events.

## 2. Rendering (engine paths only)

Two passes, where samp draws, each after the client's own frame callback; nothing while the pause menu is active
(samp draws no UI then):

* `After2d` (sa-core's dispatch point after `Render2dStuff`): queued game text goes to `CMessages`, and the
  textdraws are drawn — sprites immediately, text printed into `CFont`'s buffer, which `Game::Idle` flushes with
  the HUD's own text (samp's `frame_after_2d`).
* `Present` (new one-line dispatch point at the end of the `Game::Idle` port, still inside the camera's
  `BeginUpdate`/`EndUpdate`): nametags, labels, bubbles, kill list, chat, input, scoreboard, dialogs, cursor —
  over the game text, the fade and the after-fade HUD, as samp's D3D9 `Present` pass. `FrontendIdle` (the front
  end) has no `Present` dispatch yet; samp draws no UI there anyway.

| draw-list item | engine path (all `orig!` → the Rust port through the address registry) |
|---|---|
| filled rectangle (dialog background, bars, boxes, list selection) | `CSprite2d::DrawRect(CRect, CRGBA)` 0x727B60 |
| UI-font text | RW Im2D: `RwIm2DRenderPrimitive` 0x734E90, `rwPRIMTYPETRILIST`, one quad per glyph, texture = one `RwRaster` (`RwRasterCreate` 0x7FB230 `rwRASTERTYPETEXTURE \| FORMAT8888`, `RwRasterLock` 0x7FB2D0 / `Unlock` 0x7FAEC0) holding the glyph atlas; render states through `RwRenderStateSet` (`RwEngineInstance` +0x20): raster, nearest filter, z test / write off, vertex alpha, src alpha / inv src alpha; z / rhw = `CSprite2d::NearScreenZ` 0xC4B8D8 / `RecipNearClipPlane` 0xC4B8D0 like every game 2D vertex |
| cursor | the same Im2D path, untextured triangles |
| textdraws (game fonts 0–3) | `CFont::SetScale` … `SetFontStyle` in samp's order (14 setters), `PrintString` 0x71A700, `DrawFonts` 0x71A210 (immediately, to keep draw order) |
| sprite textdraws (font 4, `txd:name`) | as samp.dll 0x100B2D10: `CTxdStore::FindTxdSlot` 0x731850, else (`models\txd\NAME.txd`, or `SAMP\samaps.txd` / `SAMP\vehicles128.txd`, when `CFileMgr::OpenFile` 0x538900 finds it) `AddTxdSlot` 0x731C80 + `LoadTxd` 0x7320B0 + `AddRef` 0x731A00; `PushCurrentTxd` / `SetCurrentTxd` / `CSprite2d::SetTexture` 0x727270 / `PopCurrentTxd`; drawn with bilinear filter and `CSprite2d::Draw` 0x728350 (cached per `txd:name`) |
| game text (`GameTextForPlayer`) | `CMessages::AddBigMessage` 0x69F2B0 (style 0..6) with a buffer that outlives the message, exactly what samp does; `CHud` draws it |
| world → screen (nametags, labels) | `CSprite::CalcScreenCoors` 0x70CE30 (both visibility checks); camera position from `TheCamera.m_mCameraMatrix` |
| ped positions | the adapter's `ped_snapshot` (pool-validated handles) |

Text runs are batched until a non-text item needs the screen, so a frame is a handful of Im2D calls. If the
raster cannot be created, UI text falls back to `CFont` font 1 (approximate size).

### 2.1 The UI font

SA:MP's chat, dialogs, nametags and labels use D3DX "Arial" bold. The engine uses **Liberation Sans Bold**
(metric-compatible with Arial; SIL Open Font License 1.1), committed as `assets/fonts/LiberationSans-Bold.ttf`
with its licence `assets/fonts/LiberationSans-LICENSE.txt`, rasterised at start-up with `ab_glyph` (pure Rust,
builds for i686 and wasm32) into a 512-wide alpha atlas: printable ASCII + Latin-1, four sizes (samp's table:
main 14/16/18/20 px by video width, small = main − 2, GUI 20 and 18). Every glyph is also stored with samp's
1-pixel black outline baked in (black at the four offsets under the glyph: `A = f + o(1 − f)`, brightness
`f / A`), so outlined text is one quad per glyph instead of five; the vertex colour tints the core and leaves the
outline black. Textdraws keep the game's own fonts, as in SA:MP.

When the user has Microsoft's Arial Bold, sa-game uses it instead (`SA_SAMP_UI_FONT`, `~/.fonts`,
`~/.local/share/fonts`, the usual `/usr/share/fonts/...` places, `$WINEPREFIX` and the game folder's Wine prefix,
`C:\Windows\Fonts`; `crates/sa-game/src/samp_assets.rs`); it is read at run time and never committed. Note: the
original client under Wine draws "Arial" with whatever Wine substitutes (on this machine no Arial is installed,
so Wine falls back to Liberation Sans through fontconfig), so the reference screenshots of §6.1 use the same
face as the engine's fallback.

### 2.2 samp's GUI skin and cursor

samp draws its dialogs, scoreboard, chat input and chat scrollbar with a statically linked DXUT whose skin is
`sampgui.png` (512 × 512) and its hardware cursor from `mouse.png` (32 × 32); both are loose files of the user's
SA:MP install. sa-game reads them at run time (`samp_assets.rs`: the game folder, then `SA_SAMP_DIR`) into one
512 × 1024 RGBA image (`sampgui.png` on top, `mouse.png` at (0, 512)), `Overlay::set_skin` uploads it as one RW
raster, and the UI emits `Cmd::Skin { src, dst, colour }` (a skin rectangle scaled into a screen rectangle,
tinted, bilinear, as `CDXUTDialog::DrawSprite`). `crates/sa-samp-ui/src/skin.rs` holds samp's element
rectangles and colours (samp-rs `ui-rendering.md` §4.1) and the DXUT control renders: caption bar + GUI-font-1
title, buttons (face, label, fill, label; under the mouse moved by (−1, −2), red), list box (box, selection bar
`0xFFB92228`, rows from the border 6 + margin 5, colour codes interpreted), scrollbar (track, arrows, thumb),
edit box (nine-slice frame, white text, grey 2-px caret that does not blink). Without the files the same
controls are flat rectangles of the same colours (`DrawList::skin` false).

The skin is sampled **trilinearly**, as in samp: DXUT loads `sampgui.png` with `D3DXCreateTextureFromFileEx` and
D3DX_DEFAULT mip levels (box filter), and `ID3DXSprite::Begin` sets MIN / MAG / MIP filter LINEAR, so a scaled
control (a button: 136 × 54 texels into 90 × 30 pixels, LOD ≈ 0.85) blends mip levels 0 and 1. The engine uploads
the skin raster with `rwRASTERFORMATMIPMAP` and writes every level itself (`skin::mip_chain`, D3DX's box filter;
RW's automipmap path left the levels empty on the wgpu device) and draws skin quads with
`rwFILTERLINEARMIPLINEAR`. Measured on the class-selection panel (§6.2): with bilinear sampling the button rims were
up to 60 levels off the original; with the mip chain they match to the pixel.

## 3. Look and behaviour (matches samp-rs's samp-ui spec)

* **Colour codes** `{RRGGBB}`: parsed and stripped as samp.dll 0x100b5fd0 / 0x100b6100 (in-place removal),
  glyph colouring with samp's cursor walk (a code before a blank applies one glyph late; base alpha only until
  the first code). Wrapped lines and labels carry the colour over line breaks.
* **Chat**: 100 entries, page of 10 at (45, 10), line pitch `h + 1`, `name:` prefix in the player colour then the
  text in white (gap 5), player chat split at 72 characters with a 12-character backtrack into a nameless second
  entry, texts cut at 144, control characters → spaces, names over 24 characters dropped; outlined (four
  directions, the 2-pixel eight-offset outline above 1280 px); F7 cycles outlined → plain → off (samp's 2 → 1 → 0); Page Up / Down
  scroll; `UiOptions`: page size 10..=20 (`/pagesize`), timestamps `[hh:mm:ss]` with the text at
  `width("[19:58:34]") + 50` (`/timestamp`), font size −3..=5 (`/fontsize`, every UI font ±2 px per step); the
  scrollbar (10, 40, 20 × `(h + 1)·page − 60`) shows while scrolled up or while the input line is open.
* **Input line**: T or F6 opens (the T's own character is swallowed), Enter sends (`UiEvent::ChatSubmit`, the text
  or `/command`; samp-rs decides RPC 101 vs 50 and runs local commands), Esc closes, Up / Down walk a 10-entry
  history, Left / Right / Home / End / Backspace / Delete edit, 128 characters; box `min(800, 0.6·W)` wide at
  `(40, chatBottom)`, `14 + 1.5·h0` high; samp's DXUT edit box (§2.2), grey caret that does not blink.
* **Dialogs**: geometry of samp.dll 0x1006f500 (caption `mainH + 4`, list height 200..400, list width 400..800,
  minimum width 230, two buttons 100×30 at `w/2 − 110` and `w/2 + 10`, edit `14 + 1.5·h0`), background
  0xDC050505, caption bar from the skin with the title in GUI font 1 (0xFFD2D2D2), body 0xFFA9C4E4 (small font,
  outlined, one multi-line text: a colour code carries over `\n`), selection 0xFFB92228, list rows with colour
  codes; tab lists with up to 4 columns and samp's column widths, style 5 header row (small font, outlined);
  password masked with `*`; not drawn while the chat input is open. Keyboard: Up / Down /
  Page Up / Page Down / Home / End, Enter = button 1, Esc = button 0; mouse: buttons, row select, double click =
  button 1, wheel scrolls. Response = `UiEvent::DialogResponse { id, button, list_item, text }` (list: the
  selected row's first cell without codes; input: the text; ≤ 128 characters).
* **Nametags**: anchor = head (root + 0.7 m) raised `0.0475·d + 0.2`, drawn within the server's distance (70 m
  default), hidden behind buildings and objects unless the server disables the test (`CWorld::GetIsLineOfSightClear`
  0x56A490 with buildings + objects, samp's opcode 06BD flags), all off with `ShowNameTags(0)`; `Name (id)` in the
  player colour (small font, outlined) above samp's bars (health 0xFFB92228 on 0xFF4B0B14, armour 0xFFC8C8C8
  on 0xFF282828, 38.46 px per 100, health 8 px lower when armour shows; geometry of samp.dll 0x1006d0a0).
* **Chat bubbles** (`SetPlayerChatBubble`): ≤ 144 characters split like samp (36 characters, 12 backtrack), drawn
  centred above the nametag at `0.2 + 0.02·(n − 1) + (0.065 + 0.0125·(n − 1))·d` metres over the head (n = lines),
  outlined, within the bubble's distance, until its lifetime (game time) runs out.
* **3D labels**: centred lines at the projected point, small font outlined, codes and `\n`, wrapped at 400 px,
  draw distance per label, optional attachment to a ped, line-of-sight test when the label asks for it.
* **Textdraws**: sprites (font 4) at `position · (W/640, H/448)` sized by `TextSize`, tinted by the letter
  colour; text in samp's `font_params` (scale `W·lw/640`, `H·lh/448·0.5`, wrap, centre size, box, shadow or
  outline, proportional, alignment), samp's hit rectangles for `SelectTextDraw` (hover colour, click →
  `TextDrawClicked(id)`, Esc → `0xFFFF`).
* **Kill list**: 5 slots at `(trunc(0.75·W), trunc(0.3·H))` pulled left to fit, newest at the bottom, empty slots
  keep their space, step `iconH + 5` (iconH = aux + 12), killer right-aligned to `x + nickW`, icon box at
  `x + nickW + 3`, victim at `+ iconW` (31 px measured).
* **Scoreboard** (samp.dll 0x1006eab0 / 0x1006f0b0): 640 × 480 (800 × 600 above 800 px) centred, background
  0x960A0A0A, DXUT list box at (0, 60) with columns 0.085 / 0.4375 / 0.265625 of the width, rows in the player
  colours (row 0 selected, the row under the cursor selected), server name and `Players: N` (0xFFBEBEBE) and the
  headers (0xFF95B0D0) in the small font, outlined; click → `ScoreboardClicked(id)`. While it is open only the
  nametags and the scoreboard are drawn (no chat, labels, kill list, dialog, textdraws).
* **Class-selection panel** (samp.dll's GUI dialog 0x1026eaa4; samp-rs `Renderer::class_panel`, `ui-rendering.md`
  §4.2): 310 × 40 on the scoreboard background 0x960A0A0A at `x = (W − 310) / 2`, `y = H − 40 − 50`; DXUT buttons
  `<<` (10, 5), `>>` (110, 5), `Spawn` (210, 5), 90 × 30, GUI font 0, the usual hover look (moved by (−1, −2), red).
  Drawn after the chat input's GUI dialog, not while the scoreboard is open. A button fires as `CDXUTButton`: the left
  button goes down over it and comes up still over it → `UiEvent::ClassPanelClicked(ClassButton)`. While it shows,
  the cursor is up and the mouse belongs to the UI (samp's cursor mode 2); the keyboard stays with the game, because
  samp reads the class keys itself. `crates/sa-samp-ui/src/classpanel.rs`.
* **Cursor**: `mouse.png` (hotspot 0, 0) from the skin, else a drawn arrow; shown while a dialog, the scoreboard,
  textdraw selection, the class-selection panel or a cursor mode is active.

## 4. Input path

`sa-game` → `samp_input::filter(&mut InputState)` once per main-loop iteration (and in `--window` mode's
`screen::frame`): every platform `InputEvent` becomes a `sa_samp_api::input::WindowEvent` (Windows virtual-key
codes via `sa_platform::win32::key_info`, characters as Unicode, wheel × 120) and goes to
`NativeGame::window_event`: the UI first (`SampUi::handle_event`), then the client's `GameHooks::window_event`.
Consumed events never reach the game's message queue (key releases always pass, so no key sticks). samp's input
lock comes from `NativeGame::ui_input_lock()`: while the chat line or a dialog is open the held keys are cleared
(typing does not move CJ); while a dialog, the scoreboard, textdraw selection or `CursorMode::Locked` has the
cursor, mouse motion, buttons and wheel are cleared too (the camera does not turn). Open: showing / releasing the
OS pointer (`Input::set_cursor_visible`) so `MouseMove` events arrive while the pointer is captured.

## 5. API changes for the samp-rs pin bump (all additive; `API_VERSION` stays 1)

* New module `sa_samp_api::ui`: trait `SampUi` (`chat_add`, `chat_clear`, `show_dialog`, `set_nametags`,
  `set_label`, `set_textdraw`, `game_text`, `kill_entry`, `set_scoreboard`, `set_cursor_mode`,
  `select_textdraws`, `set_chat_bubble`, `set_options`, `wants_keyboard`, `handle_event`, `poll_events`), types `ChatKind`,
  `ChatMessage` (with `time: [u8; 3]`, the local arrival time), `UiOptions` (page size, timestamps, font size,
  nametag switch / distance / line of sight), `ChatBubble`,
  `DialogStyle` (+ `from_byte`), `DialogSpec`, `NametagAnchor`, `Nametag`, `TextLabel3d`, `TdAlign`,
  `TextDrawSpec`, `ScoreRow`, `CursorMode`, `UiEvent`.
* `Rgba::from_rgba_u32` (wire `0xRRGGBBAA`), `Rgba::from_argb_u32`, `Rgba::to_argb_u32`.
* `GameAdapter::ui(&mut self) -> Option<&mut dyn ui::SampUi>` with a default `None`: the original backend
  compiles unchanged and keeps drawing with D3D9.

How samp-rs uses it (step 11 of game-adapter.md §8, native backend only): in `GameHooks::frame` (any phase
before `After2d`), `if let Some(ui) = game.ui()` → forward chat RPCs 93/101 as `chat_add`, RPC 61 as
`show_dialog`, the per-frame nametag set from its remote players (`NametagAnchor::Ped` with the remote ped's
handle), RPC 36/58 as `set_label`, RPC 59 as `set_chat_bubble`, RPC 134/135 as `set_textdraw`, RPC 73 as `game_text`, RPC 55 as
`kill_entry`, the score list as `set_scoreboard`, RPC 83 as `select_textdraws`, `InitGame`'s nametag flags and
its own `/pagesize` / `/timestamp` / `/fontsize` state as `set_options`; then `poll_events()` →
RPC 101 / 50 / 62 / 83 / 23. samp-rs's local commands (`/q`, `/pagesize`, `/timestamp`, ...) stay in samp-rs.

### 5.1 API v4 (class-selection panel, 2026-11-14)

`SampUi::show_class_panel(bool)` and `UiEvent::ClassPanelClicked(ClassButton)` with `ClassButton { Previous, Next,
Spawn }`; `API_VERSION` 3 → 4 (a new required trait method and a new variant of a public enum). The only implementor
is `sa_samp_ui::Ui`; the original backend's `GameAdapter::ui()` stays `None`.

The native client (`sa-game/src/samp_net.rs`, samp-rs `frame.rs` / `classsel.rs` / `client/spawn.rs` rules): the
panel is shown on the first class-selection frame without an open dialog, kept when a dialog opens later, hidden
when class selection ends (the spawn); the class step takes the panel click every frame and, while a dialog is open,
does nothing else (this also holds back the first RPC 128, as samp); a click acts as its key in the same tick logic
(`<<` = Left → RPC 128 + sound 1053, `>>` = Right → RPC 128 + sound 1052, `Spawn` = Shift → RPC 129), with the same
2 s guard, 250 ms repeat and "class info received" gates; Shift does nothing while the chat input is open.

The browser page releases the pointer lock and sends absolute positions and clicks (as in the menus) while the UI
shows its cursor: the worker reports `uiCursor` (`sa_game::web::ui_cursor`) in its status.

## 6. Demo and evidence

```
SA_GAME_PRESENT_GAME=1 SA_GAME_SCRIPT_SKIP=1 SA_GAME_STUB=<STD-9 list>,0x680600=0/1,0x7331e0=0/0 \
  target/i686-unknown-linux-gnu/release/sa-game --game wine/gta-sa --start-in-world --frames 160 \
  --samp-ui-demo --present-dir DIR
```

(`0x680600` `CTaskSimpleInAir::ProcessPed` and `0x7331E0` are stubbed in addition to STD-9's list: both are
reached by the in-world frames on this base and are not registered yet. Some iterations still stop at the
unregistered `CDoor::Process` 0x6F4040 or `CColSphere::IntersectSphere` 0x410090 depending on frame pacing; the
number of playing frames varies from run to run, 2 to 86. Stubbing 0x6F4040 as `0/1` crashes later, so it is
not stubbed.) The demo installs the native adapter
with an empty client and plays samp-rs's part from the frame handler: sample chat (codes, player chat, a wrapped
line), nametags above CJ (and peds within 40 m) with a chat bubble, a label in front of the camera, two text textdraws and two
sprite textdraws (`LD_SPAC:white`, `loadsc2:loadsc2` loaded from `models/txd`), game text, three
kill-list rows; then, through **platform input events** (`samp_input`): T + typing + Enter, a tab list with
headers navigated with Down Down Enter, a password dialog typed and confirmed, the scoreboard clicked; finally
`set_options` (timestamps, page size 14) with F6 and Page Up (scrollbar). Log:

```
samp-ui-demo: event ChatSubmit("hello from the native client")
samp-ui-demo: event DialogResponse { id: 1, button: 1, list_item: 2, text: "MP5" }
samp-ui-demo: event DialogResponse { id: 2, button: 1, list_item: -1, text: "grove4life" }
samp-ui-demo: event ScoreboardClicked(2)
samp-ui-demo: 64 playing frames, 66 overlay frames, atlas uploaded: true, sprites: 2, 4 events
```

Evidence (not committed; Rockstar-derived pixels): `target/samp-ui-evidence/` — `01-chat-nametag-label-textdraws-killlist.png`,
`02-chat-input-typing.png`, `03-tablist-dialog-cursor.png`, `04-password-dialog.png`, `05-scoreboard.png`,
`06-chat-after-events.png`, `07-timestamps-pagesize-scrollbar.png`, `00-contact-sheet.png`, `run.log`. Where the sky is still drawn wrong (STD-9 §15.4)
the frame is not cleared, so text that moved (chat after new lines) leaves earlier frames' pixels there; the demo
holds its echo lines back until the dialogs are done to keep those frames clean. This is not an overlay effect.

### 6.1 Comparison with the original client

```
LANE=2 SA_ROOT=~/sa-engine E2E_RES=800x600 tools/e2e/samp-ui-ref.sh       # original gta_sa.exe + samp.dll
SA_SAMP_DIR=~/sa-engine/re/samp/client SA_SAMP_UI_SCENE=ref <demo command above> --frames 200
```

`samp-ui-ref.sh` runs the original exe with samp.dll 0.3.7-R4 (no sa_hook) on the lane's headless gamescope
against a private open.mp copy with `tools/e2e/samp/sampui.pwn`, which shows fixed content (connect lines, server
lines with colour codes, player chat, a 3D label, textdraws of fonts 0–3 with outline / shadow / box / alignment,
two sprites, game text, four kill-list rows; then dialog styles 0–5 with text typed or the third row selected, the
chat input, the scoreboard, F7) and takes screenshots. `SA_SAMP_UI_SCENE=ref` (`samp_ui_scene.rs`) shows the same
content in the engine, one step every 4 playing frames. Side-by-side PNGs (original | engine, full frames and 2×
crops per element) are in `target/samp-ui2-evidence/sbs-d/` (not committed). Status at 800 × 600:

| element | status | remaining difference |
|---|---|---|
| chat lines (colours, codes, pitch, margins, widths) | matches | glyph hinting (lighter strokes) |
| chat outline / F7 plain | close | outline from unhinted glyphs |
| chat input box + scrollbar | matches | — |
| dialogs 0–5 (skin, caption, buttons, body, list, selection, scrollbar, edit, headers) | close | ≤ 1 px vertical on GUI-font rows / buttons; dialog width ±4 px from text widths |
| scoreboard | close | HUD / radar not hidden |
| kill list | close | weapon icons are labels (GTAWEAPON3 not rasterised) |
| textdraws, game text | matches | drawn by the game's own CFont (same code path) |
| 3D label | close | position depends on the world (no common camera) |
| nametags + bars | not compared | the open.mp NPC is flagged NPC, samp draws no tag for it (needs a second real client) |
| cursor | not compared | hardware cursor not in screenshots; engine draws `mouse.png` |
| class-selection panel (§6.2) | matches except labels | background, rims, hover shift and colours identical to the pixel; GUI font 0 labels about 10 % narrower |

### 6.2 Class-selection panel against the original (2026-11-14)

Both clients on the same open.mp server (UDP 7813, the same class camera, 12:00, weather 10) at 800 × 600: the
original (`gta_sa.exe` + samp.dll 0.3.7-R4 under Wine on lane 6, xdotool moves and clicks on the gamescope display,
gamescope screenshots), the browser build (headless Brave, GPU, `tools/web/headless.mjs --pointer`, the worker's
canvas snapshots) and native sa-game (`SA_GAME_POINTER`, `--present-dir`). The scene outside the panel is identical in
all three. Inside the panel (330 × 60 px around it), outside the label glyphs and the engine-drawn cursor, the largest
difference is 22 levels, all of it on pixels next to the glyphs; the panel background (0x960A0A0A over the scene), the
button faces and rims, the red hover face and fill and the (−1, −2) hover shift are equal to the pixel. Remaining:
GUI font 0 labels (`Spawn` 51 px wide in the engine, 57 px in the original; `<<` 18 vs 21) — the engine maps cell
height 20 to 17 ppem with the rule calibrated on the main font (14 → 12 ppem, chat lines match to the pixel), while
Wine's GDI renders samp's GUI font (quality 0) about 12 % larger; the same applies to every DXUT button, edit box
and list label (dialogs, scoreboard). The worker's canvas snapshot PNGs carry the back buffer's alpha and are
un-premultiplied by `convertToBlob`: multiply RGB by alpha / 255 to get the back buffer bytes before comparing.
Evidence (not committed): `target/classpanel-evidence/` in the SAMP-CLASSPANEL worktree.

## 7. Tests

`cargo test -p sa-samp-ui` (44; class panel: layout and hit tests, draw / hover, DXUT press-release clicks,
scoreboard precedence, cursor; skin mip chain): colour-code parse / strip / runs (samp's cursor walk), pixel wrapping with
colour carry, player-chat split, chat capacity / truncation / wrap / layout / scrolling / F7 / timestamps /
page size / scrollbar, input history and
submit, edit caret / capacity / password, dialog geometry (message box, input, list, tab list with headers),
list keyboard and mouse navigation, double click, responses, nametag bar geometry (samp's measured values),
nametag projection / raise / culling / rules (switch, distance, line of sight), bubble wrap / raise / expiry, label centring and distance, textdraw params and hit rectangles, sprite sources (`txd:name` rules) and rectangles, kill
list and scoreboard, the full `Ui` state machine (T swallowing, dialogs taking the keyboard, textdraw selection
and Esc, game-text filtering, layer order), the atlas (every glyph present, Arial-like widths, both outlined variants, font size table).
`sa-samp`: conversions of the renderer (1); `sa-game`: platform → window event mapping and the input filter (2).
Clippy `-D warnings`: sa-samp-ui, sa-samp-api, sa-samp on host, i686-unknown-linux-gnu and wasm32-unknown-unknown;
sa-game (all targets) on i686-unknown-linux-gnu and host; sa-core (lib) on i686. `sa-core --all-targets` on i686
fails on a pre-existing `deref_addrof` in `camerasize.rs`'s tests (not touched here).

## 8. Open items

1. **Model previews** (textdraw font 5): need `render_model_preview` (an off-screen RW scene). Not drawn yet.
   Sprite textdraws (font 4) are drawn.
2. **Kill-list weapon icons**: samp draws them with the GTAWEAPON3 font (`gtaweap3.ttf`, a loose file in the
   user's GTA folder, aux + 8 / aux + 12 px); the engine shows a short label in a black box of the same place.
   Next step: rasterise `gtaweap3.ttf` at run time like the Arial lookup (samp_assets.rs) into the atlas.
3. **Nametag AFK icon** (SAMPAUX3 glyphs): shown as "AFK" text. Nametags of drivers of RC vehicles anchor at
   the vehicle in samp; samp-rs can pass `NametagAnchor::World` for them.
4. **Chat log file**: samp-rs keeps it.
5. **The DXUT look** comes from samp's `sampgui.png` when it is found (§2.2); otherwise flat rectangles.
   Remaining pixel differences against the original (§6.1): glyphs are not hinted (ab_glyph), so text looks
   slightly lighter and thinner than Wine's hinted GDI text and single widths differ by ≤ 1 px (a 400 px chat
   line matches to the pixel); GUI-font controls sit up to 1 px off vertically; the HUD and radar are not hidden
   while the scoreboard is open or the chat is off (samp's 0xBA6769 / 0xBAA3FB writes, not done yet).
8. **Reference resolutions**: the reference run (§6.1) gets GTA's default 800 × 600 video mode; other modes need
   the lane's `gta_sa.set` written first. Under a larger window (e.g. 800 × 600 stretched to 1280 × 720 by
   gamescope) samp centres dialogs and sizes the chat input by the window's client rectangle, not the video mode.
   The hardware cursor (`mouse.png`) is not in gamescope screenshots, so the cursor is checked by code only.
9. **GUI font 0 size** (§6.2): button / edit / list labels render about 12 % narrower than Wine's GDI rendering of
   samp's GUI font (cell height 20, quality 0); the main and small fonts match. Next step: measure the GUI fonts'
   ppem in the reference (one glyph run per size) and give the GUI fonts their own cell → ppem rule.
6. **Menus** (`ShowMenu`, GTA's `CMenuSystem`) stay on `hud::Menus`, not this UI.
7. **wasm32**: the UI crate and the backend build; `sa-game` itself does not target wasm32 yet.

## 9. Proposed ROADMAP / WORKLOG rows (for the main session)

| ID | Task | Status | Acceptance | Notes |
|---|---|---|---|---|
| SAMP-UI | Engine-drawn SA:MP UI (chat, input, dialogs, nametags, labels, textdraws, game text, kill list, scoreboard, cursor) for the native backend | in-progress | samp-rs on the native backend shows its UI through `GameAdapter::ui`, look and behaviour as samp 0.3.7 | 2026-11-12: `crates/sa-samp-ui` (state + layout + input → draw list, 38 tests), `sa-samp::overlay` (draws through `CSprite2d::DrawRect`, RW Im2D glyph quads over one RW raster, `CFont`, `CMessages::AddBigMessage`, `CSprite::CalcScreenCoors`), API `sa_samp_api::ui` (additive), Liberation Sans Bold (OFL) atlas, `sa-game --samp-ui-demo` with platform-input-driven chat / dialogs / scoreboard (evidence `target/samp-ui-evidence/`). `FramePhase::Present` dispatch in `Game::Idle`. Open: model previews, weapon icons, AFK icon (docs/samp/overlay.md §8) |

WORKLOG entry (proposal): "SAMP-UI: engine-drawn SA:MP overlay. New crate sa-samp-ui (renderer-independent UI
state, layout and input handling following samp-rs's samp-ui spec), sa-samp overlay module (draws through
ported CSprite2d / RW Im2D / CFont / CMessages, world → screen with CSprite::CalcScreenCoors), additive API
module sa_samp_api::ui + GameAdapter::ui, Liberation Sans Bold (OFL 1.1) glyph atlas with baked outline,
sa-game platform input → UI (samp_input) and --samp-ui-demo. Verified: 38 + 1 + 2 host tests; clippy -D warnings
host / i686 / wasm32 (UI, API, backend), host / i686 (sa-game); demo run on the user's install (release i686,
--start-in-world, STD-9 stubs + 0x680600, 0x7331E0): 4 UI events from platform input, PNGs in
target/samp-ui-evidence/."

## 10. One UI implementation (SAMP-UI-DEDUP, 2026-11-14)

User rule (2026-11-14): no duplicated code, abstraction wherever it applies: one SA:MP UI, samp-rs's own,
drawing through a backend trait with two implementations (samp-rs's D3D9 code on the original exe, the ported
engine natively). This section is the inventory taken before the change and the design that replaces
`crates/sa-samp-ui`; it supersedes §1–§5 where they describe sa-samp-ui and the `SampUi` API.

### 10.1 Inventory: what sa-samp-ui duplicated

samp-rs has the UI three times over before this change: the logic in `samp-ui`, the session / state machine in
`samp-client/src/ui/core` (`UiCore`: RPCs, routed keys, local commands, cursor requests), and the drawing in
`samp-client/src/ui/{render,glue,dxut.rs}` (D3D9 / D3DX / DXUT, Windows only). sa-samp-ui (4,915 lines) re-did
all three for the engine. Module by module (D = duplicate of samp-rs, E = genuinely engine renderer code):

| sa-samp-ui module | duplicates | engine-only part |
|---|---|---|
| `chat.rs` (583) | D: 100-entry window, player-chat 72/12 split, 144 cut, control chars, F7 modes, page size, timestamps, line layout (`samp_ui::chat::ChatWindow::layout`), input line + history (`samp_ui::input::ChatInput`, `box_rect`), chat scrollbar (`render/chat.rs chat_gui` + `dxut::ScrollBar`) | — |
| `colour.rs` (176) | D: `{RRGGBB}` parse / strip / per-glyph colouring / runs, wire RGBA → ARGB (`samp_ui::colour`) | `last_colour` (colour carried over a pixel wrap, only needed by its own label wrapping) |
| `text.rs` (134) | D: control chars, `split_line` (`samp_ui::text`) | `wrap_pixels` (400 px label wrap: not samp behaviour, §10.4) |
| `edit.rs` (153) | D: single-line edit (`samp_ui::edit::LineEdit`, which also has selection, word moves, insert mode, clipboard) | — |
| `dialog.rs` (572) | D: all six styles, row / cell parsing, geometry 0x1006f500, keyboard, response (`samp_ui::dialog`); mouse buttons / row select / double click (`glue/input.rs mouse_up`); drawing (`render/panels.rs dialog`) | — |
| `panels.rs` (319) | D: kill list (`samp_ui::deathwindow` + `render/panels.rs death_window`), scoreboard (`samp_ui::scoreboard` + `render/panels.rs scoreboard` + `glue/input.rs scoreboard_click`) | the drawn arrow cursor (no `mouse.png`) |
| `world.rs` (510) | D: nametag bars / name rect / raise (`samp_ui::nametags`, `render/world.rs`), bubbles (`samp_ui::bubbles`, `glue/overlays.rs`), 3D labels (`render/world.rs text3d`) | `WorldView` (projection, LOS, ped positions: the backend's) |
| `textdraw.rs` (323) | D: font params, hit rects, selection (`samp_ui::textdraw`), sprite `txd:name` rules (`samp-client ui/textdraws.rs`) | — |
| `classpanel.rs` (151) | D: geometry and hit test (`render/chat.rs class_panel`, `glue/input.rs mouse_up`) | — |
| `skin.rs` (408) | D: skin element rects and colours, caption / button / scrollbar / edit box / list box renders (`dxut.rs`, `render/panels.rs list_box`) | `mip_chain` (D3DX's box-filtered mip levels for the skin raster) |
| `font.rs` (397) | D: `FontId`, height table (`samp_ui::fonts`), `Measure` (`samp_ui::fonts::TextMeasure`) | `FontAtlas` (ab_glyph raster, GDI ppem rule, baked outline): the engine's font backend |
| `draw.rs` (262) | — | `DrawList` / `Cmd`: what the engine draws; `coloured` / `coloured_lines` emulate D3DX `DrawText` |
| `ui.rs` (872) | D: `UiCore` (+ `samp_ui::keys` routing) and the Present order of `glue/present.rs` | — |

samp-rs itself also recomputed what samp-ui already had: `render/panels.rs` derives the scoreboard rectangle,
columns and death-window origin by hand next to `samp_ui::scoreboard::layout` / `samp_ui::deathwindow::origin`, and
`dxut.rs` holds the skin rects and DXUT control geometry (scrollbar thumb, edit-box frame, button hover shift) that
are renderer-independent.

### 10.2 Design

* **Backend trait** `sa_samp_api::ui::UiBackend` (replaces `SampUi`; API v5). It sits at the level samp-client's
  render code draws: D3DX sprites as batches (`UiSprite`: text, chat, blit, GUI, death window, nametags, 3D
  text), D3DX fonts (`UiFont`: main / small and their outline twins, GUI 0 / 1, death-window names, GTAWEAPON3 icon /
  backdrop, SAMPAUX3 20 / 22) with `DrawText` (format flags `dt::*`, `DT_CALCRECT` measures) and the colour-code
  wrapper's per-glyph colours, DXUT (`dialog_begin` / `dialog_end` with the uniform background, skin sprites,
  GUI text ANSI and UTF-16, solid rectangles, GDI widths), the nametag bar painter (pre-transformed colour quads),
  projection, the video / client size, the cursor position and textdraw printing (`CFont` state + `PrintString`,
  TXD sprites). Defaults on the trait carry the composite steps both backends share (the outline passes).
* **One renderer**, in samp-rs: `samp-client/src/ui/render` becomes platform-independent and generic over
  `&mut dyn UiBackend`: nametag bars and names, bubbles, labels, chat (lines, scrollbar, input box), dialogs, the
  DXUT list box, the scoreboard, the death window, the class-selection panel, textdraws, the F5 / audio-title texts.
  The per-frame pass and click routing that `glue/present.rs` and `glue/input.rs` held (Present order, dialog
  layout cache, chat input first visible character, class panel, dialog / scoreboard / class-panel clicks with
  double click) move to a platform-independent `ui::session` (`UiSession`, owns the `UiCore`). The Windows glue
  keeps only Win32 work (screenshots, cursor-mode ops, `GetAsyncKeyState`, the clipboard, the device proxy).
* **samp-ui** gains what both backends need and samp-ui lacked: `classpanel` (geometry, hit test, labels) and
  `dxut` (skin element rects and colours, scrollbar / edit-box / button geometry).
* **D3D9 backend**: samp-client's `Renderer` (D3DX objects, render-target chat cache, plate painter, object editor,
  logo, lost / reset) implements `UiBackend`; each trait method is the D3D helper the render code called before, so
  the D3D call stream does not change.
* **Engine backend**: `sa-samp/src/overlay` implements `UiBackend` on the ported engine (`CSprite2d::DrawRect`, RW
  Im2D glyph quads over the glyph atlas, the skin raster with its mip chain, `CFont`, `CSprite::CalcScreenCoors`,
  `CMessages::AddBigMessage`). The atlas and mip-chain code move there from sa-samp-ui; `DrawText` is emulated from
  the atlas metrics (line height = the font's cell height, as D3DX's "Y").
* **Native client**: `sa-game/src/samp_net.rs` owns a `UiSession`, feeds it the RPCs (`UiCore::on_rpc`), routes
  `WindowEvent`s to it (mapped to `samp_ui::keys::Event`) and draws it at `FramePhase::Present` (textdraws at
  `After2d`) through `game.ui()`. The demo / reference scene drive the same `UiCore`.
* `crates/sa-samp-ui` is deleted.

### 10.3 What moved where

| piece | before | now |
|---|---|---|
| backend trait | — (engine-owned `SampUi` state API) | `sa_samp_api::ui::UiBackend` (API v5); `GameAdapter::ui()` returns it |
| UI pass (chat, nametags, bubbles, labels, dialogs, list box, scoreboard, death window, F5, audio title) | `samp-client/src/ui/render` (D3D only) + sa-samp-ui | `samp-client/src/ui/render/{mod,chat,panels,world,text,gui}.rs`, platform-independent, generic over the trait |
| DXUT controls (caption, button, scrollbar, edit box, list box) | `samp-client/src/ui/dxut.rs` + `sa-samp-ui/src/skin.rs` | drawing: `render/gui.rs`; skin rects / colours / formats and geometry (`ScrollBar::parts`, `edit_rects`, `button_look`, `caption_rects`): `samp_ui::dxut`; `dxut.rs` keeps only the D3D primitives |
| class-selection panel | `render/chat.rs class_panel` + `sa-samp-ui/src/classpanel.rs` | geometry / hit test / labels `samp_ui::classpanel`; drawn by `render::class_panel`; shown and clicked in `ui::session` |
| textdraw pass | `samp-client/src/ui/textdraws.rs` (D3D) + `sa-samp-ui/src/textdraw.rs` | `render/textdraws.rs` (generic); the `txd:name` rule `samp_ui::textdraw::sprite_source`; the `CFont` / TXD calls per backend |
| per-frame pass, dialog layout cache, input caret, clicks (dialog buttons, list double click, scoreboard, textdraws, class panel) | `glue/present.rs`, `glue/input.rs` (Windows) + `sa-samp-ui/src/ui.rs` | `samp-client/src/ui/session.rs` (`UiSession`) |
| host steps on an adapter (frame entry, After2d, Present, window events → samp's WM routing incl. TranslateMessage's `WM_CHAR`, cursor modes via `InputLock`) | — | `samp-client/src/ui/host.rs` (`UiHost`): sa-game's native client and the demo |
| sending the UI's messages | `glue/session.rs send_one` | `ui::core::send_outgoing` (both hosts) |
| edit-key mapping | `wndproc.rs edit_key` | `samp_ui::edit::EditKey::from_vk` |
| scoreboard / death-window geometry | hand-computed in `render/panels.rs` next to unused samp-ui copies | `samp_ui::scoreboard::layout(w, h, small_h, players_w)`, `samp_ui::deathwindow::origin` (unused `DeathWindow::layout` deleted) |
| D3D9 backend | `render/mod.rs Renderer` | `ui/d3d/renderer/{mod,backend,fontset,editor}.rs` (`impl UiBackend for Renderer`; chat render target, plate painter, object editor, lost / reset stay there) |
| engine backend | `sa-samp/src/overlay` + sa-samp-ui (font, draw, skin) | `sa-samp/src/overlay/{mod,draw,font,skin,render}.rs`: `impl UiBackend for Overlay`, D3DX `DrawText` layout on the atlas, atlas of 9 fonts (UI fonts, `gtaweap3.ttf`, `sampaux3.ttf` from the user's install, `●` for DXUT's password mask), skin mip chain |
| native client UI | `samp_net.rs` translated RPCs into `SampUi` calls | `samp_net.rs` feeds every RPC to `UiCore::on_rpc` and sends `take_outgoing()` |

What is not shared 1:1, and why: the Windows glue keeps its own steps around `UiSession` (screenshot,
`GetAsyncKeyState` F1 / F5 / F10, HUD flags and cursor ops patched into gta_sa.exe, nametag and bubble gathering from
raw game memory with samp's script-opcode LOS test, model previews, menus, the object editor): they are the original
exe's side of things the engine reaches through other adapter traits. The native host has no F5 / F10 overlays, F1
help, HUD flags, remote-player nametags / bubbles (the native client has no remote players yet; the demo builds them),
model previews or menus yet (§10.6).

### 10.4 Behaviour differences found, and their resolution

Where the engine-only UI and samp-rs differed, samp-rs (its spec `ui-rendering.md`, measured against samp.dll) wins.
Every change of engine pixels this caused:

1. **Chat paging**: the old UI clamped Page Up at the oldest stored line; samp's chat is a 100-slot ring
   (samp.dll 0x100672d0), so Page Up from the bottom shows the empty slots above the first message.
2. **Password mask**: `*` → U+25CF `●` (DXUT's `DrawTextW` mask, `samp_ui::edit::PASSWORD_MASK`).
3. **Death window**: the weapon "icons" were short labels in black boxes; now the GTAWEAPON3 glyphs of the user's
   `gtaweap3.ttf` (backdrop `G` in black, the reason glyph white / connect blue / disconnect red) with the font's own
   metrics (icon width 32 px instead of the 31 px stand-in: names move by 1 px). Without the file: no icons, old metrics.
4. **Death-window origin**: the spec says `round(0.75·W)`; samp-rs's renderer truncates (`_ftol`, matched by its D3D
   call-stream comparison). Truncation kept; identical except where `0.75·W` or `0.3·H` ends in .5 (e.g. W = 1366).
   samp-ui's unused `DeathWindow::layout` (rows from the top, rounding) contradicted both and was deleted.
5. **AFK nametag**: the text "AFK" → samp's SAMPAUX3 glyphs (`C` backdrop, `E` icon) from `sampaux3.ttf`, with
   `nametag_status` on (the default).
6. **3D labels and chat bubbles**: the old UI wrapped labels at 400 px and centred the block vertically on the point;
   samp's 3D-text painter draws from the projected point downward (`[x, y, x+1, y+1]`, `DT_CENTER`), no wrap; each
   line at `x + (1 − w) / 2` (integer division) instead of a float rounding (≤ 1 px).
7. **Scoreboard**: one click selected and answered; now DXUT's list: a click selects, a double click sends RPC 23
   and closes; the selection no longer follows the hover; opening sends RPC 155 (samp's refresh).
8. **Tab lists**: runs of tabs are one separator, the column count is the first row's cell count, rows ≤ 256 and
   cells ≤ 128 characters, titles ≤ 64; Page Up / Down move by page − 1 (DXUT). The reference dialogs do not change.
9. **Dialog bodies with tabs**: tabs had no width; now `DT_EXPANDTABS` with stops every 8 average character widths
   (the average taken as the width of `x`, an approximation of GDI's `tmAveCharWidth`).
10. **Cursor and input lock** follow samp's cursor modes (`InputLock`): the chat input locks the mouse and shows the
    cursor (mode 2), the scoreboard mode 3; the old UI showed no cursor while typing.
11. **Edit boxes**: samp-ui's DXUT edit (selection, Ctrl word moves, Insert, clipboard requests); Backspace / Enter /
    Esc arrive as samp reads them (`WM_CHAR` after the key-down; `UiHost` makes it up when the platform sends none).
12. **Game text**: one long-lived buffer as samp (was one per style), `ClearPrints` first, Latin-1 bytes
    (`NativeGame::big_message` now encodes GXT text as Latin-1).
13. **`DT_VCENTER` without `DT_SINGLELINE`** (DXUT's button / edit / caption formats) centres the block as D3DX does
    (the original's pixels), not as GDI.
14. **Class-panel click**: the old UI required press and release over the button (DXUT); samp-rs's rule is the
    release (as its Windows glue). Kept; press tracking is open for both backends.
15. Unchanged natively (open, as before): HUD / radar not hidden while the scoreboard is open; no `~k~` expansion in
    chat lines; model previews (font 5) take the text path.

### 10.5 Evidence (not committed; Rockstar-derived pixels)

* **UI layer, old vs new** (`target/uicmp/` in the SAMP-UI-DEDUP worktree builds the old sa-samp-ui of 538d7dc4 and
  the new pass on the engine backend from the same content and rasterises both command lists with one software
  rasteriser onto one background; `target/pix-evidence/uicmp/*.png` = old | new | differing pixels, `*.old.txt` /
  `*.new.txt` the lists): the chat lines, the open chat input with its scrollbar, all six dialog styles (list
  selection, typed input), the scoreboard, the plain chat after F7 and the class-selection panel with `>>` hovered are
  identical to the pixel; the only differences are the death window (3313 px, item 3) and the password mask (576 px,
  item 2).
* **Native join** against open.mp (UDP 7813, `SA_GAME_POINTER` hover and click; `target/pix-before/join` vs
  `target/pix-after/join`): the class-selection panel region is 0 px different, hovered `>>` included; the chat region
  differs only where trees sway; the `<<` click requests class 2 with sound 1053 as before.
* **Demo / reference scene** (`--fixed-step 33`; each build is deterministic, two runs equal): `target/pix-before/{d1,ref}`
  vs `target/pix-after/{d1,ref}`. The world does not line up between the builds (the load takes 7 more iterations and
  the input lock differs, item 10), so whole frames are not compared; they show the items above. All UI events still
  arrive (chat line, list answer `MP5`, password, scoreboard double click → RPC 23, the reference's six Esc answers).
* The D3D9 backend builds and passes clippy for i686-pc-windows-gnu; its call stream was not re-measured on the
  original exe in this step. Each trait method is the D3D helper the pass called before, with the same arguments and
  counts, in the same order. One behaviour change on that path: textdraws now need the renderer object, which only
  matters when D3DX failed to load.
* Browser: not run in this step.

### 10.6 Open items

The browser run of the new pass; the D3D call-stream diff on the original exe (`tools/trace/d3d_diff.py`); press
tracking for DXUT buttons; the native host's F1 / F5 / F10, HUD flags, remote-player nametags and bubbles, model
previews and menus; GUI font 0 size (§8 item 9).

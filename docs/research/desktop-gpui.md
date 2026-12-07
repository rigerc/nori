# Desktop on GPUI

Internal planning note, not published. Written 2026-12-07 against `master` at `b0ba8963`, with the
owner's decisions recorded at the end (settled 2026-12-07). It is a plan: no work has started.

## The proposal in short

Replace the Slint desktop client with one built on **gpui-ce** (a community fork of Zed's GPUI on
crates.io) and **gpui-ce/gpui-component** (Longbridge's gpui-kit rebased onto gpui-ce). The pages are
composed from gpui-component's components, skinned with Nori Seasons; only the pieces the library lacks
(the glass pills, the seal, the sketch shapes, cover art, the seek bar, the lyrics blur, the EQ curve)
are drawn by us. Write it from scratch as a new crate beside the old one, and swap the two once the new
one reaches parity. Rules the rewrite finds in the client move down into `crates/host` or the core.
Phase 1 ends with a performance gate on the real crate; if it fails, the migration stops there and Slint
stays.

What it gains:

- **The design without a compositor of our own.** gpui-ce's Linux renderer blurs what lies behind an
  element (`backdrop_filter`), blurs an element (`filter`) and fades edges (`overflow_fade`). These
  replace `compositor.rs`, `compositor/gl.rs` and `glass.wgsl` (about 3.7k lines of our own GPU code).
- **One language for the client.** The 16.5k lines of `app.slint` and the roughly 1,900 calls between
  Rust and Slint in `app.rs` become plain Rust.
- **The controls come built.** Buttons, icon buttons, tabs, switches, sliders, text fields, menus,
  popovers, sheets, dialogs, tooltips, the title bar, settings rows, the virtual list and the data
  table, each with its state, keyboard handling, AccessKit tree and headless tests. Nori writes the
  skin, not the machinery, and keeps its own drawing only where the design has no counterpart.
- **Accessibility.** gpui-ce builds an AccessKit tree. Today the custom Slint platform probably never
  hands the 57 `accessible-*` properties in `app.slint` to AT-SPI, since AccessKit isn't in
  `Cargo.lock` (not yet tested with Orca).

What it costs:

- A full rewrite of the client: 25 views, about 150 Slint components, about 235 tests.
- **Every frame redraws the whole window and blurs again.** Today a seek-bar step repaints about 2 % of
  the player and reuses the blurred page. Phase 1's gate measures this before any page is built.
- **Desktop fixes from upstream norifm/nori no longer apply** and become ports by hand.
- **The look now rests on a library.** Every borrowed component ships shadcn's geometry, motion and
  hover states; each needs a Seasons pass, and each upgrade can move what the pages look like. That
  restyle is the price of not writing the machinery, and it is bounded by the theme plus a wrapper per
  component.
- **Dependence on two small projects.** gpui-ce has one crates.io owner. gpui-component was ported once
  and hasn't synced with Longbridge since 2026-10-01, and now nearly every screen sits on it.

## The stack

One dependency, pinned exactly, as `slint = "=1.18.1"` is today:

```toml
gpui_ce_kit = "=0.3.0"                     # lib gpui_kit: re-exports gpui, base, component, platform, assets
gpui_ce_kit = { version = "=0.3.0", features = ["test-support"] }   # dev-dependency
```

- **What the kit carries:** `gpui-ce` 0.3.0 (lib `gpui`, x11 and wayland by default), `gpui_ce_platform`,
  `gpui_ce_components_base` (lib `gpui_base`), `gpui_ce_components` (lib `gpui_component`) and
  `gpui_ce_components_assets` (the icon set). `use gpui_kit::*` is GPUI; the layers are
  `gpui_kit::base`, `::component`, `::platform`, `::assets`.
- **Features off:** `inspector`, `tree-sitter`, `tree-sitter-languages` and `decimal`. The component
  crate's other dependencies (markdown, resvg, rust-i18n, lsp-types, notify, ropey) stay, since they are
  not optional.
- **Wiring:** `gpui_kit::init(cx)` runs base and component init; `gpui_kit::application().run(...)` opens
  the platform. The Seasons theme is then written into both `gpui_component::Theme` (colors, tokens,
  radius, `radius_lg`, fonts, `shadow: false`, `focus_ring: false`, scrollbar and list settings) and
  `gpui_base::Theme` (semantic tokens, scrollbar mode, motionless default). The icon assets stay for the
  glyphs the components draw themselves (chevrons, checks, close); nori's own SVGs are separate.
- **Linux blur, read in the source:** `crates/gpui_wgpu/src/wgpu_renderer/filters.rs` shrinks the
  region, runs a two-pass Gaussian (horizontal, then vertical) and draws the result back inside the
  element's rounded clip. It has not yet run on our GPUs.
- **Fallback:** none planned. sonorahq/gpui at revision `027d9db` (the fork behind the Sonora music
  client) has a richer blur: nested blurs, `fade_edges`/`fade_sides`, a path for machines without a
  graphics card, and a debug overlay. It isn't on crates.io (git revision only) and gpui-component
  doesn't build against it, so the owner chose gpui-ce alone. If gpui-ce's blur measures too slow, the
  fix is a patch to its filter pass, offered upstream, not a second fork.
- **Not used:** Longbridge's `gpui-kit` (the crate on crates.io by that name), which sits on
  `gpui-pre` and has no blur behind elements. The `gpui_ce_kit` this plan uses is its port to gpui-ce;
  both libraries call themselves "GPUI Kit", so the crate names are what tell them apart.

## What stays, what goes, what's new

**Stays as it is:** the core, `crates/host`, the engine, `nori-look` (colors, seek bar steps, lyric
pacing), `nori-covers`, `nori-settings`, `nori-output-cpal`, `nori-http`, `nori-mpris`,
`nori-sign-in-window` (wry/tao), and the words: `words.rs`, `i18n_gen.rs` and the string catalogs.

**Moves over as logic, redrawn:** `look.rs` (the roles for each season, for a plain page and for a page
that wears a cover), `lyrics.rs`, `form.rs`, `setup.rs`, `settings.rs` (the core's `settings_pages`,
worded), `eq.rs`, `home_add.rs`, `app/smart.rs`, `support.rs`, `motion.rs` (moving covers decoded
on their own thread), `session.rs` (`Msg`s from the host), and `control.rs` (the test-control socket,
same protocol, so `tools/desktop-app.py` and `tools/desktop-tour.py` keep working).

**Goes:**

- `crates/desktop-ui` (the whole crate)
- `compositor.rs`, `compositor/gl.rs`, `glass.wgsl`
- the Skia text measuring in `sung.rs`: GPUI's text layout measures word by word
- the `slint`, `i-slint-*`, `skia-safe` and `winit` dependencies
- `menu.rs` and the macOS parts of `icon.rs`, which go with nori-91x.1 anyway

**New:** `crates/desktop-gpui` (package `nori-desktop-gpui`) while both clients exist; inside it,
`seasons/`, the skin over the library's components (Phase 1). At the swap the crate becomes
`crates/desktop`, package `nori-desktop`.

**Rules to move into `crates/host` while rewriting.** For each function of `app.rs` (13.9k lines), ask
whether it draws or decides. Whatever decides moves to the host and gets tested there, and the terminal
client calls it too. Write down each move in the bead of the page it came from.

## Phase 1: foundation

Settle these before any page, so that pages only fill in:

- **App shell:** one window. The title bar is the component library's own (`title_bar`), restyled, over
  gpui-ce's `WindowDecorations::Client`, matching upstream's 4027e8ca title bar. Close, minimize, resize
  and the single-instance handoff go through `nori_host::desktop::instance`. Closing quits, as today,
  with the same save of the volume and the queue first; there is no tray.
- **Bridge to the host:** `session.rs`'s `Msg` inbox feeds GPUI entities through a channel read on the
  main thread. Work stays on the executors of `nori-tasks`, and nothing blocks the UI thread (Performance
  rules).
- **Theme:** `look.rs`'s roles become one function that writes both theme globals: page, surface, ink,
  accent and on, every other grey a fixed share of ink, the cover colors, Midnight, `shadow: false`,
  `focus_ring: false`, the radii, Inter and Literata, the scrollbar and list settings. Nothing keeps the
  library's default colors or sizes.
- **Type and glyphs:**
  - Embed Inter and Literata.
  - Check font fallback for 春 夏 秋 冬 and the 好 seal under Parley. Embed a CJK subset if the system
    can't be relied on.
  - `icons.slint`'s glyphs become SVG assets; the library's icon assets cover the glyphs its own
    components draw.
- **Motion:**
  - Turn the library's motion off globally (`reduce_motion`) and drive the two motions the design keeps
    (`itemMotion`, the `sketch` shimmer) from `crates/look`'s pacing.
  - The Motion setting switches every flourish to a direct change.
  - Panels open as sheets over the page, which doesn't move.
- **The Seasons skin:** one module with a wrapper per borrowed component, so pages never touch raw
  library widgets. For each one: the Seasons geometry and colors the theme can't express (pills, the
  paper steps, hover and pressed states, the concentric corners), the variants nori uses, and a test plus
  a screenshot.
  - **Borrowed and restyled:** Button (Capsule, TextButton, IconButton, player controls), Tab, Switch
    (Toggle), Slider, Input and NumberInput (Field, search), Popover, Menu and its items (MenuSheet,
    the columns popup), Sheet, Dialog and AlertDialog (the dialog lines), Tag (Chip), Tooltip, Scrollbar
    (SlimScrollBar), TitleBar, Setting (settings rows), Progress, Skeleton and Shimmer (the sketch and
    the loading placeholders), VirtualList, DataTable with TableDelegate, Menu/ContextMenu for song and
    collection menus.
  - **Drawn by nori, on top of the library's base pieces:** the glass pills, the 好 seal, Art (cover),
    the seek bar and its mix-out band, the player's transport, the lyrics focus blur and word timing,
    the EQ curve, Stats' plates and Support's stamp book.
  - **Checked against Seasons:** hover, pressed, focus and disabled states of every borrowed control;
    nothing gains a shadow, a fill of the accent that the design doesn't ask for, or motion.
- **Tests and tooling:**
  - the test-control socket (`--features test-control`)
  - screenshots from the headless renderer, in place of `NORI_DESKTOP_SHOTS`
  - a page-tour workload for `tools/flame.py`
- **Bazel:** a `BUILD.bazel` for the new crate, and its row in the Layout table of CLAUDE.md and
  AGENTS.md (`crates/testdir/tests/agents_map.rs` checks it).

### The performance gate, at the end of Phase 1

The spike was dropped, so the repaint cost is measured here instead, on the real crate once the shell,
theme and glass pill exist. Add a scratch page to `crates/desktop-gpui`, not shipped and deleted after
measuring:

1. the top pill and the player pill, each blurring the page behind them (blur strength 24 logical
   pixels, as `BLUR_SIGMA`), with tint, outline and the fades along the content's edge
2. a virtual list of 10,000 song rows with covers from `nori-covers`, scrolled with the wheel
3. a seek bar stepping as `nori_look::motion::wait_ms` says, on a 4-minute song at 2× scale
4. one lyric line blurred by distance, as the lyrics focus does

Measure the current Slint client with the same workload first, then the scratch page, using the methods
in `docs/developers/desktop-performance.md`.

| Measure | Pass |
|---|---|
| Idle CPU, window shown, nothing playing | under 1 ms a second, and no frame timer |
| One seek-bar step: CPU time and GPU time (RenderDoc) | no more than 2× today's |
| Wakeups per second while playing with the window hidden or minimized | none from the UI |
| Scroll frame time on the 10,000-row list | inside the monitor's refresh interval |
| Resident memory after a tour of the pages | no more than today plus 20 % |
| Cold start to the first frame | no slower than today |

**GPUs:** NVIDIA's own driver, Mesa on AMD or Intel, and llvmpipe (Xvfb, where the desktop tests run).
**Wayland:** KDE and one wlroots compositor, at 100 % and at a fractional scale.

If the seek-bar step costs more than 2× today, patch gpui-ce so a blur is reused while nothing under it
changed, offer the patch upstream, and measure again. If it still fails, stop: the Slint client stays and
Phase 2 doesn't start. The seek bar's stepping rule stays as it is: Android shares it.

**Output:** the numbers appended to this file, and the go or stop.

## Implementation details

Checked against the published `=0.3.0` sources of `gpui-ce`, `gpui_ce_kit`, `gpui_ce_components`,
`gpui_ce_components_base`, `gpui_ce_platform` and `gpui_ce_wgpu` on 2026-12-07. The code below is the
shape of each piece, not a patch.

### Modules

```text
crates/desktop-gpui/
  Cargo.toml          gpui_ce_kit =0.3.0; nori-core, nori-host, nori-look, nori-covers, ...
  src/main.rs         app id, mallopt, single instance, application().run
  src/app.rs          AppWindow: the tab bar, the page stack, the inbox, the actions
  src/session.rs      the host session and Msg, moved from crates/desktop
  src/look.rs         Look: the season's roles for a page, moved as is
  src/theme.rs        Look -> gpui_component::Theme and gpui_base::Theme
  src/glass.rs        the two pills, the content fades, the lyrics blur
  src/skin/mod.rs     Seasons wrappers: capsule, icon button, tab, switch, field, chip, ...
  src/skin/table.rs   TableDelegate over a page's rows and the saved columns
  src/skin/overlays.rs popover, sheet, dialog and menu helpers
  src/covers.rs       nori-covers pixels -> RenderImage, cached by CoverKey
  src/player.rs       the bar, the full player, the seek bar's clock
  src/pages/          one module per Phase 2 group
  src/motion.rs       itemMotion
  src/control.rs      the test-control socket, same protocol
  src/words.rs, src/i18n_gen.rs
  tests/              screenshots, theme, table, skin
```

`session.rs`, `look.rs`, `words.rs`, `i18n_gen.rs`, `control.rs`, `settings.rs` (the facts), `form.rs`,
`setup.rs`, `eq.rs`, `home_add.rs`, `app/smart.rs` and `support.rs` move over with their tests and little
change. Everything that draws is new. There is no `build.rs`: the Windows icon goes with nori-91x.1.

### Startup and the window

```rust
fn main() -> Result<(), String> {
    // ... the same arguments, claim, Root::new(&data), settings, i18n as crates/desktop/src/main.rs
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        theme::fonts(cx).expect("Inter and Literata");   // before any text is laid out
        let options = WindowOptions {
            app_id: Some(APP_ID.into()),                 // com.norifm.nori, as today
            window_min_size: Some(size(px(720.), px(480.))),
            window_decorations: Some(WindowDecorations::Client),
            inactive_frame_interval: Some(Duration::from_millis(250)),
            ..WindowOptions::default()                   // icon: none; the app id names the packaged one
        };
        // gpui_kit::open_window wraps the view in base::Root, which sheets, dialogs,
        // popovers and menus need.
        let window = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| AppWindow::new(root.clone(), window, cx))
        })
        .expect("the window");
        // ... serve launches, the control socket, the exit hook
    })
}
```

- **The title bar** is `gpui_component::TitleBar` with nori's geometry, drawn only when
  `window.window_decorations() == Decorations::Client`. On Wayland the app asks through
  `zxdg_toplevel_decoration_v1` (ClientSide); X11 sets the Motif hints. A compositor that ignores it (GNOME
  Wayland has no xdg-decoration) leaves the server's bar, and the app draws no second one. Close and
  minimize are the platform's own window controls; closing the last window quits (`QuitMode::Default` on
  Linux), after the exit hook saves.
- **One window**, as today. `WindowOptions::linux_window_background` stays `Opaque`: the page is a solid
  paper color; see Glass for why no window transparency.
- **The app's state lives above the window.** `app::start` returns one `Entity<State>` (the session,
  the inbox, the pages, the queue view), and a window builds an `AppWindow` view over it, so a rebuilt
  window keeps playback, the page stack and the scroll positions.
- **A second launch** delivers its server through `Msg::ServerGiven` as today. Raising the running
  window is the one thing to check: gpui-ce 0.3.0 has no raise on Linux (`App::activate` is a no-op
  there, and the platform trait has no window raise). If `serve_launches` cannot raise, the server still
  arrives and the running window shows its note; the plan does not add a compositor-specific workaround.
- **Shutdown** saves the queue and the window's size through the same `Root` calls `main.rs` makes
  today, on `cx.on_window_should_close`.

### The bridge from the host

`Msg` does not change. What changes is how it reaches the UI thread: Slint woke a timer
(`on_messages_arrived`); GPUI's channel wakes the foreground executor, so there is no timer.

```rust
// main.rs: the host's side keeps the sender, as today.
let (tx, rx) = futures_channel::mpsc::unbounded::<session::Msg>();

// app.rs: one task, for the life of the window.
cx.spawn(async move |app, cx| {
    let mut rx = rx;
    while let Some(first) = rx.next().await {
        let mut batch = vec![first];
        while let Some(m) = rx.try_next().ok().flatten() { batch.push(m); }  // one notify per batch
        app.update(cx, |app, cx| { app.apply(batch, cx); cx.notify(); }).ok();
    }
}).detach();
```

- **Work stays off the UI thread.** Every page read, search, cover fetch, playlist write and analysis
  goes through `nori-tasks`' executors as today; the UI task only hands the result to state and notifies.
- **Covers** convert in `covers.rs` (`RenderImage::new(vec![Frame::new(buffer)])`, cached by `CoverKey`
  and dropped with the same policy as today's caches) and are drawn with `img(ImageSource::Render(..))`.
  A test paints a red cover and asserts red, because the renderer's channel order is the one thing here
  that a type check cannot catch.
- **The seek bar's clock** is a task, not a timer on the app: while playing, sleep
  `nori_look::motion::wait_ms(...)` on the background executor, step, `cx.notify()`, repeat. It stops
  when playback stops or the player screen closes. 0.3.0 has no hidden-or-minimized event, so visibility
  comes from `is_window_active()` (`observe_window_activation`); the unfocused window also draws at
  `inactive_frame_interval`, and the gate checks that nothing ticks with the window off screen.
- **Input** goes through the same ViewModel-like structs: pages hold `Entity<...>` state and call the
  same core functions `app.rs` calls today, so a page's tests assert what it calls, not pixels.

### The Seasons theme

`Look` already computes every role; `apply` replaces `Look::paint` and writes the two theme globals.
It is a method on `Look`, so it reads the same private table `paint` reads.

```rust
impl Look {
    pub fn apply(&self, dark: bool, motion: Motion, cx: &mut App) {
        let t = &self.table;
        let c = |role: usize| hsla(t[role]);              // u32 ARGB -> Hsla, from nori_look's channels
        let on = |a: f32| hsla(with_alpha(t[dress::ON], a));
        // change() loads the registry's light or dark config; update() then writes the roles and
        // projects them onto gpui_base::Theme, so a scrollbar never paints with a stale color.
        gpui_component::Theme::change(if dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
        gpui_component::Theme::update(cx, |theme| {
            let col = &mut theme.colors;
            col.background = c(dress::BACKGROUND);
            col.foreground = c(dress::ON);
            col.muted_foreground = c(dress::ON_VARIANT);
            col.border = c(dress::OUTLINE_VARIANT);
            // The library's "accent" is a hover step, not nori's accent: it is ink at 6 %.
            col.accent = on(0.06);
            col.accent_foreground = c(dress::ON);
            col.primary = c(dress::ACCENT);
            col.primary_foreground = c(dress::ON_PRIMARY);
            col.secondary = c(dress::SURFACE_CONTAINER_HIGH);
            col.secondary_foreground = c(dress::ON);
            col.list = c(dress::BACKGROUND);
            col.list_hover = on(0.06);
            col.list_active = c(dress::SURFACE_CONTAINER);
            col.table = c(dress::BACKGROUND);
            col.table_head = c(dress::BACKGROUND);
            col.table_hover = on(0.06);
            col.table_row_border = c(dress::OUTLINE_VARIANT);
            col.title_bar = c(dress::BACKGROUND);
            col.title_bar_border = c(dress::OUTLINE_VARIANT);
            col.tab_bar = c(dress::BACKGROUND);
            col.tab_active = on(0.10);
            col.tab_foreground = c(dress::ON_VARIANT);
            col.input = c(dress::FIELD);
            col.switch = c(dress::ON);
            col.switch_thumb = c(dress::SURFACE_CONTAINER);
            col.scrollbar = Hsla::transparent_black();
            col.scrollbar_thumb = on(0.18);
            col.skeleton = c(dress::SKETCH);
            col.danger = hsla(self.danger);
            theme.radius = px(10.0);                       // controls; a card overrides to 14
            theme.radius_lg = px(20.0);                    // sheets and dialogs
            theme.shadow = false;
            theme.focus_ring = false;
            theme.font_family = INTER_FAMILY.into();
            theme.font_size = px(15.0);
        });
        cx.set_reduce_motion(motion != Motion::Full);
    }
}
```

- **Every field is fed**, either from a role or from a fixed share of ink; no default color survives. The
  fields not listed above follow the same rule (a role if the pattern has one, otherwise the nearest ink
  share), and the skin's tests assert the handful a page shows.
- **`Look` gains a `table()` accessor** (it is private today, read inside `paint`), so the glass and the
  skin read roles the same way the theme does.
- **Fonts** are registered once, before the first window: `cx.text_system().add_fonts(vec![
  INTER.into(), LITERATA.into()])?`, then `theme.font_family` names Inter.
- **Day, Night and Midnight** map to the library's Light and Dark, with `season_palette(..., Midnight)`
  choosing the on-black palette and turning cover dye off; `System` follows `cx.window_appearance()`.
- **Cover-dyed pages** call `Look::cover`, exactly as today, and `apply` runs again when the page's cover
  changes. The library's `table`, `list` and `popover` colors are the page's, so a dyed page carries into
  its tables without a second path.
- **Typography:** Inter for everything, Literata for page titles. Sizes are nori's, set per wrapper in
  the skin, not the library's `Size` presets.
- **Motion:** `set_reduce_motion` is true for `Reduced` and `Eink`, so the library's own transitions
  collapse; nori's two motions run from `motion.rs` and `crates/look`'s pacing.

### Glass

The two pills are the only elements that blur what is behind them; everything else the component set
draws is opaque.

```rust
fn pill(id: &'static str, radius: f32, look: &Look) -> Div {
    div()
        .id(id)
        .absolute()
        .rounded(px(radius))                       // 24 for the top bar, 20 for the player
        .bg(hsla(look.table()[dress::PILL]))
        .border_1()
        .border_color(hsla(look.table()[dress::CHROME_OUTLINE]))
        .backdrop_blur(px(24.0))                   // compositor.rs's BLUR_SIGMA
}
```

- **One blur per pill**, and nothing else on the page uses `backdrop_filter`: each backdrop is an
  offscreen copy, and the player's blur of the page under it is the frame's main cost.
- **The page does not blur and is not reused.** The compositor kept smaller and smaller blurred copies of
  the page between frames; gpui-ce re-blurs each frame. This is what the gate measures.
- **The edge fades** are `.overflow_fade(Edges { top, bottom, .. })` on each scrolling column, in the
  page's color, replacing the compositor's gradient strips. Sheet, dialog and menu roots are siblings of
  the faded column, so they open sharp and above it.
- **The lyrics' focus** is per line: `.filter(Filter::Blur(px(d)))` where `d` grows with the line's
  distance from the sung band; the band itself and every overlay stay untouched. That replaces the
  band shader in `sung.rs` and the compositor's `Focus`.
- **No window blur.** `WindowBackgroundAppearance::Blurred` asks the compositor to blur the wallpaper
  behind the whole window; it cannot blur the page behind a pill.

### The component skin

Pages never see `gpui_component` types. Each wrapper returns a configured library widget, so a library
upgrade is reviewed in one file per control:

```rust
pub fn capsule(id: &'static str) -> Button                 // a pill: radius = height / 2, 36 high
pub fn text_button(id: &'static str) -> Button             // no plate, ink words
pub fn icon_button(id: &'static str, icon: IconName) -> Button
pub fn tabs(id: &'static str) -> TabBar                    // Tab::new(label), no underline
pub fn toggle(id: &'static str) -> Switch                  // switch_on = the season's "on"
pub fn field(state: &Entity<InputState>) -> Input          // field role, no ring, 12 px radius
pub fn sheet(window: &mut Window, cx: &mut App) -> Sheet   // surface, 20 px corners
pub fn dialog(cx: &mut App) -> Dialog                      // centered, surface, 20 px corners
pub fn chip(label: impl Into<SharedString>) -> Tag
pub fn menu(window: &mut Window, cx: &mut App,
            items: Vec<(SharedString, Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>)>) -> Entity<PopupMenu>
```

- **Variants are fixed by the wrapper**, not chosen at call sites: one Capsule shape, one field shape,
  so the design cannot drift page by page.
- **Geometry the theme can't express** (heights, paddings, the pill shape, the concentric inner corner =
  outer − inset, hover and pressed steps) lives in the wrapper's `Styled` calls.
- **Overlays go through `base::Root`**: `Sheet::new(window, cx)`, `Dialog::new(cx)`,
  `AlertDialog::new(cx)` and `Popover::new(id)` are drawn by the root above the page, so the page under
  them does not move or re-layout — which is the Seasons rule and also what keeps a sheet's opening
  cheap.

### The table, and the list

`DataTable` replaces the Slint `Table` and its `TableColumns` global.

```rust
impl TableDelegate for PageTable {
    fn columns_count(&self, _: &App) -> usize { self.columns.len() }
    fn rows_count(&self, _: &App) -> usize { self.rows.len() }
    fn column(&self, ix: usize, _: &App) -> Column { self.columns[ix].clone() }
    fn perform_sort(&mut self, ix: usize, _: ColumnSort, _: &mut Window, cx: &mut Context<TableState<Self>>) {
        let column = self.columns[ix].column;
        // The core's rule, exactly as song_head_clicked applies it: a Songs tab asks the server
        // (columns::served_song_clicked), every other list orders its pages here.
        self.order = nori_core::columns::song_clicked(self.order, column);
        self.reload(cx);
    }
    fn render_td(&mut self, row: usize, col: usize, _, cx: &mut Context<TableState<Self>>) -> impl IntoElement {
        self.columns[col].cell(&self.rows[row], cx)   // cover, number, title link, seal, words
    }
}
```

- **Columns** come from `nori_core::columns::columns_for(PageKind, chosen)` and the saved choices in
  `list_prefs`; the popup that edits them is a `PopupMenu`, and saving writes the same `StoredPrefs`
  field as today.
- **Rows are uniform height** (`TableState` scrolls with `UniformListScrollHandle`), which matches the
  album and song rows; a row that needs another height uses `VirtualList` with per-item sizes instead.
- **Paging** is `load_more` calling the same `nori_host::pages` ask the Slint client calls; a playlist's
  own order is the default until a column sorts it, as 35e95d3a made it.
- **The shelves and the queue** use `VirtualList` with per-item sizes (cards vary by width, not height)
  and keep the "whole cards only" measure from the page width.

### Pages, and what each one builds from

| Phase 2 | Library components | Ours |
|---|---|---|
| 1 Player | Button (transport), Slider (volume), PopupMenu (outputs) | the bar and full player, seek bar and mix band, sleeve, lyrics |
| 2 Home | VirtualList, Button, PopupMenu, Sheet (add a section) | whole-card shelves, Top Picks |
| 3 Library tabs | TabBar, VirtualList, DataTable | the tab strip's paper, the empty states |
| 4 Page view | DataTable, PopupMenu (columns, song menus), Tooltip | the album and artist head, the seal |
| 5 Search | Input, VirtualList, Tag (kinds) | the top result plate |
| 6 Sign-in | Input, Select, Button, Dialog (certificates) | the form's layout, the profile circles |
| 7 First run | Input, Switch, Button, Progress | the listening preview |
| 8 Settings | Setting rows, Switch, Select, Slider, Input, Sheet, Dialog | plugin cards, the equalizer entry |
| 9 Equalizer | Slider, Select, Switch | the curve and its plates |
| 10 Smart sheet | Input, Select, Tags, Sheet, Button | the rule lines' layout |
| 11 Stats, Support | Button, Progress, Dialog | the stat plates, the stamp book |

### Tests, screenshots and the control socket

- **Widget tests** use `VisualTestContext` from `test-support`: render, simulate pointer and keyboard,
  read state, focus and the AccessKit tree. Every skin wrapper gets one; a page gets one per control it
  owns.
- **Screenshot baselines** use `HeadlessAppContext::with_platform(text_system, assets,
  || gpui_platform::current_headless_renderer())`, then `capture_screenshot(window)` (an `RgbaImage`) and
  write a PNG under `crates/desktop-gpui/tests/screens/`. The suite covers every page in its four seasons
  and three appearances, plus the components alone. A library bump lands with the regenerated images and
  the differences reviewed.
- **The control socket** `control.rs` keeps its protocol byte for byte, so `tools/desktop-app.py` and
  `tools/desktop-tour.py` drive the new client unchanged; the handler hops to the UI thread with
  `cx.update` and answers from the same state it reads today.
- **The page tour** becomes the workload for `tools/flame.py`, and `NORI_DESKTOP_SHOTS` is replaced by
  the screenshot baseline above.

### Build

- **The dependency graph** is `gpui_ce_kit` (gpui-ce, wgpu, parley, base, component, assets); no Skia,
  no winit, no `i-slint-*`. The clean and incremental builds are measured through
  `tools/with-resource.py build` in Phase 1, since the crate replaces one large dependency with another.
- **Features:** `test-control` keeps its meaning; `test-support` is a dev-dependency only; `inspector`,
  `tree-sitter*` and `decimal` stay off.
- **Bazel:** the manifest first, then `tools/bazel/generate.py` writes `crates/desktop-gpui/BUILD.bazel`
  (a `workspace_crate` with a `bin` target) to check in, like every other crate. Its row in the Layout
  table of CLAUDE.md and AGENTS.md is added by hand (`crates/testdir/tests/agents_map.rs` checks it). No
  dependency edge from the old desktop's package: nothing ships the new client until the swap.

## Phase 2: pages

Starts only after the gate passes.

The order gets to a usable player first. Each page is done when it matches Android's screen (what it
holds, its sub-pages, sheets, back steps and words) and today's desktop layout for a wide window, and
has tests for what it shows and what its controls call. Pages compose the library's components through
the Seasons skin; a page's bead lists the components it uses and any restyle they needed, which goes
into the skin rather than the page.

1. **Player bar and full player:**
   - transport, seek bar (22 % ink track, ink fill, accent playhead, the planned mix out at 45 % ink)
   - volume, the player controls in the profile's order
   - panels: queue (`QueueView`, drag to reorder), lyrics with word by word (`sung.rs`), devices and
     outputs
   - the moving cover in the sleeve
2. **Home:**
   - shelves (whole cards only, as many as fit between the gutters), Top Picks, sections
   - arranging from Home (d64291c8), adding a section (`home_add.rs`)
3. **Library tabs:** albums, artists, playlists, songs, genres, decades, favorites, history, downloads,
   For You, in the profile's order (`LibraryTabs`).
4. **Page view:**
   - album, artist and list layouts, with the tables (`TableColumns`, sorting, the columns popup)
   - a playlist's own order unless a column sorts it (35e95d3a)
   - song and collection menus
5. **Search:** results, top result, recent searches (`search_tests.rs` moves over).
6. **Sign-in and profiles:** the form (`form.rs`, the core's `form_fields`), client certificates,
   provider sign-in through `nori-sign-in-window`, profile groups.
7. **First run:** the setup questions and the listening preview (`setup.rs`).
8. **Settings:**
   - every page from `settings_pages`
   - sub-pages: licenses, Home rows, Library sections, columns, Home section, player controls
   - plugins: cards, rows, repos, a plugin's own pages and slots
9. **Equalizer:** mode, bands and curve, presets, pre-amp, balance, mono, limiter.
10. **Smart playlist sheet:** `app/smart.rs`.
11. **Stats, Support** (the stamp book, checkout in the browser, Stop monthly support in Spring's rose),
    **shelf** pages.

## Phase 3: the swap

Done when every page in Phase 2 is closed, `tools/check.sh land` passes, the gate's measurements still
pass on the full client, and a tour with `tools/desktop-tour.py` runs clean. Then, in one change:

- Delete `crates/desktop-ui` and the old `crates/desktop`. Move `crates/desktop-gpui` to
  `crates/desktop` and rename its package to `nori-desktop`.
- **Bazel and tooling:** update the Bazel files, `tools/release.sh` and `tools/host-release.sh` (no Skia
  build any more), and packaging.
- **Docs:**
  - `architecture.md` and `writing-a-client.md` (the "RGBA, in Slint" row)
  - `testing.md`'s desktop section
  - `building.md`
  - `desktop-performance.md`: rewrite its rules for GPUI (retained layers no longer exist; say what
    replaces each rule)
  - the Layout table and the commands in CLAUDE.md and AGENTS.md
- Remove the Slint tooling that only the desktop used (the `slint` skill and MCP servers are the owner's
  setup, so leave them).

## While both clients exist

- **New desktop features are frozen** from the start of Phase 2 until the swap (the owner's decision).
  Fixes still go to the Slint client and are noted in the matching page's bead so the new client gets
  them. This bends the parity rule (every change in every client at once), which the owner accepted.
- **Land the desktop parts of the upstream adoption first** (nori-91x.4 and nori-91x.5), so upstream's
  desktop fixes don't need porting twice. After the swap, port upstream desktop fixes by hand. Record
  each skipped one in nori-91x.7's manner.
- **The new client is not shipped** in releases until the swap.

## Risks

| Risk | What we do |
|---|---|
| Full redraw and blur every frame cost too much | The gate at the end of Phase 1 measures it before any page. Patch gpui-ce to reuse a blur and offer the patch upstream; if it still fails, stop and keep Slint |
| A library upgrade moves the look of every page | Pin exactly, keep the skin in one module, and keep a checked-in screenshot of every page and component (`test-support`'s headless renderer) compared on each bump. Upgrades land as one change with the differences reviewed |
| gpui-component falls further behind Longbridge | Nearly every screen now sits on it, so a stall is not a tweak. Pinned, the skin wraps it, and if upkeep stalls the crate becomes a workspace member forked with changes marked `NORI`, as `uniffi-jni-runtime` is |
| The skin leaks library looks the design forbids (shadows, fills of the accent, motion on hover) | The theme sets `shadow` and `focus_ring` off and `reduce_motion` on; each wrapper's test asserts its own geometry and colors, and the screenshot baseline catches the rest |
| gpui-ce 0.4 breaks its API (text system, fonts) while gpui-component stays on `=0.3.0` | Stay on 0.3.0 until both move. Upgrade the two together |
| gpui-ce loses its maintainer (one crates.io owner) | No second fork is planned. Keep the use of GPUI behind the skin and the components, so moving to another build later would touch them, not the pages |
| CJK glyphs or variable fonts render differently under Parley | Check in Phase 1 with the season marks and the seal. Embed a font if needed |
| Wayland differences: fractional scaling, IME, title bar | The gate covers scaling. Phase 1 covers IME (search, sign-in) and the title bar on KDE and wlroots |
| Build time and memory (`-j4` limit) | Measure a clean and an incremental build of the new crate in Phase 1, through `tools/with-resource.py`; the component crate's graph (markdown, resvg, l10n, lsp) is now always in the build |
| Rules copied from `app.rs` instead of moved to the host | Each page's bead lists what moved to `crates/host` and its tests |

## Settled decisions

Recorded 2026-12-07. Nothing below is open.

| Question | Decision |
|---|---|
| Run a spike first? | No. The cost is measured by the gate at the end of Phase 1, on the real crate |
| The bound for one seek-bar step | Up to 2× today's CPU and GPU time |
| Which GPUI build | `gpui_ce_kit` `=0.3.0` (gpui-ce + base + component + assets). No sonorahq fork |
| Components | Use gpui-component's set, skinned with Nori Seasons through the theme and one wrapper per control; nori draws only the pieces the library lacks |
| New desktop features during the rewrite | Frozen from the start of Phase 2; fixes only, noted in the page's bead |
| nori-91x.4 and nori-91x.5 before Phase 2 | Yes, they land first |
| The new crate's name | `crates/desktop-gpui`, package `nori-desktop-gpui`, until the swap |

Skipping the spike means Phase 1's foundation is built before the repaint cost is known. That is the
accepted cost of the decision: if the gate fails, Phase 1's work is discarded and Slint stays.

## Beads, once approved

One epic, "Desktop on GPUI", with these children:

- Phase 1: one bead per foundation item above, the skin split into a bead per family (shell and title
  bar; theme and type; buttons, tabs and switches; fields; overlays: popover, menu, sheet, dialog;
  lists and the data table; settings rows and the sketch placeholders), the screenshot baseline, and
  the performance gate.
- Phase 2: one bead per numbered page group.
- Phase 3: the swap.

Phase 2's beads depend on the gate's, and the swap depends on all of Phase 2. nori-91x.4 and .5 are
blockers of Phase 2's first bead.

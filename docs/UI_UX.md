# UI / UX

## 1. Design language

An instrument panel in a dark room: restrained, precise, quiet. Information is organised into **bordered panels**
whose frames are drawn like terminal boxes (`┌─┤ TITLE ├──┐`), with fine grid lines, small-caps technical labels,
and one dominant focal point — the large seven-segment time.

Principles: (1) the clock is always legible from across the room; (2) nothing animates without purpose; (3) every
control is reachable by keyboard; (4) no default-looking widgets; (5) security-relevant text (e.g. config recovery notices) uses the warning colour.

## 2. Typography

* **JetBrains Mono** Regular + Bold (SIL OFL 1.1; files + licence in `assets/fonts/`, SHA-256 in
  [DEPENDENCIES.md](DEPENDENCIES.md)). Used for *all* text: the UI is a terminal-like monospace grid.
* egui's built-in fallback fonts remain registered *after* JetBrains Mono for glyph coverage (symbols the font lacks).
* Sizes derive from `unit = screen_height_points / 1080` (clamped 0.85‥2.5) so the layout scales from 720p windows to 4K
  fullscreen; egui's `pixels_per_point` handles OS DPI scaling underneath.

## 3. Screen layout (Milestone 1) **[IMPL]**

```
┌───────────────────────────────────────────────────────────────────────────┐
│ FOCUS CLOCK  ·  CHRONOS            LOCAL Europe/London  UTC+00:00     [⚙]  │ status bar
├──────────────┬───────────────────────────────────────────┬────────────────┤
│ ┤ TELEMETRY ├│                                           │┤ ORBIT ├       │
│ UTC  …       │              14 : 32  :07                 │  ASCII panel   │
│ WEEK / DOY   │            WEDNESDAY 10 DECEMBER 2026     │  (animated)    │
│ YEAR  ▓▓░░   │  DAY 60.4% ████████████▍░░░░░░░░░░░░░░    │                │
│ GPU / FPS    │      00 ──── 06 ──── 12 ──── 18 ──── 24   │ ╔═╗╦ ╦╦═╗…     │
├──────────────┴───────────────────────────────────────────┴────────────────┤
│ F11 fullscreen · F1 settings · P profile · A/T panels · Ctrl+Q quit        │ hint bar
└───────────────────────────────────────────────────────────────────────────┘
```

* Side panels hide automatically when the window is narrower than ~1000 pt, or when toggled (`A`, `T`).
* Hint bar is toggled with `H`; in fullscreen it fades after inactivity (**[PLAN]** — M1 keeps it static).
* The settings overlay is a centred modal-style panel over a dimmed scrim; it never resizes the dashboard.

## 4. Interaction

* **Keyboard:** see [PRODUCT_SPEC.md](PRODUCT_SPEC.md) §5. Shortcuts are ignored while a text field has focus (the
  timer name/duration fields); `Esc` leaves the field first.
* **Pages (M2/M3):** `Tab` / `Shift+Tab` (or the tabs in the status bar) switch the centre area between CLOCK, TIMERS,
  STOPWATCH, FOCUS and WORLD. The side columns, hint bar and settings overlay stay as on the clock page.
  * *Timers:* `↑/↓` select · `Space` start/pause/resume (or dismiss when elapsed) · `R` reset · `Del`/`Backspace` remove ·
    `N` new timer (name field, `Tab` to the duration field, `Enter` adds) · `1`–`9` start preset *n* · `Enter` dismisses alerts.
    Durations: `25:00`, `1:30:00`, `90s`, `5m`, `1h30m`, or bare minutes.
  * *Stopwatch:* `Space` start/pause · `L` lap · `R` reset (archives the run in the session history).
  * *Focus (M4):* `Space` start/pause/resume — or begin the phase that is waiting · `N` skip to the next phase · `R` stop
    (back to idle) · `Z` distraction-free view. Shows phase, countdown, progress bar, cycle dots (`● ● ○ ○`), today's
    sessions vs goal, focus time, streak, a 7-day bar chart and the 8 most recent phases (`CLEAR` forgets the history).
    **Zen view:** hides the status bar, side columns and key hints — only phase, countdown, progress and dots remain;
    `Z`, `Esc` or `Tab` leave it. A finished phase is still announced there (pulsing headline).
  * *World:* read-only; zones come from `[world]` in `config.toml`.
* **Layout editor (M5, Clock page):** `L` (or Settings → EDIT LAYOUT) outlines the clock, telemetry and ASCII panels.
  Drag a panel to move it, drag the square handle in its bottom-right corner to resize; or `1`/`2`/`3` select ·
  arrows move · `Shift`+arrows resize · `R` reset to automatic · `L` or `Esc` finish. Moves snap to a 1/40 grid and panels
  cannot leave the area between the status and hint bars. The hint bar is forced on while editing. The saved layout applies
  to the Clock page only; the other pages always use the automatic layout.
* **Themes (M5):** `C` cycles themes (Settings lists them too). Your own `.toml` themes in the `themes` folder next to
  `config.toml` appear in the list and reload live when saved; problems are shown in Settings. A theme can change colours,
  border style, spacing, text scale and the ASCII palette; `ASCII PALETTE` in Settings overrides the theme's ramp.
* **Alerts:** a finished focus phase shows the same banner on every page except Focus (where the headline and sub-line pulse
  instead; `Enter`/click starts the next phase), and a `FOCUS 18:23 2/4` entry leads the clock-page ticker.
  An elapsed timer shows a pulsing banner under the status bar on *every* page until dismissed (`Enter` or click).
  With `effects.animation_speed = 0` the banner is static (no pulse). A running timer/stopwatch is summarised on the clock
  page in a ticker line under the clock (`TEA 02:44 · FOCUS 24:44 · SW 00:00:09`).
* Keyboard focus is dropped outside text fields so that egui's Tab/arrow focus navigation cannot swallow the shortcuts.
* **Focus navigation** in settings uses egui's native Tab order; the focused control has a visible 2 px accent outline.
* **Mouse:** double-click empty space = toggle fullscreen; gear button = settings; hover shows tooltips on controls.
* **Cursor** hides after `display.hide_cursor_after_secs` of inactivity while fullscreen and reappears on movement.

## 5. Accessibility

* Contrast: primary `#D5F2D6` on `#080D10` ≈ 16:1; secondary `#66847D` on background ≈ 4.9:1 (AA for normal text);
  grid colour is decorative only — never carries information alone. Warning `#E8B66B` ≥ 9:1.
* Effects that reduce legibility (scanlines, flicker, haze) are individually adjustable and can be zeroed; flicker defaults low.
* No information is conveyed by colour alone (progress bars also show numbers).
* egui's AccessKit integration is enabled by eframe's default features where available (screen-reader coverage is
  **[PLAN]** and untested).
* Reduced motion switch: **[PLAN]** (setting all animation to zero already approximates it).

## 6. Theming hooks

`focus_ui::style::apply(ctx, &Theme)` maps the palette onto egui `Visuals` (flat widgets, 0 corner radius, 1 px grid
strokes, accent selection). Custom drawing reads colours from a `UiColors` struct derived once per theme change, not from egui visuals.

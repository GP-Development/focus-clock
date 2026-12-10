# ADR-0010: Layout and theme engine — saved band-relative layouts, validated user themes, polling hot reload

* **Status:** Accepted — implemented in Milestone 5.
* **Date:** 2026-12-10
* **Deciders:** lead architect (implemented), project owner (milestone scope: "Panel layout engine (move/resize/save),
  user theme files + hot reload, typography/border/spacing in themes, ASCII palette selection" — `DEVELOPMENT_ROADMAP.md`)

## Context

Until M4 the dashboard was one fixed layout and one theme (CHRONOS, colours only). M5 lets the user rearrange panels and
load their own themes. Both are new *untrusted-input* surfaces: a theme is a file the user (or something that can write to
their profile) drops into a folder, and a layout is geometry read from `config.toml` that the renderer must never be
able to turn into a crash, an off-screen UI, or an unreadable screen. Constraints from CLAUDE.md: no new dependency, no
`unsafe`, no file I/O in `focus-ui`, security steps recorded.

## Decision

### Layout

1. **Scope.** The saved layout arranges three panels of the **Clock page**: the clock, telemetry and the ASCII/orbital view.
   The status bar, hint bar, and the Timers/Stopwatch/Focus/World pages keep the responsive automatic layout, so no
   saved layout can make those pages unusable. Panel *visibility* stays in `[panels]` (`A`/`T`/`H`).
2. **Data.** `[layout]` = `mode` (`"auto"` default | `"custom"`) + three rectangles `{x, y, w, h}` as **fractions of the
   band** (the area between the status and hint bars), so a layout scales with any window. Types and pure geometry live in
   `focus-config::layout` (`NormRect`, `LayoutConfig`): sanitising, move, resize, grid snapping are plain `f64`
   arithmetic with unit tests — no GUI types.
3. **Validation.** Every rectangle is sanitised on load *and* on every edit: non-finite → default component, `w ≥ 0.10`,
   `h ≥ 0.15`, position clamped so the rectangle lies inside the band, rounded to 4 decimals. Editing snaps to a
   1/40 grid so files stay readable (`x = 0.175`). Overlap is allowed (the user's choice; stacking order is clock <
   telemetry < ASCII).
4. **Editor** (`L` on the Clock page, or Settings → LAYOUT): drag a panel to move it, drag its bottom-right handle to
   resize, or use the keyboard (`1/2/3` select, arrows move, `Shift`+arrows resize, `R` reset, `L`/`Esc` done). Pointer
   movement is accumulated *unsnapped* and applied to the rectangle the drag started from, so slow drags work. **Opening
   the editor changes nothing**; the first actual edit *freezes* the current automatic layout into the saved rectangles
   (no visual jump) and flips `mode` to `custom`. Changes are persisted by the existing debounced config save.
5. **Responsive behaviour.** `auto` keeps the old rules (side columns drop out on narrow windows). `custom` is honoured
   as given at any size — the user chose it; rectangles can never leave the band or collapse below the minimum.

### Themes

6. **Schema (additive, no version bump).** `id`, `name`, `[palette]` as before, plus optional `[typography] scale`
   (0.8–1.5, multiplies the UI scale), `[borders] style = square|rounded|double, width (0.5–4), brackets`,
   `[spacing] density (0.6–1.6)`, `[ascii] ramp = standard|fine|blocks|dots, tint = primary|accent|secondary`,
   `[animation] speed (0.25–2)`. `config.toml` gains `[ascii] ramp = theme|standard|fine|blocks|dots` (user override).
7. **Strict identity, lenient look.** `id`, `name` and `[palette]` are required and strict (bad colour/id ⇒ the theme is
   rejected). Optional sections are lenient: a malformed section falls back to defaults, numbers are clamped; every repair is
   reported. **Readability floor:** a theme whose `primary` or `accent` colour has a WCAG contrast ratio below 3:1
   against `background` is rejected — a theme must not be able to hide the interface (the same screen is the only way to
   switch back).
8. **Reduced motion is never overridden.** The theme's `animation.speed` *multiplies* the user's animation speed; a user
   speed of 0 stays 0.
9. **User theme files** live in `<config dir>/themes/*.toml` and are loaded by `focus-config::theme_store::ThemeCatalog`
   (the second place in the crate that performs I/O, next to `store`): fixed sub-directory of the already-absolute config
   directory; file names must match `[A-Za-z0-9_-]{1,64}.toml`; **symlinks and non-regular files are skipped**
   (`symlink_metadata`); ≤ 128 directory entries examined, ≤ 32 themes loaded (sorted by name); ≤ 16 KiB read per file via a
   capped reader and valid UTF-8; ids are unique and a user theme can never replace a built-in; the folder is never created
   or written. Problems become short notices (file name + reason, ≤ 120 characters) shown in Settings and logged.
10. **Hot reload by polling.** The shell calls `ThemeCatalog::refresh()` every 2 s: it lists the folder and compares
    `(name, size, mtime)`; only a change triggers re-reading. A file that used to load but now fails to parse **keeps its last
    valid version** (so saving a half-edited file does not flash the UI back to CHRONOS). A configured theme that is not
    available is shown as CHRONOS **without rewriting the saved choice**, so it comes back when the file does.
11. **Built-ins.** CHRONOS, AMBER (double borders, block ramp) and ICE (rounded borders, larger text, roomy spacing) ship
    embedded in the binary; tests assert every one parses, passes the contrast rule and uses in-range values. `C` cycles
    themes; Settings lists them.
12. **Boundaries preserved.** `focus-ui` receives `Vec<Theme>` from the shell and never touches the disk; the only new
    OS-facing code is directory listing/reading in `focus-config`, as the architecture already allows for config files.

## Alternatives

* **`notify` crate for file watching** — a new dependency (and on Windows a native-handle surface) to save ~2 `stat` calls
  per second on ≤ 32 files. Rejected; polling is portable, dependency-free and trivially testable. Revisit if themes folders
  ever grow large.
* **Free-form docking/tiling layout tree, per-page layouts, named saved layouts** — much larger state space and validation
  surface for little gain at this stage. Deferred; the `[layout]` table can grow `[[layout.saved]]` additively.
* **Pixel rectangles** — would not survive a resolution or window-size change. Band fractions do.
* **Theme-supplied fonts/glyph sets** — loading user font files means parsing untrusted binary data. Rejected for now;
  `typography.scale` covers size. A future font choice would be a closed list of bundled faces.
* **Accept any palette and warn** — a warning is invisible if the text is. Rejected in favour of the contrast floor.

## Consequences

* New persisted/untrusted surfaces (a themes folder; `[layout]`, `[ascii]`) with caps, clamps and tests; recorded in
  SECURITY.md §6.
* The user can still write an ugly but legible theme or an overlapping layout; that is by design. `R` in the editor and
  Settings → RESET LAYOUT return to automatic.
* Polling wakes an otherwise idle (ambient) display every 2 s; cost is one directory listing and ≤ 32 `stat`s — measured
  as negligible but documented in PERFORMANCE.md.
* Effects defaults per theme (`[effects]` intensities) and in-app theme editing remain future work.

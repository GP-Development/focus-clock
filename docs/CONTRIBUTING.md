# Contributing

Applies to humans and AI agents equally. [CLAUDE.md](../CLAUDE.md) is the condensed operational version.

## Workflow

1. Read CLAUDE.md and the docs relevant to the area ([ARCHITECTURE.md](ARCHITECTURE.md) first).
2. Inspect the existing code; do not duplicate functionality that exists.
3. For non-trivial work write a short plan in `docs/plans/`; for significant decisions write an ADR in `docs/decisions/`.
4. Implement in small, reviewable steps on a feature branch (`claude/<topic>` for agent branches, `feature/<topic>` for people).
5. Quality gate: `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`
   (+ `cargo build --release` when relevant). Never claim a check passed without running it.
6. Update docs and CLAUDE.md "Current project state" in the *same* change.
7. Commit messages: imperative subject ≤ 72 chars, body explains *why*. One logical change per commit.

## Code conventions

* Rust 2024 edition, `rustfmt` defaults (`rustfmt.toml` only if justified), clippy clean at `-D warnings`.
* Naming: `snake_case` fns/modules, `UpperCamelCase` types, `SCREAMING_SNAKE` consts; crates are `focus-*`; no abbreviations except domain ones (`utc`, `dst`, `fps`).
* Errors: libraries return `Result<_, CrateError>` with a hand-written `enum` implementing `std::error::Error` (no `anyhow` in libs); `app` may log and recover. **No `unwrap()`/`expect()`** in non-test code (clippy-enforced as warnings → errors in CI); tests may use them with `#[allow]`.
* Logging: `tracing` macros only (`error!` unrecoverable-but-handled, `warn!` recovered anomalies, `info!` lifecycle, `debug!` decisions, `trace!` per-frame — and per-frame logs must be `trace`). Never `println!`.
* Modules: one concept per file; `lib.rs` re-exports the public API deliberately; keep `pub` surface small.
* Docs: every public item has a `///` doc comment (what and why, units, invariants). Modules have `//!` headers.
* No `unsafe` (see SECURITY.md §3). No new dependency without a DEPENDENCIES.md entry.
* Time: never call `Utc::now()`/`Instant::now()` outside `SystemTimeSource` (and egui's own frame clock in the shell).

## Documentation standards

* Distinguish **[IMPL]**, **[PART]**, **[PLAN]** honestly. Planned work is never described as working.
* Docs describe the repository *as it is*; if code and docs disagree, fix whichever is wrong in the same change.
* Keep CLAUDE.md concise; push long explanations into `docs/` and link.

## Review checklist

- [ ] Respects crate dependency direction (ARCHITECTURE.md §3)
- [ ] No frame-count timekeeping; time via `TimeSource`
- [ ] Tests added/updated, deterministic, no real clock
- [ ] No network/telemetry/unsafe introduced
- [ ] Docs + project state updated
- [ ] Performance: no new per-frame allocation in hot paths without justification

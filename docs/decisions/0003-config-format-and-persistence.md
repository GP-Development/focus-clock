# ADR-0003: TOML configuration with atomic writes and corruption recovery

* **Status:** Accepted
* **Date:** 2026-12-10
* **Deciders:** project bootstrap (lead architect)

## Context

Configuration is user-editable, long-lived and security-relevant (it is untrusted input read at start-up). It must
survive crashes mid-write, hand edits, version skew and corruption without losing the app.

## Decision

* Format: **TOML** via `serde` + `toml` (human-editable, comments allowed, spec in the project brief).
* Schema is versioned (`schema_version`), every struct uses `#[serde(default)]`, unknown keys are ignored (logged), so
  files from older *and* newer builds load.
* After parsing, `validate()` clamps/normalises every numeric and enum-like field and returns a list of corrections.
  Callers never see out-of-range values.
* Load is size-capped at 256 KiB and reads only the one fixed path in the per-user config directory.
* Save is atomic: serialise → write `config.toml.tmp` in the same directory → flush → `rename` over `config.toml`.
* On parse failure the bad file is renamed to `config.toml.corrupt` (single slot, overwritten) and defaults are used;
  the user is told via log + settings overlay. We never delete user data silently.
* Themes are separate TOML documents (`assets/themes/chronos.toml` embedded for the built-in; user themes later).
* Mutable runtime state (timers, focus history) will live in a *separate* file so config and state fail independently.

## Alternatives

* JSON (no comments), RON (niche), SQLite (overkill, native dependency), Windows registry (opaque, not portable/diffable).
* Direct overwrite of `config.toml` — risks truncated files on crash/power loss.

## Consequences

* (+) Robust against crashes/corruption; easy to inspect and back up; schema evolves additively.
* (−) Hand-rolled migration needed when a change is not additive (bump `schema_version`, add a migration fn + test).

//! Integration tests for persistence: round trip, corruption recovery, atomicity, hostile input.
#![allow(clippy::unwrap_used, clippy::expect_used)] // test helpers may panic on setup failure

use std::fs;

use focus_config::{
    AppConfig, ConfigStore, HourFormat, LoadOutcome, MAX_CONFIG_BYTES, PerformanceProfile,
    StoreError,
};

fn store() -> (tempfile::TempDir, ConfigStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = ConfigStore::new(dir.path().to_path_buf()).unwrap();
    (dir, store)
}

#[test]
fn missing_file_yields_defaults() {
    let (_d, s) = store();
    let r = s.load();
    assert_eq!(r.outcome, LoadOutcome::Missing);
    assert_eq!(r.config, AppConfig::default());
    assert!(r.notice().is_none());
}

#[test]
fn save_then_load_round_trips() {
    let (_d, s) = store();
    let mut cfg = AppConfig::default();
    cfg.clock.hour_format = HourFormat::H12;
    cfg.display.fullscreen = false;
    cfg.performance.profile = PerformanceProfile::Ambient;
    cfg.effects.grid = 0.25;
    s.save(&cfg).unwrap();
    let r = s.load();
    assert_eq!(r.outcome, LoadOutcome::Loaded);
    assert_eq!(r.config, cfg);
}

#[test]
fn save_creates_missing_directories_and_leaves_no_temp_file() {
    let base = tempfile::tempdir().unwrap();
    let nested = base.path().join("a").join("b");
    let s = ConfigStore::new(nested.clone()).unwrap();
    s.save(&AppConfig::default()).unwrap();
    assert!(nested.join("config.toml").is_file());
    assert!(!nested.join("config.toml.tmp").exists());
}

#[test]
fn repeated_saves_overwrite_atomically() {
    let (_d, s) = store();
    let mut cfg = AppConfig::default();
    for i in 0..5 {
        cfg.effects.grid = f64::from(i) / 10.0;
        s.save(&cfg).unwrap();
        assert_eq!(s.load().config.effects.grid, cfg.effects.grid);
    }
}

#[test]
fn garbage_is_quarantined_and_defaults_used() {
    let (d, s) = store();
    fs::write(s.path(), "][ not = toml ===").unwrap();
    let r = s.load();
    assert!(
        matches!(r.outcome, LoadOutcome::Recovered { .. }),
        "{:?}",
        r.outcome
    );
    assert_eq!(r.config, AppConfig::default());
    assert!(r.notice().unwrap().contains("config.toml.corrupt"));
    assert!(!s.path().exists(), "bad file must be moved away");
    assert_eq!(
        fs::read_to_string(d.path().join("config.toml.corrupt")).unwrap(),
        "][ not = toml ==="
    );
    // Next load is a clean "missing".
    assert_eq!(s.load().outcome, LoadOutcome::Missing);
}

#[test]
fn non_utf8_is_recovered() {
    let (_d, s) = store();
    fs::write(s.path(), [0xFF, 0xFE, 0x00, 0x80]).unwrap();
    assert!(matches!(s.load().outcome, LoadOutcome::Recovered { .. }));
}

#[test]
fn oversized_file_is_rejected_without_being_parsed() {
    let (_d, s) = store();
    let big = "# pad\n".repeat((MAX_CONFIG_BYTES as usize / 6) + 10);
    fs::write(s.path(), big).unwrap();
    let r = s.load();
    match r.outcome {
        LoadOutcome::Recovered { reason, .. } => assert!(reason.contains("larger")),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn newer_corrupt_does_not_clobber_user_values_in_valid_sections() {
    let (_d, s) = store();
    fs::write(
        s.path(),
        "[effects]\ngrid = 0.1\n[clock]\nhour_format = \"nonsense\"\n",
    )
    .unwrap();
    let r = s.load();
    assert_eq!(r.outcome, LoadOutcome::Loaded);
    assert_eq!(r.config.effects.grid, 0.1);
    assert_eq!(r.corrections.len(), 1);
    assert!(r.notice().unwrap().contains("repaired"));
}

#[test]
fn directory_in_place_of_file_is_unreadable_not_a_crash() {
    let (_d, s) = store();
    fs::create_dir(s.path()).unwrap();
    assert!(matches!(s.load().outcome, LoadOutcome::Unreadable { .. }));
}

#[test]
fn relative_directories_are_rejected() {
    assert!(matches!(
        ConfigStore::new("relative/dir".into()),
        Err(StoreError::NotAbsolute(_))
    ));
}

#[test]
fn stale_temp_file_from_a_crashed_save_is_harmless() {
    let (d, s) = store();
    s.save(&AppConfig::default()).unwrap();
    fs::write(d.path().join("config.toml.tmp"), "half writ").unwrap();
    assert_eq!(s.load().outcome, LoadOutcome::Loaded);
    s.save(&AppConfig::default()).unwrap();
    assert!(!d.path().join("config.toml.tmp").exists());
}

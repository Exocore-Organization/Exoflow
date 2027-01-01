#![cfg(target_os = "linux")]
#[path = "../src/native_android/lifecycle.rs"]
mod lifecycle;

use lifecycle::*;
use std::time::{Duration, Instant};

#[test]
fn one_engine_survives_ui_recreation_and_recovers_only_after_abnormal_exit() {
    let dir = &std::env::temp_dir().join(format!("exoflow-lease-{}", std::process::id()));
    std::fs::create_dir(dir).unwrap();
    let t = Instant::now();
    let mut app = Phase::Starting(t);
    assert!(app.waiting(dir, t));
    assert!(!app.waiting(dir, t + Duration::from_secs(61)));
    let owner = acquire(dir).unwrap();
    assert!(acquire(dir).is_err());
    assert!(app.waiting(dir, t));
    let mut reopened = Phase::default();
    assert!(reopened.waiting(dir, t));
    drop(owner);
    assert!(reopened.waiting(dir, t));
    assert!(!reopened.waiting(dir, t + Duration::from_secs(31)));
    assert!(!Phase::default().waiting(dir, t));
    let owner = acquire(dir).unwrap();
    assert!(reopened.waiting(dir, t));
    publish(dir, "!Stopped");
    drop(owner);
    assert!(!reopened.waiting(dir, t));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bounded_backoff_resets_after_sustained_connection() {
    let mut retries = Retries::default();
    for seconds in [1, 2, 4, 8] {
        assert_eq!(
            retries.delay(Duration::ZERO),
            Some(Duration::from_secs(seconds))
        );
    }
    assert_eq!(retries.delay(Duration::ZERO), None);
    assert_eq!(
        retries.delay(Duration::from_secs(120)),
        Some(Duration::from_secs(1))
    );
}

//! The log is one per process, so this has a process of its own.

use flairx_core::logging::{Detail, Logger};

#[test]
fn one_log_for_everything() {
    let t = tempfile::tempdir().unwrap();
    let file = t.path().join("Application.log");
    let log = Logger::install(&file);
    log.configure(true, Detail::Errors);
    let _ = std::thread::Builder::new().name("doomed".into()).spawn(|| panic!("told you")).unwrap().join();
    log::warn!(target: "flairx_core::net", "only a warning");
    log::info!(target: "flairx_core::status", "nothing");
    let all = log.entries();
    assert_eq!(all.len(), 2, "{all:?}");
    // The lines of a panic stay together.
    assert!(all[0].text.contains("thread doomed") && all[0].text.contains("told you"));
    assert_eq!((&*all[1].area, &*all[1].text), ("net", "only a warning"));

    log.configure(true, Detail::Normal);
    log::info!(target: "flairx_core::status", "done");
    log::debug!(target: "flairx_core::net", "too much");
    log::warn!(target: "somebody_else", "not ours");
    assert_eq!(log.entries().last().unwrap().text, "done");
    log.configure(true, Detail::Detailed);
    log::debug!(target: "flairx_core::net", "all of it");
    assert_eq!(log.entries().last().unwrap().text, "all of it");

    let other = t.path().join("XXMI.log");
    std::fs::write(&other, "from the launcher").unwrap();
    let report = log.report("FlairX", &[other]);
    assert!(report.starts_with("FlairX\n") && report.contains("told you") && report.contains("from the launcher"));

    log.clear().unwrap();
    assert!(log.entries().is_empty());
    log::info!(target: "flairx_core", "goes on");
    assert_eq!(log.entries().len(), 1);

    // It never grows without an end.
    let long = "x".repeat(1 << 20);
    (0..12).for_each(|_| log::info!(target: "flairx_core", "{long}"));
    let size = |f: &std::path::Path| f.metadata().unwrap().len();
    assert!(size(&file) <= 6 << 20 && size(&file.with_extension("old.log")) <= 6 << 20);
}

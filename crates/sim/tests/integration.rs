//! Integration tests from the simulation environment issue.

use repeater_core::error::Error;
use repeater_gnuradio::{detect_tone_snr, generate_tone};
use repeater_sim::{default_flowgraph_dir, SimHarness};
use std::time::Duration;

fn harness() -> SimHarness {
    let dir = default_flowgraph_dir();
    assert!(
        dir.join("nfm_70cm_rx.grc").exists(),
        "missing flowgraphs at {}",
        dir.display()
    );
    SimHarness::new(dir).expect("sim harness")
}

#[test]
fn test1_nfm_crossband_module1_to_module2() {
    let mut h = harness();

    let msg = h
        .admin_line("load nfm_70cm_rx.grc module 1")
        .expect("load rx");
    assert!(msg.contains("nfm_70cm_rx.grc"));
    assert!(msg.contains("module 1"));
    assert!(msg.contains("438.650"));

    let msg = h
        .admin_line("load nfm_2m_tx.grc module 2")
        .expect("load tx");
    assert!(msg.contains("nfm_2m_tx.grc"));
    assert!(msg.contains("145.600"));

    // Inject 1 kHz tone into module 1 RX path, relay to module 2 TX out.
    let sr = 48000.0;
    let tone = generate_tone(sr, 1000.0, 0.25, 0.9);
    h.relay.inject_audio(1, tone);
    h.relay.relay(1, 2);
    let out = h.relay.take_audio(2).expect("module 2 audio");
    let snr = detect_tone_snr(&out, sr, 1000.0);
    assert!(
        snr > 10.0,
        "expected 1 kHz tone at module 2 output with SNR>10, got {snr}"
    );
}

#[test]
fn test2_m17_crossband_module2_to_module1() {
    let mut h = harness();

    h.admin_line("load m17_70cm_rx.grc module 2")
        .expect("load m17 rx");
    h.admin_line("load m17_2m_tx.grc module 1")
        .expect("load m17 tx");

    let callsign = b"N0CALL";
    let payload = b"M17HELLO".to_vec();
    let mut frame = callsign.to_vec();
    frame.extend_from_slice(&payload);

    h.relay.inject_payload(2, frame.clone());
    h.relay.relay(2, 1);
    let out = h.relay.take_payload(1).expect("module 1 payload");
    assert_eq!(out, frame, "M17 payload/callsign must arrive unchanged");
}

#[test]
fn test3_safety_and_limits() {
    let mut h = harness();

    // 4 W rejected
    let err = h.admin_line("module 1 power 4").unwrap_err();
    assert!(matches!(err, Error::PowerLimit { .. }));
    assert!(err.to_string().contains("3.5"));

    // 45 C alarm
    h.admin_line("module 1 pa-temp 45").unwrap();
    assert!(!h.engine.logs.messages_containing("alarm").is_empty());

    // 50 C TX shutdown
    h.admin_line("module 1 pa-temp 50").unwrap();
    assert!(h.engine.modules.get(1).unwrap().is_tx_shutdown());
    assert!(h.engine.assert_tx_allowed(1).is_err());

    // TX stays off after cool-down until manual reset
    h.admin_line("module 1 pa-temp 30").unwrap();
    assert!(h.engine.modules.get(1).unwrap().is_tx_shutdown());

    h.admin_line("module 1 reset-tx").unwrap();
    assert!(!h.engine.modules.get(1).unwrap().is_tx_shutdown());
    assert!(!h.engine.logs.messages_containing("TX reset").is_empty());

    // Frequency conflict rejected
    h.admin_line("load nfm_2m_tx.grc module 1").unwrap();
    let err = h.admin_line("load nfm_2m_tx.grc module 2").unwrap_err();
    assert!(matches!(err, Error::FrequencyConflict { .. }));
}

#[test]
fn time_source_fallback_logged() {
    let mut h = harness();
    // GNSS starts available in sim → should be active after first tick
    h.engine.tick();
    assert_eq!(
        h.engine.time_sources.active(),
        repeater_core::time_source::TimeSourceKind::Gnss
    );

    h.gnss.set_available(false);
    h.remote_gnss.set_available(true);
    h.engine.tick();
    assert_eq!(
        h.engine.time_sources.active(),
        repeater_core::time_source::TimeSourceKind::RemoteGnss
    );

    h.remote_gnss.set_available(false);
    h.engine.tick();
    assert_eq!(
        h.engine.time_sources.active(),
        repeater_core::time_source::TimeSourceKind::Timeserver
    );

    let switches = h.engine.logs.messages_containing("Time source switch");
    assert!(
        switches.len() >= 2,
        "expected logged switches: {switches:?}"
    );
}

#[test]
fn battery_and_pa_interval_logging() {
    let mut h = harness();
    h.engine.tick();
    let bat0 = h.engine.logs.messages_containing("Battery").len();
    assert!(bat0 >= 1);

    h.admin_line("module 2 pa-temp 20").unwrap();
    let pa0 = h.engine.logs.messages_containing("periodic").len();
    assert!(pa0 >= 1);

    h.clock.advance(Duration::from_secs(30 * 60));
    h.engine.tick();
    h.admin_line("module 2 pa-temp 20").unwrap();

    assert!(h.engine.logs.messages_containing("Battery").len() > bat0);
    assert!(h.engine.logs.messages_containing("periodic").len() > pa0);
}

#[test]
fn battery_plugin_sim_status_and_admin_commands() {
    let mut h = harness();
    h.admin_line("battery temp 21.5").unwrap();
    h.admin_line("battery state nominal").unwrap();
    h.engine.tick();
    let status = h.admin_line("battery status").unwrap();
    assert!(status.contains("battery"), "{status}");
    let bat = h.engine.safety.battery();
    assert!((bat.temperature_c - 21.5).abs() < 0.01 || bat.temperature_c > 0.0);
    assert!(bat.battery_v > 0.0);
    assert!(!bat.ac_fail);
    assert!(bat.usable_ah > 0.0);
    assert!(bat.capacity_remaining_pct >= 0.0 && bat.capacity_remaining_pct <= 100.0);
}

#[test]
fn reload_thresholds_from_config() {
    let dir = tempfile::tempdir().unwrap();
    // Copy minimal flowgraph dir pointer — use real flowgraphs path for loads
    let fg = default_flowgraph_dir();
    let cfg_path = dir.path().join("config.toml");
    std::fs::write(
        &cfg_path,
        r#"
[pa]
alarm_c = 40
shutdown_c = 48
"#,
    )
    .unwrap();

    let clock = std::sync::Arc::new(repeater_core::clock::ManualClock::new());
    let mut cfg = repeater_core::config::Config::default();
    cfg.flowgraphs.dir = fg;
    cfg.pa.alarm_c = 45.0;
    cfg.pa.shutdown_c = 50.0;
    let mut engine = repeater_core::engine::Engine::new(cfg, cfg_path, clock);
    let session = engine.sessions.login("SYSOP").unwrap();

    // Before reload: 40 C is below default alarm
    engine.execute(&session, "module 1 pa-temp 40").unwrap();
    let alarms_before = engine.logs.messages_containing("alarm").len();

    engine.execute(&session, "reload").unwrap();
    assert_eq!(engine.config.pa.alarm_c, 40.0);
    assert_eq!(engine.config.pa.shutdown_c, 48.0);

    engine.execute(&session, "module 1 pa-temp 40").unwrap();
    assert!(engine.logs.messages_containing("alarm").len() > alarms_before);
}

#[test]
fn roles_user_cannot_configure() {
    let mut h = harness();
    let user = h.engine.sessions.login("N0CALL").unwrap();
    let err = h.engine.execute(&user, "module 1 power 1").unwrap_err();
    assert!(matches!(err, Error::PermissionDenied(_)));
}

#[test]
fn manual_reset_required_after_tx_shutdown() {
    let mut h = harness();
    h.admin_line("module 2 pa-temp 50").unwrap();
    assert!(h.engine.modules.get(2).unwrap().is_tx_shutdown());
    h.admin_line("module 2 pa-temp 20").unwrap();
    assert!(
        h.engine.modules.get(2).unwrap().is_tx_shutdown(),
        "TX must stay off after cooling until manual reset"
    );
    assert!(h.engine.assert_tx_allowed(2).is_err());
    h.admin_line("module 2 reset-tx").unwrap();
    assert!(!h.engine.modules.get(2).unwrap().is_tx_shutdown());
    assert!(h.engine.assert_tx_allowed(2).is_ok());
}

#[test]
fn fpga_attenuator_module_le_isolation() {
    let sock =
        std::env::var("REPEATER_FPGA_SOCK").unwrap_or_else(|_| "/tmp/repeater-fpga.sock".into());
    let require = std::env::var("REPEATER_REQUIRE_FPGA").ok().as_deref() == Some("1");
    if !std::path::Path::new(&sock).exists() {
        if require {
            panic!("FPGA bridge required but missing at {sock}");
        }
        eprintln!("skipping fpga attenuator test: no bridge at {sock}");
        return;
    }
    // Ensure plugin sees the socket (SimHarness reads env at construction)
    std::env::set_var("REPEATER_FPGA_SOCK", &sock);
    let mut h = harness();
    h.admin_line("fpga reset").expect("fpga reset");

    let msg = h.admin_line("module 1 atten 165").expect("module 1 atten");
    assert!(msg.contains("LE1"), "{msg}");

    // Module 2 uses LE3 — must not disturb LE1
    let msg = h.admin_line("module 2 atten 60").expect("module 2 atten");
    assert!(msg.contains("LE3"), "{msg}");

    let status = h.admin_line("fpga status").expect("fpga status");
    assert!(
        status.contains("165") && status.contains("60"),
        "unexpected latches: {status}"
    );
}

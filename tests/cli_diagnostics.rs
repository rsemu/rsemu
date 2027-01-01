//! Device diagnostics work even in a build without trace hooks.
#![cfg(all(feature = "cli", feature = "machine-apple1"))]

use std::process::Command;

#[test]
fn exit_diagnostics_leave_the_guest_and_stdout_unchanged() {
    let run = |flags: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_rsemu"))
            .args(["run", "apple1", "--headless", "--for", "10ms"])
            .args(flags)
            .output()
            .unwrap();
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{err}");
        (String::from_utf8(out.stdout).unwrap(), err)
    };
    let (plain, err) = run(&[]);
    assert!(plain.contains("state hash "), "{plain}");
    assert!(!err.contains("wram.dirty_pages="));
    let (reported, err) = run(&["--diagnostics"]);
    assert_eq!(reported, plain);
    let (_, quiet) = run(&["--quiet", "--diagnostics"]);
    for name in ["bytes", "page_bytes", "dirty_pages"] {
        let value = |text: &str| {
            let prefix = format!("wram.{name}=");
            let mut values = text.lines().filter_map(|line| line.strip_prefix(&prefix));
            let n = values
                .next()
                .unwrap_or_else(|| panic!("{prefix} missing in {text}"));
            assert!(values.next().is_none());
            n.parse::<u64>().unwrap()
        };
        assert_eq!(value(&err), value(&quiet));
    }
}

#[test]
fn periodic_samples_use_exact_clocks_and_include_the_last_partial_interval() {
    let run = |flags: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_rsemu"))
            .args(["run", "apple1", "-q"])
            .args(flags)
            .output()
            .unwrap();
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{err}");
        let times = err
            .lines()
            .filter_map(|line| line.strip_suffix(" wram.bytes=4096"))
            .map(|stamp| stamp.strip_prefix('@').unwrap().parse::<u128>().unwrap())
            .collect::<Vec<_>>();
        (out.stdout, times)
    };
    for (span, expected) in [
        ("@0", vec![0]),
        ("@20", vec![0, 7, 14, 20]),
        ("@21", vec![0, 7, 14, 21]),
    ] {
        let (_, clocks) = run(&["--for", span, "--sample-device", "wram", "@7"]);
        assert_eq!(clocks, expected);
    }

    let (plain, _) = run(&["--headless", "--until", "23ms"]);
    let (sampled, clocks) = run(&["--until", "23ms", "--sample-device", "wram", "6ms"]);
    let step = rsemu_host::time::parse("6ms").unwrap().raw();
    let end = rsemu_host::time::parse("23ms").unwrap().raw();
    assert_eq!(clocks, [0, step, step * 2, step * 3, end]);
    assert_eq!(plain, sampled, "even across drain boundaries");
}

#[test]
fn a_bad_sample_request_is_refused_before_the_run() {
    for (flags, reason) in [
        (vec!["wram", "@0"], "positive"),
        (vec!["wram", "oops"], "--sample-device"),
        (vec!["missing", "1ms"], "no device"),
        (
            vec!["wram", "1ms", "--sample-device", "wram", "2ms"],
            "duplicate",
        ),
        (vec!["wram", "1ms", "--console", "tty"], "headless"),
        (
            vec!["wram", "1ms", "--sample-changes", "wram", "1ms"],
            "duplicate",
        ),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_rsemu"))
            .args(["run", "apple1", "--sample-device"])
            .args(flags)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(err.contains(reason), "{err}");
        assert!(!String::from_utf8(out.stdout).unwrap().contains("ran to"));
    }
}

#[test]
fn change_samples_report_initial_values_and_skip_unchanged_deadlines() {
    let run = |extra: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_rsemu"))
            .args(["run", "apple1", "-q", "--for", "@20"])
            .args(extra)
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stderr).unwrap()
    };
    let full = run(&["--sample-device", "wram", "@7"]);
    let initial: String = full
        .lines()
        .filter(|line| line.starts_with("@0 "))
        .map(|line| format!("{line}\n"))
        .collect();
    assert!(initial.contains("@0 wram.bytes=4096"));
    assert_eq!(run(&["--sample-changes", "wram", "@7"]), initial);
}

#[cfg(feature = "machine-esp32")]
#[allow(dead_code)]
#[path = "esp32/program.rs"]
mod program;

#[cfg(feature = "machine-esp32")]
#[test]
fn change_samples_capture_the_secondary_core_release() {
    let mut flash = vec![0xff; 0x1_0000];
    flash.extend_from_slice(&program::image(program::ESP32, 0x1_0000));
    let name = format!("rsemu-esp32-sample-{}.bin", std::process::id());
    let path = std::env::temp_dir().join(&name);
    std::fs::write(&path, flash).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_rsemu"))
        .current_dir(std::env::temp_dir())
        .args([
            "run",
            "esp32",
            "--media",
            &format!("flash={name}"),
            "--for",
            "10ms",
        ])
        .args(["--sample-changes", "dport", "100us"])
        .args(["--sample-device", "rtc", "4ms"])
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{err}");
    let values = |name: &str| {
        err.lines()
            .filter_map(|line| line.split_once(' ')?.1.split_once('='))
            .filter_map(|(key, value)| (key == name).then_some(value))
            .collect::<Vec<_>>()
    };
    assert_eq!(values("rtc.sw_pro_resets"), ["0"; 4], "{err}");
    assert_eq!(values("rtc.wdt_app_resets"), ["0"; 4]);
    assert_eq!(values("dport.app_releases"), ["0", "1"], "{err}");
    assert_eq!(
        values("dport.last_release_addr"),
        ["0x00000000", "0x40081000"]
    );
}

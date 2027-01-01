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
fn run_esp32(fixture: &str, args: &str) -> (Vec<u8>, String) {
    let mut flash = vec![0xff; 0x1_0000];
    flash.extend_from_slice(&program::image(program::ESP32, 0x1_0000));
    let name = format!("rsemu-esp32-{fixture}-{}.bin", std::process::id());
    let path = std::env::temp_dir().join(&name);
    std::fs::write(&path, flash).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_rsemu"))
        .current_dir(std::env::temp_dir())
        .args(["run", "esp32", "--media", &format!("flash={name}")])
        .args(args.split_ascii_whitespace())
        .output()
        .unwrap();
    std::fs::remove_file(path).unwrap();
    let err = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{err}");
    (out.stdout, err)
}

#[cfg(feature = "machine-esp32")]
#[test]
fn change_samples_capture_the_secondary_core_release() {
    let (_, err) = run_esp32(
        "sample",
        "--for 10ms --sample-changes dport 100us --sample-device rtc 4ms",
    );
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

#[cfg(feature = "machine-esp32")]
#[test]
fn conditional_stops_preserve_serial_output_and_final_samples() {
    // Stop between reporting intervals, then reproduce that exact
    // instant without sampling. The capture includes the final UART tail.
    let run = |args: &str| run_esp32("stop", &format!("--capture console {args}"));
    let (stopped, log) = run("--for 10ms --stop-when dport app_releases changed 100us \
         --stop-when dport app_hold == false 1s --sample-device dport 9ms");
    let tick = log
        .lines()
        .find_map(|s| s.strip_prefix("rsemu: matched dport.app_releases=1 at "))
        .unwrap();
    assert!(tick.starts_with('@') && tick != "@0");
    assert!(log.contains(&format!("{tick} dport.app_releases=1\n")));
    assert_eq!(log.matches(" dport.app_releases=1\n").count(), 1);
    let (same, _) = run(&format!("--headless --until {tick}"));
    assert_eq!(stopped, same);
    let (at_end, log) = run(&format!(
        "--until {tick} --stop-when dport app_releases > 0 1s"
    ));
    assert!(log.contains(&format!("matched dport.app_releases=1 at {tick}")));
    assert_eq!(at_end, same);
}

#[cfg(feature = "machine-esp32")]
#[test]
fn changed_uses_the_restored_value_and_relative_intervals() {
    let file = format!("rsemu-esp32-stop-{}.state", std::process::id());
    let (_, log) = run_esp32(
        "resume",
        &format!("--for 8ms --sample-changes dport 1ms --save-state {file}"),
    );
    assert!(log.contains("@0 dport.app_hold=true"));
    assert!(log.contains(" dport.app_hold=false"));
    let (resumed, log) = run_esp32(
        "resume",
        &format!(
            "--load-state {file} --until 9ms --stop-when dport app_hold changed 100us \
             --sample-device dport 600us"
        ),
    );
    std::fs::remove_file(std::env::temp_dir().join(file)).unwrap();
    let ticks = |time| rsemu_host::time::parse(time).unwrap().raw();
    let start = ticks("8ms");
    assert!(log.contains(&format!("@{start} dport.app_hold=false")));
    assert!(log.contains(&format!("@{} dport.app_hold=false", start + ticks("600us"))));
    assert!(log.contains(&format!("no condition matched by @{}", ticks("9ms"))));
    let (full, _) = run_esp32("resume", "--headless --until 9ms");
    let hash = |out: Vec<u8>| {
        String::from_utf8(out)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("state hash "))
            .unwrap()
            .to_owned()
    };
    assert_eq!(hash(resumed), hash(full));
}

#[test]
fn headless_conditions_test_the_initial_state_and_the_deadline() {
    let run = |args: &str| {
        let out = Command::new(env!("CARGO_BIN_EXE_rsemu"))
            .args(["run", "apple1", "-q"])
            .args(args.split_ascii_whitespace())
            .output()
            .unwrap();
        let err = String::from_utf8(out.stderr).unwrap();
        assert!(out.status.success(), "{err}");
        (out.stdout, err)
    };
    let (initial, _) = run("--headless --until @0");
    let (stopped, log) = run("--until @23 --stop-when wram bytes changed @3 \
         --stop-when wram bytes >= 0x1000 @2 --sample-device wram @11");
    assert_eq!(initial, stopped);
    assert!(log.contains("matched wram.bytes=4096 at @0\n"), "{log}");
    assert_eq!(log.matches(" wram.bytes=4096\n").count(), 1);

    let (full, _) = run("--headless --until @23");
    let (expired, log) = run("--stop-when wram bytes == 0x1000 @5 --until @23");
    assert_eq!(expired, full);
    assert!(log.contains("no condition matched by @23\n"), "{log}");
}

#[test]
fn invalid_stop_conditions_are_refused_even_after_an_initial_match() {
    for (args, reason) in [
        (vec!["missing", "bytes", "changed", "@1"], "no device"),
        (vec!["wram", "absent", "changed", "@1"], "no diagnostic"),
        (vec!["wram", "bytes", "changed", "@0"], "positive"),
        (vec!["wram", "bytes", "=", "1", "1ms"], "comparison"),
        (vec!["wram", "bytes", "<", "-1", "1ms"], "unsigned"),
        (
            vec!["wram", "bytes", "changed", "@1", "--console", "tty"],
            "headless",
        ),
    ] {
        let out = Command::new(env!("CARGO_BIN_EXE_rsemu"))
            .args(["run", "apple1"])
            .args(["--stop-when", "wram", "bytes", "==", "4096", "1ms"])
            .arg("--stop-when")
            .args(args)
            .output()
            .unwrap();
        let err = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(2), "{err}");
        assert!(err.contains(reason), "{err}");
        assert!(!err.contains("matched "), "{err}");
    }
}

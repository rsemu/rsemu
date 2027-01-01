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

//! Command-line conversion needs syntax and source text, no ROMs.
#![cfg(feature = "cli")]

use std::io::Write;
use std::process::{Command, Output, Stdio};

fn convert(args: &[&str], input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rsemu"))
        .arg("convert")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn stdin_conversion_retains_includes_and_the_final_newline() {
    let source = b"# Standalone fragment\r\ninclude \"missing.machine\"\r\n";
    let out = convert(&["-", "--json"], source);
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("\"include\""));
    for args in [&["--machine", "-"][..], &["-"]] {
        let back = convert(args, &out.stdout);
        assert!(back.status.success(), "{back:?}");
        assert_eq!(back.stdout, source);
    }
}

#[test]
fn invalid_inputs_keep_stdout_empty() {
    for (args, input) in [
        (&["-", "--json"][..], "machine \"bad\" {"),
        (&["-", "--machine"], "{}"),
        (&["-", "--bad"], ""),
        (&[], ""),
    ] {
        let out = convert(args, input.as_bytes());
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
}

#[cfg(feature = "machine-apple1")]
#[test]
fn a_shipped_board_can_be_exported_by_name() {
    let json = convert(&["apple1"], b"");
    assert!(json.status.success(), "{json:?}");
    let out = convert(&["-", "--machine"], &json.stdout);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        out.stdout,
        rsemu::machine::catalog::machine("apple1")
            .unwrap()
            .source
            .as_bytes()
    );
}

//! Static inspection should work with only the core device classes.

#![cfg(feature = "cli")]

use std::io::{ErrorKind, Write};
use std::process::{Command, Output, Stdio};

fn validate(args: &[&str], text: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_rsemu"))
        .arg("validate")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let sent = child.stdin.take().unwrap().write_all(text.as_bytes());
    let output = child.wait_with_output().unwrap();
    // A malformed option can make the CLI exit before reading stdin.
    // A successful validation must always have received the entire board.
    if let Err(error) = sent {
        assert_eq!(error.kind(), ErrorKind::BrokenPipe);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
    }
    output
}

const BOARD: &str = r#"machine "sample" {
    param bytes = 256
    osc master = 315000000/22 Hz
    space bus { width = 16 }
    object rom "rom" { size = bytes, image = "bios" }
    object extra "rom" { size = bytes, image = "extra?" }
    object ram "ram" { size = bytes }
    map bus 0 size bytes = split(rom, ram)
    map bus 0x8000 size 0x100 = mirror(alias(extra, 0x10))
    object a "wire.not" {}
    object b "wire.not" {}
    wire vcc -> a.in
    wire a.out -> b.in
}"#;

#[test]
fn a_resolved_board_needs_no_media_for_static_checks() {
    let out = validate(&["-", "--all", "-p", "bytes=4K"], BOARD);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    for part in [
        "passed static checks",
        "media \"bios\"  --bios <file>",
        "optional media \"extra\"  --media extra=<file>",
        "osc master = 157500000/11 Hz",
        "object rom \"rom\"",
        "map bus 0x0 size 0x1000 = split(rom, ram)",
        "map bus 0x8000 size 0x100 = mirror(alias(extra, 0x10))",
        "wire a.out -> b.in",
        "wire vcc -> a.in",
    ] {
        assert!(text.contains(part), "missing {part:?} from {text}");
    }
    let out = validate(&["-", "--map"], BOARD);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("map bus 0x0 size 0x100 = split(rom, ram)"));
    assert!(!text.contains("object rom") && !text.contains("wire a.out"));
}

#[test]
fn map_at_distinguishes_spaces_and_keeps_the_window_offset() {
    let board = BOARD.replace(
        "space bus",
        "space io { width = 16 }\n    map io 0xf0 size 0x10 = ram\n    space bus",
    );
    let out = validate(&["-", "--map-at", "255", "--all"], &board);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("map bus 0x0 size 0x100 (offset 0xff) = split(rom, ram)"));
    assert!(text.contains("map io 0xf0 size 0x10 (offset 0xf) = ram"));
    assert!(!text.contains("0x8000"));
    assert!(text.contains("wire a.out"));
    let out = validate(&["-", "--map-at", "bus:0xFF", "--dot"], &board);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("(offset 0xff) read") && text.contains("(offset 0xff) write"));
    assert!(!text.contains("label=\"io\"") && !text.contains("extra"));

    let out = validate(&["-", "--map-at", "0x8000"], BOARD);
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("map bus 0x8000 size 0x100 (offset 0x0) = mirror(alias(extra, 0x10))")
    );
}

#[test]
fn map_at_rejects_gaps_and_invalid_queries_before_output() {
    for address in [
        "0x100",
        "bus:0x7fff",
        "0x8100",
        "0xffffffffffffffff",
        "nonexistent:0",
        ":0",
        "bus:",
        "0x",
        "-1",
        "18446744073709551616",
    ] {
        let out = validate(&["-", "--map-at", address, "--dot"], BOARD);
        assert_eq!(out.status.code(), Some(2), "{address}: {out:?}");
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
    let out = validate(&["-", "--map-at", "0", "--map-at", "1"], BOARD);
    assert_eq!(out.status.code(), Some(2));
}

#[test]
fn invalid_descriptions_point_to_the_source_before_any_listing() {
    for bad in [
        BOARD.replace("wire.not", "missing.class"),
        BOARD.replace("0x8000", "0xff80"),
        BOARD.replace("b.in", "b.bad"),
        BOARD.replace("wire a.out", "wire nope.out"),
    ] {
        let out = validate(&["-", "--all"], &bad);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(out.stdout.is_empty());
        let error = String::from_utf8(out.stderr).unwrap();
        assert!(error.contains("<stdin>:") && error.contains('^'), "{error}");
    }
}

#[test]
fn validation_distinguishes_bad_arguments_from_board_errors() {
    for args in [
        &[][..],
        &["-", "-p"],
        &["-", "-p", "no-value"],
        &["-", "--run"],
    ] {
        let out = validate(args, "");
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
    assert!(validate(&["--help"], "").status.success());
}

#[cfg(feature = "machine-apple1")]
#[test]
fn a_board_name_and_run_parameter_select_the_expanded_map() {
    let out = validate(&["apple1", "--param", "ram=8K", "--map"], "");
    assert!(out.status.success(), "{out:?}");
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("map cpubus 0x0 size 0x2000 = wram")
    );
}

#[test]
fn dot_names_both_sides_of_a_split_and_filters_by_connection_kind() {
    let out = validate(&["-", "--dot", "-p", "bytes=4K"], BOARD);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.starts_with("digraph machine {\n"));
    assert!(text.ends_with("}\n"));
    for fragment in [
        "s0 -> d0",
        "0x0 size 0x1000 read",
        "s0 -> d2",
        "0x0 size 0x1000 write",
        "s0 -> d1",
        "0x8000 size 0x100 mirror alias +0x10",
        "157500000/11 Hz",
        "d3 -> d4",
        "out -> in",
        "t0 -> d3",
        "vcc",
    ] {
        assert!(text.contains(fragment), "missing {fragment} from {text}");
    }
    assert!(!text.contains("bios"));
    let wires = validate(&["-", "--dot", "--wires"], BOARD);
    assert!(wires.status.success(), "{wires:?}");
    let text = String::from_utf8(wires.stdout).unwrap();
    assert!(text.contains("d3 -> d4") && text.contains("wire.not"));
    assert!(!text.contains("rom") && !text.contains("master") && !text.contains("bus"));
    let bad = validate(&["-", "--dot"], &BOARD.replace("b.in", "x.in"));
    assert_eq!(bad.status.code(), Some(1));
    assert!(bad.stdout.is_empty());
}

#[cfg(feature = "machine-apple1")]
#[test]
fn dot_shows_the_clock_divider_and_the_processor_bus() {
    let out = validate(&["apple1", "--dot", "--map", "--clocks"], "");
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    for part in ["clock 1/14", "cpubus", " -> s0 ", " -> d"] {
        assert!(text.contains(part), "{part} missing from {text}");
    }
}

#[test]
fn dot_keeps_quotes_and_backslashes_inside_the_board_label() {
    let source = BOARD.replace("sample", r#"a\"b\\N"#);
    let out = validate(&["-", "--dot"], &source);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains(r#"label="a\"b\\N""#), "{text}");
}

#[cfg(feature = "machine-apple1")]
#[test]
fn clocks_list_the_sources_used_by_devices() {
    let out = validate(&["apple1", "--clocks"], "");
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains(" = master * 1 / 14"), "{text}");
}

#[test]
fn wires_for_includes_either_end_and_filters_rails_and_graphs_too() {
    let out = validate(&["-", "--wires-for", "a", "--all"], BOARD);
    assert!(out.status.success(), "{out:?}");
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("wire vcc -> a.in") && text.contains("wire a.out -> b.in"));
    let out = validate(&["-", "--wires-for", "a.in", "--all"], BOARD);
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("wire vcc -> a.in") && !text.contains("a.out"));
    for endpoint in ["a.out", "b", "b.in"] {
        let out = validate(&["-", "--dot", "--wires-for", endpoint], BOARD);
        assert!(out.status.success(), "{out:?}");
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("d3 -> d4") && !text.contains("vcc"));
    }
    for args in [
        &["-", "--wires-for", "a.ou"][..],
        &["-", "--wires-for", "unknown", "--dot"],
        &["-", "--wires-for", "a", "--wires-for", "b"],
    ] {
        let out = validate(args, BOARD);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
}

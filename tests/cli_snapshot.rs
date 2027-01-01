//! Exercise the public interface with files from a class the catalog
//! does not know. Offline tools need only the snapshot format.
#![cfg(feature = "cli")]

use std::path::PathBuf;
use std::process::{Command, Output};

use rsemu_core::state::{MachineShape, StateWriter};

struct Files(PathBuf);

impl Files {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("rsemu-state-{}-{name}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_rsemu"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn compare_native_states_without_loading_a_device() {
    let files = Files::new("diff");
    let mut shape = MachineShape::new();
    shape.add_device("board.ram", "fixture").unwrap();
    shape.add_region("mem", "board.ram", 0x8000, 0x100);
    shape.add_device("bus", "no-state").unwrap();
    let mut a = StateWriter::new(shape.clone());
    a.raw_chunk("board.ram", "fixture", 3, &[1, 2, 3]).unwrap();
    a.raw_chunk("removed", "other", 1, &[]).unwrap();
    shape.add_feature("new");
    let mut b = StateWriter::new(shape);
    b.raw_chunk("board.ram", "fixture", 4, &[1, 2]).unwrap();
    b.raw_chunk("added", "other", 1, &[]).unwrap();
    std::fs::write(files.0.join("a state"), a.to_vec().unwrap()).unwrap();
    std::fs::write(files.0.join("b"), b.to_vec().unwrap()).unwrap();
    let out = files.run(&["snapshot", "info", "a state"]);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(
        text.contains("2 chunks") && text.contains("\"fixture\" v3"),
        "{text}"
    );
    assert!(text.contains(r#"region "mem"/"board.ram" at 0x8000, 0x100 bytes"#));
    assert!(text.contains(r#"device "bus" "no-state" without a chunk"#));
    let out = files.run(&["snapshot", "diff", "a state", "a state"]);
    assert!(out.status.success());
    let out = files.run(&["snapshot", "diff", "a state", "b"]);
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    for expected in ["new", "+ \"added\"", "- \"removed\"", "v4", "at 0x2"] {
        assert!(text.contains(expected), "{text}");
    }
}

#[test]
fn diff_includes_pending_host_input_while_the_guest_hash_omits_it() {
    use rsemu_core::state::Sink;
    let files = Files::new("host-input");
    let mut state = StateWriter::new(MachineShape::new());
    state.raw_chunk("ram", "memory", 1, b"hello").unwrap();
    std::fs::write(files.0.join("before"), state.to_vec().unwrap()).unwrap();
    {
        let mut queue = state.chunk("/chardev", "machine.chardev", 1).unwrap();
        queue.write_u64(2).unwrap();
        queue.write_str("console").unwrap();
        queue.write_bytes(b"abc").unwrap();
    }
    std::fs::write(files.0.join("after"), state.to_vec().unwrap()).unwrap();
    let hash = |name| {
        let out = files.run(&["snapshot", "hash", name]);
        assert!(out.status.success());
        out.stdout
    };
    assert_eq!(hash("before"), hash("after"));
    let out = files.run(&["snapshot", "diff", "before", "after"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8(out.stdout).unwrap().contains("/chardev"));
}

#[test]
fn a_bad_container_is_distinct_from_a_different_snapshot() {
    let files = Files::new("errors");
    let empty = StateWriter::new(MachineShape::new()).to_vec().unwrap();
    std::fs::write(files.0.join("a"), empty).unwrap();
    std::fs::write(files.0.join("bad"), b"invalid").unwrap();
    for args in [
        &["snapshot", "info", "bad"][..],
        &["snapshot", "hash", "bad"],
        &["snapshot", "extract", "bad", "ram"],
        &["snapshot", "diff", "a", "bad"],
        &["snapshot", "info", "missing"],
        &["snapshot", "info", "a", "extra"],
        &["snapshot", "diff", "a"],
    ] {
        let out = files.run(args);
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
        assert!(!out.stderr.is_empty());
    }
}

#[cfg(feature = "machine-apple1")]
#[test]
fn a_resumed_run_adds_to_the_saved_time_and_can_replace_its_own_checkpoint() {
    let files = Files::new("resume");
    let run = |extra: &[&str]| {
        let mut args = vec!["run", "apple1", "--headless"];
        args.extend(extra);
        let out = files.run(&args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["--for", "250ms", "--save-state", "my save"]);
    run(&[
        "--for",
        "250ms",
        "--load-state",
        "my save",
        "--save-state",
        "my save",
    ]);
    run(&["--for", "500ms", "--save-state", "reference"]);
    let out = files.run(&["snapshot", "diff", "my save", "reference"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[cfg(feature = "machine-apple1")]
#[test]
fn refused_resumes_and_output_collisions_preserve_the_existing_files() {
    let files = Files::new("refuse");
    let old = files.0.join("old");
    std::fs::write(&old, b"original").unwrap();
    for args in [
        ["--load-state", "old", "--save-state", "old"],
        ["--save-state", "old", "--record-input", "./old"],
        ["--load-state", "old", "--record-input", "./old"],
        ["--load-state", "missing", "--save-state", "old"],
    ] {
        let mut all = vec!["run", "apple1", "--headless", "--for", "1ms"];
        all.extend(args);
        let out = files.run(&all);
        assert_eq!(out.status.code(), Some(2), "{all:?}");
        assert_eq!(std::fs::read(&old).unwrap(), b"original");
    }
}

#[cfg(feature = "machine-gameboy")]
#[test]
fn an_absolute_deadline_resumes_on_the_same_scheduler_boundary() {
    let files = Files::new("until");
    std::fs::write(
        files.0.join("idle.gb"),
        rsemu_dev_gb::cart::synthetic_image(2, 0, 0, &[0x18, 0xfe]),
    )
    .unwrap();
    let run = |extra: &[&str]| {
        let mut args = vec![
            "run",
            "gameboy",
            "--headless",
            "--cart",
            "idle.gb",
            "--no-nvram",
        ];
        args.extend(extra);
        let out = files.run(&args);
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    // Two separately rounded 1ms spans fall one clock unit short of
    // 2ms. The scheduler can defer a whole round at that boundary.
    run(&["--for", "1ms", "--save-state", "partial"]);
    run(&[
        "--until",
        "2ms",
        "--load-state",
        "partial",
        "--save-state",
        "partial",
    ]);
    run(&["--for", "2ms", "--save-state", "whole"]);
    assert!(
        files
            .run(&["snapshot", "diff", "partial", "whole"])
            .status
            .success()
    );
    run(&[
        "--until",
        "1ms",
        "--load-state",
        "partial",
        "--save-state",
        "partial",
    ]);
    assert!(
        files
            .run(&["snapshot", "diff", "partial", "whole"])
            .status
            .success()
    );
}

#[test]
fn relative_and_absolute_bounds_are_mutually_exclusive() {
    let files = Files::new("bounds");
    for (a, b) in [("--for", "--until"), ("--until", "--for")] {
        let out = files.run(&["run", "board", a, "2ms", b, "1ms"]);
        assert_eq!(out.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&out.stderr).contains("choose either --for or --until"));
    }
}

#[test]
fn extract_preserves_binary_bytes_and_diff_finds_late_changes() {
    let files = Files::new("extract");
    let mut payload = vec![0xff; 12_289];
    payload[4] = 0;
    payload[5] = b'\n';
    let save = |name, bytes: &[u8]| {
        let mut writer = StateWriter::new(MachineShape::new());
        writer.raw_chunk("mem bank", "test", 1, bytes).unwrap();
        std::fs::write(files.0.join(name), writer.to_vec().unwrap()).unwrap();
    };
    save("a", &payload);
    let out = files.run(&["snapshot", "extract", "a", "mem bank"]);
    assert!(out.status.success());
    assert_eq!(out.stdout, payload);
    let out = files.run(&["snapshot", "extract", "a", "missing"]);
    assert_eq!(out.status.code(), Some(2));
    assert!(out.stdout.is_empty());
    for i in [0, 4095, 4096, 10045, 12288] {
        payload[i] ^= 1;
        save("b", &payload);
        let out = files.run(&["snapshot", "diff", "a", "b"]);
        assert_eq!(out.status.code(), Some(1));
        assert!(
            String::from_utf8(out.stdout)
                .unwrap()
                .trim_end()
                .ends_with(&format!("at {i:#x}"))
        );
        payload[i] ^= 1;
    }
}

#[cfg(feature = "machine-apple1")]
#[test]
fn offline_hash_matches_run_summary_and_hashing_is_optional() {
    let files = Files::new("hash");
    let mut args = vec![
        "run",
        "apple1",
        "--headless",
        "--for",
        "1ms",
        "--save-state",
        "first",
    ];
    let run = files.run(&args);
    assert!(run.status.success());
    // Sharing the captured chunks with the file writer must give the
    // same summary as a run hashing the guest directly.
    let direct = files.run(&args[..args.len() - 2]);
    assert!(direct.status.success());
    assert_eq!(direct.stdout, run.stdout);
    let hashed = files.run(&["snapshot", "hash", "first"]);
    assert!(hashed.status.success());
    let hash = String::from_utf8(hashed.stdout).unwrap();
    assert!(
        String::from_utf8(run.stdout)
            .unwrap()
            .contains(&format!("state hash {hash}"))
    );
    args.pop();
    args.extend(["second", "--no-state-hash"]);
    let run = files.run(&args);
    assert!(run.status.success());
    let summary = String::from_utf8(run.stdout).unwrap();
    assert!(!summary.contains("state hash") && summary.contains("ran to"));
    assert!(
        files
            .run(&["snapshot", "diff", "first", "second"])
            .status
            .success()
    );
}

#[cfg(feature = "machine-apple1")]
#[test]
fn a_picosecond_and_the_corresponding_raw_deadline_reach_the_same_state() {
    let files = Files::new("clock");
    for (flag, value, file) in [
        ("--for", "1ps", "ps"),
        ("--until", "@18446744", "ticks"),
        ("--until", "@0", "initial"),
    ] {
        let out = files.run(&[
            "run",
            "apple1",
            "--headless",
            flag,
            value,
            "--save-state",
            file,
        ]);
        assert!(out.status.success(), "{out:?}");
    }
    let read = |file: &str| std::fs::read(files.0.join(file)).unwrap();
    assert_eq!(read("ps"), read("ticks"));
    assert_ne!(read("ps"), read("initial"));
}

/// The browser writes a little-endian version, the UTF-8 byte length
/// and the key ahead of the unmodified native file.
fn web_file(key: &[u8], raw: &[u8]) -> Vec<u8> {
    let mut file = b"RSEMUWEB".to_vec();
    file.extend_from_slice(&1u32.to_le_bytes());
    file.extend_from_slice(&(key.len() as u32).to_le_bytes());
    file.extend_from_slice(key);
    file.extend_from_slice(raw);
    file
}

#[test]
fn inspect_browser_downloads_without_discarding_the_media_identity() {
    let files = Files::new("browser");
    let mut state = StateWriter::new(MachineShape::new());
    state.raw_chunk("bus", "sample", 2, &[1, 0, 255]).unwrap();
    let bytes = state.to_vec().unwrap();
    let key = "unit\n試験";
    for (name, data) in [
        ("raw", bytes.clone()),
        ("first", web_file(key.as_bytes(), &bytes)),
        ("other", web_file(b"other", &bytes)),
    ] {
        std::fs::write(files.0.join(name), data).unwrap();
        let out = files.run(&["snapshot", "raw", name]);
        assert!(out.status.success());
        assert_eq!(out.stdout, bytes);
        let out = files.run(&["snapshot", "extract", name, "bus"]);
        assert!(out.status.success());
        assert_eq!(out.stdout, [1, 0, 255]);
    }
    let out = files.run(&["snapshot", "info", "first"]);
    assert!(out.status.success());
    let info = String::from_utf8(out.stdout).unwrap();
    assert!(
        info.contains(r#"browser save v1, media key "unit\n試験""#),
        "{info}"
    );
    assert!(info.contains(r#""bus"  "sample" v2"#), "{info}");
    let hash = |name| {
        let out = files.run(&["snapshot", "hash", name]);
        assert!(out.status.success());
        out.stdout
    };
    assert_eq!(hash("first"), hash("raw"));
    assert_eq!(hash("other"), hash("first"));
    assert!(
        files
            .run(&["snapshot", "diff", "first", "first"])
            .status
            .success()
    );
    for (a, b) in [("first", "other"), ("first", "raw"), ("raw", "first")] {
        let out = files.run(&["snapshot", "diff", a, b]);
        assert_eq!(out.status.code(), Some(1));
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("browser media key"), "{text}");
        assert!(text.contains("identical native payloads"), "{text}");
    }
}

#[test]
fn browser_raw_export_validates_both_layers_before_writing() {
    let files = Files::new("bad-browser");
    let raw = StateWriter::new(MachineShape::new()).to_vec().unwrap();
    let good = web_file(b"identity", &raw);
    let mut bad_version = good.clone();
    bad_version[8] = 2;
    let mut too_long = good.clone();
    too_long[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    for invalid in [
        &good[..8],
        &good[..13],
        &good[..19],
        &good[..good.len() - 1],
        &bad_version,
        &too_long,
        &web_file(&[], &raw),
        &web_file(&[255], &raw),
        &web_file(b"identity", &good),
    ] {
        std::fs::write(files.0.join("bad"), invalid).unwrap();
        for op in ["info", "raw", "hash"] {
            let out = files.run(&["snapshot", op, "bad"]);
            assert_eq!(out.status.code(), Some(2));
            assert!(out.stdout.is_empty());
            assert!(!out.stderr.is_empty());
        }
    }
}

#[test]
fn page_ranges_skip_clean_blocks_and_include_an_added_tail() {
    let files = Files::new("ranges");
    let mut bytes = vec![0; 4 * 4096];
    let write = |name: &str, payload: &[u8]| {
        let mut state = StateWriter::new(MachineShape::new());
        state.raw_chunk("x", "unknown", 1, payload).unwrap();
        std::fs::write(files.0.join(name), state.to_vec().unwrap()).unwrap();
    };
    write("short", &bytes);
    bytes[4095] = 10;
    bytes[4096] = 255;
    bytes.extend_from_slice(&[0; 17]);
    write("long", &bytes);
    for (a, b) in [("long", "short"), ("short", "long")] {
        let out = files.run(&["snapshot", "diff", a, b, "--pages"]);
        assert_eq!(out.status.code(), Some(1));
        let text = String::from_utf8(out.stdout).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{text}");
        assert!(lines[0].ends_with("at 0xfff"));
        assert_eq!(lines[1], "  payload pages 0x0..0x2000");
        assert_eq!(lines[2], "  payload pages 0x4000..0x4011");
    }
    let extract = |flags: &[&str]| {
        let mut args = vec!["snapshot", "extract", "long", "x"];
        args.extend(flags);
        files.run(&args)
    };
    for (args, expected) in [
        (
            &["--length", "2", "--offset", "0xfff"][..],
            &bytes[4095..4097],
        ),
        (&["--offset", "16K"], &bytes[16384..]),
        (&["--length", "1K"], &bytes[..1024]),
        (
            &["--offset", "0x4011", "--length", "0"],
            &bytes[bytes.len()..],
        ),
    ] {
        let out = extract(args);
        assert!(out.status.success(), "{args:?}");
        assert_eq!(out.stdout, expected);
    }
    for flags in [
        &["--offset", "0x4012"][..],
        &["--length", "-1"],
        &["--offset", "1", "--length", "18446744073709551615"],
        &["--length", "17", "--length", "17"],
        &["--offset"],
        &["--pages"],
        &["--offset", "4K", "--length", "16K"],
    ] {
        let out = extract(flags);
        assert_eq!(out.status.code(), Some(2), "{flags:?}");
        assert!(out.stdout.is_empty());
    }
    for args in [
        &["snapshot", "diff", "short", "long", "--other"][..],
        &["snapshot", "hash", "short", "--pages"],
    ] {
        assert_eq!(files.run(args).status.code(), Some(2));
    }
    let help = files.run(&["snapshot", "--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8(help.stdout).unwrap().contains("--length"));
}

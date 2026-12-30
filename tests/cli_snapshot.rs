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

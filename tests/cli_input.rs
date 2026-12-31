//! Offline input commands must work with no board families in the build.
#![cfg(feature = "cli")]

use rsemu_core::clock::GlobalTime;
use rsemu_core::record::{Channel, InputEvent, InputLog};
use rsemu_core::state::MachineShape;
use std::path::PathBuf;
use std::process::Command;

struct Session(PathBuf);

impl Session {
    fn new(test: &str, log: &InputLog) -> Self {
        let session =
            Self(std::env::temp_dir().join(format!("rsemu-input-{}-{test}", std::process::id())));
        std::fs::create_dir(&session.0).unwrap();
        session.put("first log", &log.encode().unwrap());
        session
    }

    fn put(&self, file: &str, bytes: &[u8]) {
        std::fs::write(self.0.join(file), bytes).unwrap();
    }

    fn run(&self, args: &[&str], status: i32) -> Vec<u8> {
        let out = Command::new(env!("CARGO_BIN_EXE_rsemu"))
            .current_dir(&self.0)
            .arg("input")
            .args(args)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{args:?} {out:?}");
        if status == 2 {
            assert!(out.stdout.is_empty(), "{args:?}: partial output");
            assert!(!out.stderr.is_empty());
        }
        out.stdout
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sample() -> InputLog {
    let mut shape = MachineShape::new();
    shape.add_device("board", "unknown").unwrap();
    let mut log = InputLog::for_shape(shape);
    let start = GlobalTime::from_nanos(1_000);
    for (at, kind, name, payload) in [
        (start, "pad", "1", b"secret".as_slice()),
        (start, "chardev", "a:b", &[0, 255]),
        (GlobalTime::from_raw(start.raw() + 1), "pad", "1", &[]),
        (GlobalTime::MAX, "pad", "1", &[9]),
    ] {
        log.push(InputEvent {
            at,
            channel: Channel::from_parts(kind, name),
            payload: payload.to_vec(),
        })
        .unwrap();
    }
    log
}

#[test]
fn inspection_preserves_indices_and_only_extract_reveals_the_bytes() {
    let log = sample();
    let session = Session::new("inspect", &log);
    let info = String::from_utf8(session.run(&["info", "first log"], 0)).unwrap();
    assert!(info.contains("4 events, 9 payload bytes"), "{info}");
    assert!(info.contains("2 channels"), "{info}");
    assert!(info.find("chardev").unwrap() < info.find("pad").unwrap());
    let list = String::from_utf8(session.run(
        &[
            "list",
            "first log",
            "--channel",
            "chardev:a:b",
            "--limit",
            "1",
        ],
        0,
    ))
    .unwrap();
    assert!(
        list.starts_with("#1 @") && list.contains("1000 ns"),
        "{list}"
    );
    let all = String::from_utf8(session.run(&["list", "first log"], 0)).unwrap();
    assert_eq!(all.lines().count(), 4);
    assert!(!info.contains("secret") && !all.contains("secret"));
    assert_eq!(session.run(&["extract", "first log", "1"], 0), [0, 255]);
    assert!(session.run(&["extract", "first log", "2"], 0).is_empty());
    session.run(&["extract", "first log", "4"], 2);
}

#[test]
fn a_slice_keeps_the_shape_and_the_exact_half_open_interval() {
    let log = sample();
    let session = Session::new("slice", &log);
    let end = format!("@{}", log.events()[2].at.raw());
    let bytes = session.run(&["slice", "first log", "--from", "1us", "--until", &end], 0);
    let pair = InputLog::decode(&bytes).unwrap();
    assert_eq!(pair.shape(), log.shape());
    assert_eq!(pair.events(), &log.events()[..2]);
    let tail = session.run(&["slice", "first log", "--from", &end], 0);
    assert_eq!(
        InputLog::decode(&tail).unwrap().events(),
        &log.events()[2..]
    );
    let empty = session.run(&["slice", "first log", "--limit", "0"], 0);
    assert!(InputLog::decode(&empty).unwrap().is_empty());
    assert_eq!(
        session.run(&["slice", "first log"], 0),
        log.encode().unwrap()
    );
}

#[test]
fn diff_distinguishes_shape_payload_and_missing_events() {
    let log = sample();
    let session = Session::new("compare", &log);
    session.run(&["diff", "first log", "first log"], 0);
    let compare = |other: &InputLog| {
        session.put("other", &other.encode().unwrap());
        String::from_utf8(session.run(&["diff", "first log", "other"], 1)).unwrap()
    };
    let mut other = log.clone();
    other.set_shape(MachineShape::new());
    assert!(compare(&other).contains("machine shape differs"));
    let mut short = InputLog::for_shape(log.shape().clone());
    short.push(log.events()[0].clone()).unwrap();
    let text = compare(&short);
    assert!(
        text.contains("event #1") && text.contains("end of recording"),
        "{text}"
    );
    let mut event = log.events()[1].clone();
    event.payload[1] = 1;
    short.push(event).unwrap();
    let text = compare(&short);
    assert!(text.contains("first payload difference at 0x1"), "{text}");
}

#[test]
fn filtered_or_short_output_cannot_hide_damage_later_in_the_file() {
    let mut log = sample();
    let session = Session::new("invalid", &log);
    log.set_shape(MachineShape::new());
    let mut bad = log.encode().unwrap();
    bad.push(0);
    session.put("bad", &bad);
    for args in [
        &["diff", "first log", "bad"][..],
        &["info", "bad"],
        &["list", "bad", "--limit", "1"],
        &["slice", "bad", "--channel", "none:none"],
        &["extract", "bad", "0"],
        &["list", "first log", "--from", "1s", "--until", "2ns"],
        &["list", "first log", "--from", "@-1"],
        &["list", "first log", "--limit", "1", "--limit", "2"],
        &["slice", "first log", "--channel", "pad"],
        &["list", "first log", "--limit"],
    ] {
        session.run(args, 2);
    }
}

#[test]
fn key_and_pointer_values_are_opt_in_and_specific_to_input_channels() {
    use rsemu_core::host::input::{InputEvent as DeviceEvent, Keysym};

    let mut log = InputLog::new();
    let key = DeviceEvent::Key {
        keysym: Keysym(0x61),
        down: true,
    }
    .encode()
    .to_vec();
    let pointer = DeviceEvent::Pointer {
        x: 102,
        y: 55,
        buttons: 3,
    }
    .encode()
    .to_vec();
    for (kind, payload) in [
        ("input", key.clone()),
        ("input", pointer),
        ("input", vec![7]),
        ("other", key),
    ] {
        log.push(InputEvent {
            at: GlobalTime::ZERO,
            channel: Channel::from_parts(kind, "mon"),
            payload,
        })
        .unwrap();
    }
    let session = Session::new("decode", &log);
    let plain = String::from_utf8(session.run(&["list", "first log"], 0)).unwrap();
    assert!(!plain.contains("key") && !plain.contains("pointer"));
    let text =
        String::from_utf8(session.run(&["list", "first log", "--decode", "--limit", "4"], 0))
            .unwrap();
    assert_eq!(text.matches("key 0x61 down").count(), 1);
    assert!(text.contains("pointer 102 55 3"));
    assert!(text.contains("unknown input event"));
    session.run(&["slice", "first log", "--decode"], 2);
}

#[test]
fn skip_counts_matches_and_a_slice_can_join_separate_ranges() {
    let log = sample();
    let session = Session::new("skip", &log);
    for verb in ["list", "slice"] {
        let bytes = session.run(
            &[
                verb,
                "first log",
                "--limit",
                "1",
                "--channel",
                "pad:1",
                "--skip",
                "1",
            ],
            0,
        );
        if verb == "list" {
            assert!(bytes.starts_with(b"#2 @"));
            assert_eq!(bytes.iter().filter(|&&b| b == b'\n').count(), 1);
        } else {
            let slice = InputLog::decode(&bytes).unwrap();
            assert_eq!(slice.shape(), log.shape());
            assert_eq!(slice.events(), &log.events()[2..3]);
        }
        session.run(&[verb, "first log", "--skip", "-1"], 2);
        session.run(&[verb, "first log", "--skip", "1", "--skip", "2"], 2);
    }
    let bytes = session.run(&["slice", "first log", "--channel", "pad:1"], 0);
    let mut kept = InputLog::for_shape(log.shape().clone());
    for i in [0, 2, 3] {
        kept.push(log.events()[i].clone()).unwrap();
    }
    assert_eq!(bytes, kept.encode().unwrap());
    let late = session.run(&["slice", "first log", "--skip", "100"], 0);
    assert!(InputLog::decode(&late).unwrap().is_empty());
}

#[test]
fn merge_is_stable_at_equal_times_and_preserves_duplicate_events() {
    let log = sample();
    let session = Session::new("merge", &log);
    let mut right = InputLog::for_shape(log.shape().clone());
    let mut first = log.events()[0].clone();
    first.at = GlobalTime::ZERO;
    right.push(first.clone()).unwrap();
    for i in [1, 3] {
        right.push(log.events()[i].clone()).unwrap();
    }
    session.put("other", &right.encode().unwrap());
    let mut expected = InputLog::for_shape(log.shape().clone());
    expected.push(first).unwrap();
    for i in [0, 1, 1, 2, 3, 3] {
        expected.push(log.events()[i].clone()).unwrap();
    }
    assert_eq!(
        session.run(&["merge", "first log", "other"], 0),
        expected.encode().unwrap()
    );
    let reversed = session.run(&["merge", "other", "first log"], 0);
    assert_eq!(
        InputLog::decode(&reversed).unwrap().events()[1],
        log.events()[1]
    );
}

#[test]
fn merging_complementary_slices_reproduces_the_exact_file() {
    let log = sample();
    let session = Session::new("join", &log);
    for split in 0..=log.len() {
        let n = split.to_string();
        session.put("a", &session.run(&["slice", "first log", "--limit", &n], 0));
        session.put("b", &session.run(&["slice", "first log", "--skip", &n], 0));
        assert_eq!(session.run(&["merge", "a", "b"], 0), log.encode().unwrap());
    }
    let empty = InputLog::for_shape(log.shape().clone()).encode().unwrap();
    session.put("empty", &empty);
    assert_eq!(session.run(&["merge", "empty", "empty"], 0), empty);
}

#[test]
fn merge_rejects_foreign_shapes_and_a_bad_tail_on_either_side_before_output() {
    let log = sample();
    let session = Session::new("refused-merge", &log);
    let mut broken = log.encode().unwrap();
    broken.pop();
    session.put("bad", &broken);
    session.put(
        "foreign",
        &InputLog::for_shape(MachineShape::new()).encode().unwrap(),
    );
    for file in ["bad", "foreign", "missing"] {
        session.run(&["merge", "first log", file], 2);
        session.run(&["merge", file, "first log"], 2);
    }
}

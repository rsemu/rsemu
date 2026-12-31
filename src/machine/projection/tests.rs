use super::*;
use crate::machine::catalog;

#[test]
fn all_shipped_board_and_template_sources_round_trip() {
    for (name, text) in catalog::machines()
        .iter()
        .map(|m| (m.name, m.source))
        .chain(catalog::templates())
    {
        let json = to_json(name, text).unwrap();
        let source = from_json(name, &json).unwrap();
        assert_eq!(source, text, "{name}");
    }
}

#[test]
fn editing_one_field_retains_comments_literals_and_layout() {
    let text = "# 🕰\r\nmachine \"demo\" {\tspace bus { width = 16, } # hi\r\n}\r\n";
    let json = to_json("board", text).unwrap();
    assert!(json.contains(r#"{"value": "16"}"#));
    let edit = json.replace(r#"{"value": "16"}"#, r#"{"value": "32"}"#);
    assert_eq!(from_json("board", &edit).unwrap(), text.replace("16", "32"));
    let escaped = json.replace('🕰', "\\ud83d\\udd70");
    assert_eq!(from_json("board", &escaped).unwrap(), text);
    for invalid in [
        json.replace("\"value\"", "\"class\""),
        json.replace("\"space\"", "\"object\""),
        json.replace("\"16\"", "\"16, other = 0\""),
        json.replace("machine.v1", "machine.v2"),
        json.replace("\"16\"", "16"),
    ] {
        assert!(from_json("invalid", &invalid).is_err(), "{invalid}");
    }
}

#[test]
fn strict_json_including_escape_pairs_and_the_end_of_input() {
    assert!(to_json("x", "# a\nbad").is_err());
    for source in ["", "  ", "# quotes \" slash / \\ tab\t back \u{8}\u{c}"] {
        let json = to_json("x", source).unwrap();
        assert_eq!(from_json("x", &json).unwrap(), source);
    }
    let valid = r##"{"rsemu.machine.v1":["# \u00e9 \uD834\uDD1E \/ \b\f\t\r\n"]}"##;
    assert_eq!(from_json("x", valid).unwrap(), "# é 𝄞 / \u{8}\u{c}\t\r\n");
    for n in 0..valid.len() {
        assert!(from_json("x", &valid[..n]).is_err(), "truncated at {n}");
    }
    for invalid in [
        r##"{"rsemu.machine.v1":["# \uD800"]}"##,
        r##"{"rsemu.machine.v1":["# \uDC00"]}"##,
        r##"{"rsemu.machine.v1":["# \uD800\u0041"]}"##,
        r##"{"rsemu.machine.v1":["# \u005X"]}"##,
        r##"{"rsemu.machine.v1":["# \q"]}"##,
        r##"{"rsemu.machine.v1":["# \🦀"]}"##,
        r##"{"rsemu.machine.v1":["",]}"##,
        r##"{"rsemu.machine.v1":[],"rsemu.machine.v1":[]}"##,
        r##"{"rsemu.machine.v1":[]}x"##,
        r##"{"rsemu.machine.v1":["machine \"unstructured\" {}"]}"##,
        "{\"rsemu.machine.v1\":[\"#\n\"]}",
        "[]",
    ] {
        assert!(from_json("x", invalid).is_err(), "{invalid}");
    }
    let nested = r#"{"branch":["#.repeat(1000);
    assert!(
        from_json("x", &nested)
            .unwrap_err()
            .contains("too many nested")
    );
}

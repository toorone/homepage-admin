use homepage_admin::yaml::{emit, needs_quotes, parse, Mapping, Value};
use proptest::prelude::*;

#[test]
fn quotes_ambiguous_scalars() {
    for s in [
        "",
        "yes",
        "No",
        "ON",
        "off",
        "y",
        "N",
        "true",
        "False",
        "null",
        "~",
        "08",
        "1.10",
        "0x1F",
        "0o17",
        "1e3",
        "+5",
        ".inf",
        "-.Inf",
        ".NaN",
        "12:30",
        "2026-12-16",
        " lead",
        "trail ",
        "a: b",
        "a #b",
        "x:",
        "{{HOMEPAGE_VAR_KEY}}",
        "-x",
        "?x",
        ":x",
        ",x",
        "[x]",
        "]x",
        "}x",
        "*ref",
        "&a",
        "!tag",
        "@x",
        "`x",
        "%x",
        "|x",
        ">x",
        "'x",
        "\"x",
        "#x",
        "a\nb",
        "tab\there",
        "a\u{85}b",
        "a\u{2028}b",
        "a\u{2029}b",
        "a\u{FEFF}b",
        "\u{FFFE}",
        "a\u{FFFF}",
        "\u{7f}",
        "\u{9f}",
        "a\u{0}b",
    ] {
        assert!(needs_quotes(s), "should quote {s:?}");
    }
    for s in [
        "Sonarr",
        "http://sonarr.local:8989",
        "mdi-home",
        "sonarr.png",
        "Plex Movies",
        "Jellyfin 🎬",
        "a-b",
        "v2",
        "Plex - Movies",
    ] {
        assert!(!needs_quotes(s), "should not quote {s:?}");
    }
}

#[test]
fn special_line_breaks_are_escaped() {
    let v = Value::String("a\u{85}b\u{2028}c\u{2029}d\u{FEFF}e".into());
    let out = emit(&v);
    assert!(
        out.contains("\\u0085")
            && out.contains("\\u2028")
            && out.contains("\\u2029")
            && out.contains("\\uFEFF"),
        "{out}"
    );
    assert_eq!(parse(&out).unwrap(), v);
}

#[test]
fn merge_keys_are_expanded() {
    let v = parse("base: &b {a: 1, b: 2}\nx:\n  <<: *b\n  b: 3\n").unwrap();
    assert_eq!(v["x"]["a"].as_i64(), Some(1));
    assert_eq!(v["x"]["b"].as_i64(), Some(3));
    assert!(v["x"].get("<<").is_none());
}

#[test]
fn placeholders_stay_literal_and_quoted() {
    let v = parse("key: \"{{HOMEPAGE_VAR_SONARR_KEY}}\"\n").unwrap();
    let out = emit(&v);
    assert!(out.contains("\"{{HOMEPAGE_VAR_SONARR_KEY}}\""), "{out}");
    assert_eq!(parse(&out).unwrap(), v);
}

#[test]
fn empty_input_is_null_and_null_emits_empty() {
    assert_eq!(parse("  \n").unwrap(), Value::Null);
    assert_eq!(emit(&Value::Null), "");
}

#[test]
fn skeleton_fixtures_round_trip() {
    for entry in std::fs::read_dir("tests/fixtures/v2.10.0").unwrap() {
        let path = entry.unwrap().path();
        let v = parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(parse(&emit(&v)).unwrap(), v, "{}", path.display());
    }
}

#[test]
fn multiline_and_empty_collections_round_trip() {
    let mut m = Mapping::new();
    m.insert("css".into(), "a {\n  b: c;\n}\n".into());
    m.insert("nonl".into(), "one\ntwo".into());
    m.insert("seq".into(), Value::Sequence(vec![]));
    m.insert("map".into(), Value::Mapping(Mapping::new()));
    let v = Value::Mapping(m);
    assert_eq!(parse(&emit(&v)).unwrap(), v);
}

fn rt(s: &str) {
    let v = Value::String(s.to_string());
    let mut m = Mapping::new();
    m.insert("k".into(), v.clone());
    m.insert("s".into(), Value::Sequence(vec![v.clone()]));
    let mv = Value::Mapping(m);
    let out = emit(&mv);
    assert_eq!(parse(&out).unwrap(), mv, "{s:?} -> {out:?}");
}

#[test]
fn every_char_round_trips() {
    for c in (0..=0xFFFFu32)
        .chain((0x10000..=0x10FFFFu32).step_by(97))
        .chain([0x1FFFE, 0x10FFFF])
        .filter_map(char::from_u32)
    {
        rt(&format!("a{c}b"));
        rt(&format!("a\n{c}\nb"));
    }
}

#[test]
fn literal_blocks_and_escapes() {
    for s in [
        "a\nb",
        "a\nb\n",
        "a\nb\n\n",
        "a\nb\n\n\n",
        " lead\nb",
        "\nlead",
        "a\n   \nb",
        "a\n\n\nb",
        "x\ty\nz",
        "a\r\nb",
        "a\u{0}b\nc",
        "tab\t",
        "cr\r",
        "nul\u{0}",
        " \n",
        "\n",
        "\n\n",
        "a\n ",
        "\u{FFFE}\na",
        "a\nb\u{FFFF}",
        "  two\n  spaces\n",
    ] {
        rt(s);
    }
    let out = emit(&Value::Mapping({
        let mut m = Mapping::new();
        m.insert("a".into(), "x\ny".into());
        m.insert("b".into(), "x\ny\n".into());
        m.insert("c".into(), "x\ny\n\n".into());
        m.insert("d".into(), " x\ny".into());
        m
    }));
    assert!(
        out.contains("a: |-\n")
            && out.contains("b: |\n")
            && out.contains("c: |+\n")
            && out.contains("d: |2-\n"),
        "{out}"
    );
    let esc = emit(&Value::String("\u{0}\t\r\u{FFFE}\u{FFFF}".into()));
    assert_eq!(esc.trim_end(), "\"\\u0000\\t\\r\\uFFFE\\uFFFF\"");
}

#[test]
fn root_multiline_strings_round_trip() {
    for s in ["\na", "a\nb", "a\n", "---\nx", "...\n", "  lead\nx"] {
        let v = Value::String(s.into());
        assert_eq!(parse(&emit(&v)).unwrap(), v, "{s:?}");
    }
}

fn arb_value() -> impl Strategy<Value = Value> {
    let tricky = prop::sample::select(vec![
        "yes", "08", "12:30", "{{X}}", "a: b", " x", "#", "", "🎬", "-",
    ]);
    let string = prop_oneof![
        any::<String>(),
        tricky.prop_map(String::from),
        "[ \\n\\t\\r\\x00-\\x1f\\x7f-\\x9f\\u{FFFE}\\u{FFFF}\\u{2028}\\u{FEFF}a-c]{0,8}",
    ];
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| Value::Number(n.into())),
        (-1e9f64..1e9).prop_map(|f| Value::Number(f.into())),
        string.clone().prop_map(Value::String),
    ];
    leaf.prop_recursive(3, 32, 4, move |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Sequence),
            prop::collection::vec((string.clone(), inner), 0..4).prop_map(|kv| {
                let mut m = Mapping::new();
                for (k, v) in kv {
                    m.insert(Value::String(k), v);
                }
                Value::Mapping(m)
            }),
        ]
    })
}

proptest! {
    #[test]
    fn emit_then_parse_is_identity(v in arb_value()) {
        prop_assume!(v != Value::Null);
        prop_assert_eq!(parse(&emit(&v)).unwrap(), v);
    }
}

fn floats_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => match (x.as_f64(), y.as_f64()) {
            (Some(p), Some(q)) if p.is_nan() && q.is_nan() => true,
            (Some(p), Some(q)) => p.to_bits() == q.to_bits(),
            _ => x == y,
        },
        (Value::Sequence(x), Value::Sequence(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| floats_equal(p, q))
        }
        (Value::Mapping(x), Value::Mapping(y)) => {
            x.len() == y.len()
                && x.iter()
                    .zip(y.iter())
                    .all(|((k1, v1), (k2, v2))| k1 == k2 && floats_equal(v1, v2))
        }
        _ => a == b,
    }
}

#[test]
fn floats_round_trip() {
    let fs = [
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        1e20,
        1.0,
        -0.0,
        f64::MAX,
    ];
    let list = Value::Sequence(fs.iter().map(|f| Value::Number((*f).into())).collect());
    let mut m = Mapping::new();
    for (i, f) in fs.iter().enumerate() {
        m.insert(Value::String(format!("k{i}")), Value::Number((*f).into()));
    }
    m.insert(Value::String("list".into()), list.clone());
    for v in [list, Value::Mapping(m)] {
        let out = emit(&v);
        let back = parse(&out).unwrap();
        assert!(floats_equal(&back, &v), "{out}\n{back:?}\n{v:?}");
    }
}

#[test]
fn emit_text_golden() {
    let src = "base: &a\n  host: example.com\n  port: 80\nsvc:\n  <<: *a\n  key: \"{{HOMEPAGE_VAR_X}}\"\n";
    let v = parse(src).unwrap();
    assert_eq!(
        emit(&v),
        "base:\n  host: example.com\n  port: 80\nsvc:\n  key: \"{{HOMEPAGE_VAR_X}}\"\n  host: example.com\n  port: 80\n"
    );
}

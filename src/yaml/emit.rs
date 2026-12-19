//! Our own YAML writer, so quoting and layout are fully under our control.

use super::quote::{is_special_break, needs_quotes};
use super::{Mapping, Value};

/// Serialize to block-style YAML. Root `Null` gives `""`; anything else ends with `\n`.
/// Tags are not preserved (Homepage configs do not use them).
pub fn emit(v: &Value) -> String {
    if matches!(v, Value::Null) {
        return String::new();
    }
    let mut out = String::new();
    if is_block(v) {
        block(v, 0, &mut out);
    } else if let Value::String(s) = untag(v) {
        // A root literal block would sit at indent 0 and not parse back.
        out.push_str(&if needs_quotes(s) {
            double_quoted(s)
        } else {
            s.clone()
        });
        out.push('\n');
    } else {
        out.push_str(&scalar(v, 0, false));
        out.push('\n');
    }
    out
}

fn untag(v: &Value) -> &Value {
    match v {
        Value::Tagged(t) => untag(&t.value),
        _ => v,
    }
}

/// Non-empty collections are written as indented blocks.
fn is_block(v: &Value) -> bool {
    match untag(v) {
        Value::Sequence(s) => !s.is_empty(),
        Value::Mapping(m) => !m.is_empty(),
        _ => false,
    }
}

fn pad(n: usize) -> String {
    " ".repeat(n)
}

fn block(v: &Value, indent: usize, out: &mut String) {
    match untag(v) {
        Value::Mapping(m) => map_block(m, indent, out),
        Value::Sequence(items) => {
            for item in items {
                out.push_str(&pad(indent));
                out.push_str("- ");
                if is_block(item) {
                    // Render at the item's content indent, then drop the first line's padding
                    // so the first key/dash sits on the "- " line.
                    let mut inner = String::new();
                    block(item, indent + 2, &mut inner);
                    out.push_str(&inner[indent + 2..]);
                } else {
                    out.push_str(&scalar(item, indent + 2, false));
                    out.push('\n');
                }
            }
        }
        _ => unreachable!("block() is only called on non-empty collections"),
    }
}

fn map_block(m: &Mapping, indent: usize, out: &mut String) {
    for (k, v) in m {
        out.push_str(&pad(indent));
        out.push_str(&key(k));
        out.push(':');
        if is_block(v) {
            out.push('\n');
            block(v, indent + 2, out);
        } else {
            out.push(' ');
            out.push_str(&scalar(v, indent + 2, false));
            out.push('\n');
        }
    }
}

fn key(k: &Value) -> String {
    match untag(k) {
        Value::String(_) | Value::Null | Value::Bool(_) | Value::Number(_) => scalar(k, 0, true),
        other => format!("? {}", flow(other)),
    }
}

/// Single-line flow rendering, used only for (very rare) collection-valued keys.
fn flow(v: &Value) -> String {
    match untag(v) {
        Value::Sequence(s) => format!("[{}]", s.iter().map(flow).collect::<Vec<_>>().join(", ")),
        Value::Mapping(m) => format!(
            "{{{}}}",
            m.iter()
                .map(|(k, v)| format!("{}: {}", flow(k), flow(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        other => scalar(other, 0, true),
    }
}

/// Render a scalar or empty collection. `content_indent` is where literal-block lines go.
fn scalar(v: &Value, content_indent: usize, is_key: bool) -> String {
    match untag(v) {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => number(n),
        Value::String(s) => string(s, content_indent, is_key),
        Value::Sequence(_) => "[]".into(),
        Value::Mapping(_) => "{}".into(),
        Value::Tagged(_) => unreachable!("untag strips tags"),
    }
}

fn number(n: &super::Number) -> String {
    if n.is_nan() {
        return ".nan".into();
    }
    if n.is_infinite() {
        return if n.as_f64().is_some_and(|f| f < 0.0) {
            "-.inf"
        } else {
            ".inf"
        }
        .into();
    }
    let s = n.to_string();
    if n.is_f64() && !s.contains(['.', 'e', 'E']) {
        format!("{s}.0")
    } else {
        s
    }
}

fn string(s: &str, content_indent: usize, is_key: bool) -> String {
    if !needs_quotes(s) {
        return s.to_string();
    }
    if !is_key && can_literal(s) {
        return literal(s, content_indent);
    }
    double_quoted(s)
}

fn can_literal(s: &str) -> bool {
    s.contains('\n')
        && s.chars()
            .all(|c| c == '\n' || !(c.is_control() || is_special_break(c)))
        && s.lines().any(|l| !l.trim().is_empty())
}

fn literal(s: &str, indent: usize) -> String {
    let body = s.trim_end_matches('\n');
    let trailing = s.len() - body.len();
    let chomp = match trailing {
        0 => "-",
        1 => "",
        _ => "+",
    };
    let first = body.lines().next().unwrap_or("");
    let indicator = if first.is_empty() || first.starts_with(' ') {
        "2"
    } else {
        ""
    };
    let mut out = format!("|{indicator}{chomp}");
    for line in body.split('\n') {
        out.push('\n');
        if !line.is_empty() {
            out.push_str(&pad(indent));
            out.push_str(line);
        }
    }
    for _ in 1..trailing {
        out.push('\n');
    }
    out
}

fn double_quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() || is_special_break(c) => {
                out.push_str(&format!("\\u{:04X}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

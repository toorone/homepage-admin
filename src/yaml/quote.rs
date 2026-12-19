//! Decides whether a string must be quoted to survive a YAML 1.1/1.2 round trip.

use regex::Regex;
use std::sync::LazyLock;

static NUMERIC: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"^[-+]?(\d[\d_]*)?(\.\d*)?([eE][-+]?\d+)?$",
        r"^[-+]?0x[0-9a-fA-F_]+$",
        r"^[-+]?0o?[0-7_]+$",
        r"^[-+]?0b[01_]+$",
        r"^[-+]?\.(inf|Inf|INF)$",
        r"^\.(nan|NaN|NAN)$",
        r"^[-+]?\d+(:[0-5]?\d)+(\.\d*)?$",
        r"^\d{4}-\d\d?-\d\d?",
    ]
    .iter()
    .map(|p| Regex::new(p).expect("static regex"))
    .collect()
});

const KEYWORDS: [&str; 10] = [
    "y", "n", "yes", "no", "on", "off", "true", "false", "null", "~",
];

/// Characters that YAML 1.1 parsers treat as line breaks or a BOM, plus the
/// noncharacters U+FFFE/U+FFFF that libyaml rejects as non-printable.
pub fn is_special_break(c: char) -> bool {
    matches!(
        c,
        '\u{85}' | '\u{2028}' | '\u{2029}' | '\u{FEFF}' | '\u{FFFE}' | '\u{FFFF}'
    )
}

pub fn needs_quotes(s: &str) -> bool {
    let (Some(first), Some(last)) = (s.chars().next(), s.chars().last()) else {
        return true;
    };
    if first.is_whitespace() || last.is_whitespace() {
        return true;
    }
    if "-?:,[]{}#&*!|>'\"%@`".contains(first) {
        return true;
    }
    if s.contains(": ") || s.contains(" #") || s.ends_with(':') {
        return true;
    }
    if s.chars().any(|c| c.is_control() || is_special_break(c)) {
        return true;
    }
    let lower = s.to_ascii_lowercase();
    if KEYWORDS.contains(&lower.as_str()) || s == "<<" || s == "=" || s == "..." {
        return true;
    }
    // Only strings with at least one digit can be decimal/float; "." or "e" are plain strings.
    NUMERIC
        .iter()
        .enumerate()
        .any(|(i, re)| (i != 0 || s.chars().any(|c| c.is_ascii_digit())) && re.is_match(s))
}

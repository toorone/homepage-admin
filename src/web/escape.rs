//! HTML escaper that writes named entities (`&lt;`, `&amp;`, ...).

use askama::filters::Escaper;
use std::fmt::{self, Write};

#[derive(Clone, Copy)]
pub struct NamedHtml;

impl Escaper for NamedHtml {
    fn write_escaped_str<W: Write>(&self, mut dest: W, string: &str) -> fmt::Result {
        let mut start = 0;
        for (i, c) in string.char_indices() {
            let rep = match c {
                '<' => "&lt;",
                '>' => "&gt;",
                '&' => "&amp;",
                '"' => "&quot;",
                '\'' => "&#39;",
                _ => continue,
            };
            dest.write_str(&string[start..i])?;
            dest.write_str(rep)?;
            start = i + c.len_utf8();
        }
        dest.write_str(&string[start..])
    }
}

//! A browser's view of a rendered form: what it would submit, untouched.

use regex::Regex;

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

fn attrs(tag: &str) -> Vec<(String, Option<String>)> {
    let re = Regex::new(r#"\s([a-zA-Z][\w-]*)(?:="([^"]*)")?"#).unwrap();
    re.captures_iter(tag)
        .map(|c| (c[1].to_string(), c.get(2).map(|m| unescape(m.as_str()))))
        .collect()
}

fn attr(a: &[(String, Option<String>)], k: &str) -> Option<String> {
    a.iter()
        .find(|(n, _)| n == k)
        .map(|(_, v)| v.clone().unwrap_or_default())
}

/// The fields a browser submits for the (single) form in `html`, untouched:
/// inputs (newlines stripped from text values, password and unchecked boxes
/// as a browser would), textareas (one leading newline dropped, line breaks
/// sent as CRLF) and the selected option of each select. `<template>`
/// content is not part of the form.
pub fn browser_form(html: &str) -> Vec<(String, String)> {
    let html = Regex::new(r"(?s)<template\b.*?</template>")
        .unwrap()
        .replace_all(html, "");
    let re = Regex::new(
        r"(?s)<input\b[^>]*>|<textarea\b([^>]*)>(.*?)</textarea>|<select\b([^>]*)>(.*?)</select>",
    )
    .unwrap();
    let opt = Regex::new(r"(?s)<option\b([^>]*)>").unwrap();
    let mut out = Vec::new();
    for c in re.captures_iter(&html) {
        let whole = &c[0];
        if whole.starts_with("<input") {
            let a = attrs(whole);
            let Some(name) = attr(&a, "name") else {
                continue;
            };
            let ty = attr(&a, "type").unwrap_or_else(|| "text".into());
            let given = attr(&a, "value");
            let value = given.clone().unwrap_or_default();
            match ty.as_str() {
                "checkbox" | "radio" => {
                    // Browsers send "on" only when the value attribute is missing.
                    if attr(&a, "checked").is_some() {
                        out.push((name, given.unwrap_or_else(|| "on".into())));
                    }
                }
                "password" => out.push((name, String::new())),
                _ => out.push((name, value.replace(['\r', '\n'], ""))),
            }
        } else if let Some(ta) = c.get(1) {
            let a = attrs(ta.as_str());
            let Some(name) = attr(&a, "name") else {
                continue;
            };
            let raw = unescape(&c[2]);
            let raw = raw.strip_prefix('\n').unwrap_or(&raw);
            out.push((name, raw.replace("\r\n", "\n").replace('\n', "\r\n")));
        } else {
            let a = attrs(&c[3]);
            let Some(name) = attr(&a, "name") else {
                continue;
            };
            let opts: Vec<_> = opt.captures_iter(&c[4]).map(|o| attrs(&o[1])).collect();
            let chosen = opts
                .iter()
                .find(|o| attr(o, "selected").is_some())
                .or(opts.first());
            if let Some(o) = chosen {
                out.push((name, attr(o, "value").unwrap_or_default()));
            }
        }
    }
    out
}

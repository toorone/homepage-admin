//! The Settings screen: one full-width form over `settings.yaml`.
//!
//! Known keys get typed controls, `quicklaunch` and `providers` get their own
//! editors (provider values are always masked), everything else lands in
//! "Other settings". `layout` is never rendered or written here.

use super::bookmarks::load_one;
use super::form::{
    apply_rows, apply_rows_masked, key, kv_rows_masked, kv_rows_of, render, render_kv, rows,
    set_choice, set_text, set_tri, set_uint, text, tri,
};
use super::{saved, AppError, AppState, PALETTES as COLORS};
use crate::kv;
use crate::store::{ConfigFile, Hash};
use crate::yaml::{Mapping, Value};
use askama::Template;
use axum::extract::State;
use axum::response::{Html, Response};
use axum_extra::extract::Form;

const TARGETS: [&str; 3] = ["_blank", "_self", "_top"];
const THEMES: [&str; 2] = ["dark", "light"];
const HEADER_STYLES: [&str; 4] = ["underlined", "boxed", "clean", "boxedWidgets"];
const STATUS_STYLES: [&str; 2] = ["dot", "basic"];
const ICON_STYLES: [&str; 2] = ["gradient", "theme"];
const BOOKMARK_STYLES: [&str; 1] = ["icons"];
/// Tailwind 4 backdrop-blur sizes (Homepage prefixes the value with `backdrop-blur-`).
const BLURS: [&str; 8] = ["none", "xs", "sm", "md", "lg", "xl", "2xl", "3xl"];

enum Kind {
    Text,
    Choice(&'static [&'static str]),
    Tri,
    Num,
}

struct Def {
    key: &'static str,
    label: &'static str,
    kind: Kind,
    wide: bool,
}

const fn d(key: &'static str, label: &'static str, kind: Kind) -> Def {
    Def {
        key,
        label,
        kind,
        wide: false,
    }
}

const fn wide(key: &'static str, label: &'static str, kind: Kind) -> Def {
    Def {
        key,
        label,
        kind,
        wide: true,
    }
}

const GENERAL: [Def; 8] = [
    wide("title", "Title", Kind::Text),
    wide("description", "Description", Kind::Text),
    wide("startUrl", "Start URL", Kind::Text),
    d("favicon", "Favicon", Kind::Text),
    d("language", "Language", Kind::Text),
    d("target", "Link target", Kind::Choice(&TARGETS)),
    d("instanceName", "Instance name", Kind::Text),
    wide("base", "Base URL", Kind::Text),
];
const APPEARANCE: [Def; 12] = [
    d("theme", "Theme", Kind::Choice(&THEMES)),
    d("color", "Colour", Kind::Choice(&COLORS)),
    d("headerStyle", "Header style", Kind::Choice(&HEADER_STYLES)),
    d("statusStyle", "Status style", Kind::Choice(&STATUS_STYLES)),
    d("iconStyle", "Icon style", Kind::Choice(&ICON_STYLES)),
    d(
        "bookmarksStyle",
        "Bookmarks style",
        Kind::Choice(&BOOKMARK_STYLES),
    ),
    d("cardBlur", "Card blur", Kind::Choice(&BLURS)),
    d("fullWidth", "Full width", Kind::Tri),
    d("fiveColumns", "Five columns", Kind::Tri),
    d("useEqualHeights", "Equal height cards", Kind::Tri),
    d("maxGroupColumns", "Max group columns", Kind::Num),
    d(
        "maxBookmarkGroupColumns",
        "Max bookmark group columns",
        Kind::Num,
    ),
];
const BEHAVIOUR: [Def; 7] = [
    d("hideErrors", "Hide errors", Kind::Tri),
    d("hideVersion", "Hide version", Kind::Tri),
    d("disableUpdateCheck", "Disable update check", Kind::Tri),
    d("disableIndexing", "Disable indexing", Kind::Tri),
    d("showStats", "Show container stats", Kind::Tri),
    d(
        "groupsInitiallyCollapsed",
        "Groups start collapsed",
        Kind::Tri,
    ),
    d("disableCollapse", "Disable collapse", Kind::Tri),
];

/// Background form fields (the keys inside `background`).
const BG_BLUR: Def = d("blur", "Blur", Kind::Choice(&BLURS));
const BG_NUMS: [(&str, &str, &str); 3] = [
    ("saturate", "bg_saturate", "Saturate"),
    ("brightness", "bg_brightness", "Brightness"),
    ("opacity", "bg_opacity", "Opacity"),
];

/// Top-level keys that have their own control (or are never edited here).
const OWN_KEYS: [&str; 4] = ["background", "quicklaunch", "providers", "layout"];

fn known_keys() -> Vec<&'static str> {
    let mut v: Vec<&'static str> = Vec::new();
    for def in GENERAL.iter().chain(&APPEARANCE).chain(&BEHAVIOUR) {
        v.push(def.key);
    }
    v.extend(OWN_KEYS);
    v
}

const STUB: &str =
    r#"<p class="hint">Kept as is. <a href="/files/settings.yaml">Edit it in Files.</a></p>"#;

// ---- view -------------------------------------------------------------------

struct Fld {
    name: String,
    label: &'static str,
    /// `text`, `textarea`, `keep`, `choice`, `seg`, `tri` or `num`.
    kind: &'static str,
    wide: bool,
    value: String,
    options: Vec<&'static str>,
    /// The (value, label) pairs of a `seg` field.
    pairs: Vec<(&'static str, &'static str)>,
    /// A stored value outside `options`, shown as an extra selected option.
    extra: String,
}

struct Sec {
    title: &'static str,
    hint: String,
    fields: Vec<Fld>,
    html: String,
    note_link: bool,
    /// The matching section of Homepage's settings docs.
    doc_url: String,
}

impl Sec {
    /// The section's id, for the index's jump links: `set-quick-launch`.
    fn anchor(&self) -> String {
        format!("set-{}", self.title.to_lowercase().replace(' ', "-"))
    }
}

#[derive(Template)]
#[template(path = "_settings_form.html")]
struct SettingsView {
    hash_settings: String,
    sections: Vec<Sec>,
}

fn fld(m: &Mapping, def: &Def) -> Fld {
    field(m, def.key, def.key, def.label, &def.kind, def.wide)
}

fn field(
    m: &Mapping,
    stored: &str,
    name: &str,
    label: &'static str,
    kind: &Kind,
    wide: bool,
) -> Fld {
    let mut f = Fld {
        name: name.to_string(),
        label,
        kind: "text",
        wide,
        value: String::new(),
        options: Vec::new(),
        pairs: Vec::new(),
        extra: String::new(),
    };
    match kind {
        Kind::Text => {
            let tf = super::form::text_field(m, stored, "", label, "");
            f.kind = tf.mode;
            f.value = tf.value;
        }
        Kind::Choice(opts) => {
            f.value = text(m, stored);
            if opts.len() <= 4 {
                // The segmented control shows an unknown stored value itself.
                f.kind = "seg";
                f.pairs = opts.iter().map(|o| (*o, *o)).collect();
            } else {
                f.kind = "choice";
                f.options = opts.to_vec();
                if !f.value.is_empty() && !opts.contains(&f.value.as_str()) {
                    f.extra = f.value.clone();
                }
            }
        }
        Kind::Tri => {
            f.kind = "tri";
            f.value = tri(m, stored);
        }
        Kind::Num => {
            f.kind = "num";
            f.value = text(m, stored);
        }
    }
    f
}

/// The anchor on Homepage's settings docs page for a Settings section.
fn doc_anchor(title: &str) -> &'static str {
    match title {
        "General" => "#title",
        "Appearance" => "#theme",
        "Background" => "#background-image",
        "Behaviour" => "#hide-widget-error-messages",
        "Quick launch" => "#quick-launch",
        "Providers" => "#providers",
        _ => "",
    }
}

fn section(title: &'static str, fields: Vec<Fld>) -> Sec {
    Sec {
        doc_url: super::docs::url(&format!("/configs/settings/{}", doc_anchor(title))),
        title,
        hint: String::new(),
        fields,
        html: String::new(),
        note_link: false,
    }
}

pub struct Loaded {
    settings: Value,
    hash_settings: Hash,
}

pub fn load(st: &crate::store::Store) -> Result<Loaded, AppError> {
    let (settings, hash_settings) = load_one(st, ConfigFile::Settings)?;
    if !settings.is_null() && settings.as_mapping().is_none() {
        return Err(AppError::Shape(
            ConfigFile::Settings,
            "settings.yaml must be a map of settings".into(),
        ));
    }
    Ok(Loaded {
        settings,
        hash_settings,
    })
}

fn map_of(v: &Value) -> Mapping {
    v.as_mapping().cloned().unwrap_or_default()
}

pub fn render_form(l: &Loaded) -> Result<String, AppError> {
    let m = map_of(&l.settings);
    let known = known_keys();
    let mut sections = vec![
        section("General", GENERAL.iter().map(|x| fld(&m, x)).collect()),
        section(
            "Appearance",
            APPEARANCE.iter().map(|x| fld(&m, x)).collect(),
        ),
    ];
    // Background: a string, or a map of image plus filters.
    let (bgm, image) = match m.get("background") {
        Some(Value::Mapping(b)) => (b.clone(), text(b, "image")),
        Some(Value::String(s)) => (Mapping::new(), s.clone()),
        Some(v) if !v.is_null() => (Mapping::new(), kv::display(v)),
        _ => (Mapping::new(), String::new()),
    };
    let mut bg = vec![Fld {
        name: "bg_image".into(),
        label: "Image",
        kind: "text",
        wide: true,
        value: image,
        options: Vec::new(),
        pairs: Vec::new(),
        extra: String::new(),
    }];
    bg.push(field(
        &bgm,
        "blur",
        "bg_blur",
        BG_BLUR.label,
        &BG_BLUR.kind,
        false,
    ));
    for (k, name, label) in BG_NUMS {
        bg.push(field(&bgm, k, name, label, &Kind::Num, false));
    }
    let mut s = section("Background", bg);
    s.hint =
        "A full URL or a path such as /images/background.png. Filters apply to the image.".into();
    sections.push(s);
    sections.push(section(
        "Behaviour",
        BEHAVIOUR.iter().map(|x| fld(&m, x)).collect(),
    ));
    let mut ql = section("Quick launch", Vec::new());
    ql.html = match m.get("quicklaunch") {
        Some(Value::Mapping(q)) => render_kv("ql", kv_rows_of(q, &[]))?,
        Some(v) if !v.is_null() => STUB.to_string(),
        _ => render_kv("ql", Vec::new())?,
    };
    sections.push(ql);
    let mut pv = section("Providers", Vec::new());
    pv.hint = "API keys for weather and stock widgets. Values stay hidden; leave a field blank to keep it.".into();
    pv.html = match m.get("providers") {
        Some(Value::Mapping(p)) => render_kv("prov", kv_rows_masked(p, &[]))?,
        Some(v) if !v.is_null() => STUB.to_string(),
        _ => render_kv("prov", Vec::new())?,
    };
    sections.push(pv);
    let mut ex = section("Other settings", Vec::new());
    ex.html = render_kv("extra", kv_rows_of(&m, &known))?;
    ex.note_link = true;
    sections.push(ex);
    render(&SettingsView {
        hash_settings: l.hash_settings.to_string(),
        sections,
    })
}

#[derive(Template)]
#[template(path = "settings.html")]
struct SettingsPage {
    board: String,
}

pub async fn page(State(st): State<AppState>) -> Result<Html<String>, AppError> {
    let page = SettingsPage {
        board: render_form(&load(&st.store)?)?,
    };
    Ok(Html(render(&page)?))
}

// ---- save -------------------------------------------------------------------

type Pairs = Vec<(String, String)>;

fn one<'a>(p: &'a Pairs, name: &str) -> Option<&'a str> {
    p.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

fn all(p: &Pairs, name: &str) -> Vec<String> {
    p.iter()
        .filter(|(k, _)| k == name)
        .map(|(_, v)| v.clone())
        .collect()
}

/// Like `set_choice`, but a value that already displays as the posted text
/// (including a stored empty string) stays as it is, and a stored list or map
/// is never touched.
fn choice(m: &mut Mapping, k: &str, raw: &str, allowed: &[&str]) -> Result<(), AppError> {
    if let Some(v) = m.get(k) {
        if super::form::is_structured(v) || kv::display(v) == raw.trim() {
            return Ok(());
        }
    }
    set_choice(m, k, raw, allowed)
}

fn apply_def(m: &mut Mapping, def: &Def, raw: &str) -> Result<(), AppError> {
    match def.kind {
        Kind::Text => set_text(m, def.key, raw),
        Kind::Choice(opts) => choice(m, def.key, raw, opts)?,
        Kind::Tri => set_tri(m, def.key, raw)?,
        Kind::Num => set_uint(m, def.key, def.label, raw)?,
    }
    Ok(())
}

fn apply_background(m: &mut Mapping, p: &Pairs) -> Result<(), AppError> {
    let image = one(p, "bg_image");
    let blur = one(p, "bg_blur");
    let nums: Vec<(&str, &str, Option<&str>)> = BG_NUMS
        .iter()
        .map(|(k, name, label)| (*k, *label, one(p, name)))
        .collect();
    if image.is_none() && blur.is_none() && nums.iter().all(|n| n.2.is_none()) {
        return Ok(());
    }
    let image = image.unwrap_or("");
    let blur = blur.unwrap_or("");
    let filter_set =
        !blur.trim().is_empty() || nums.iter().any(|n| !n.2.unwrap_or("").trim().is_empty());
    match m.get("background").cloned() {
        Some(Value::Mapping(mut b)) => {
            let was_empty = b.is_empty();
            set_text(&mut b, "image", image);
            choice(&mut b, "blur", blur, &BLURS)?;
            for (k, label, raw) in &nums {
                set_uint(&mut b, k, label, raw.unwrap_or(""))?;
            }
            if b.is_empty() && !was_empty {
                m.shift_remove("background");
            } else {
                m.insert(key("background"), Value::Mapping(b));
            }
        }
        Some(v) if !matches!(v, Value::String(_)) && !v.is_null() => {
            // A list or other odd value: leave it alone.
        }
        _ => {
            // A string (or nothing): stays a string unless a filter is set.
            if filter_set {
                let img = image.trim().to_string();
                if img.is_empty() {
                    return Err(AppError::Invalid(
                        "set a background image before adding filters".into(),
                    ));
                }
                let mut b = Mapping::new();
                b.insert(key("image"), Value::String(img));
                choice(&mut b, "blur", blur, &BLURS)?;
                for (k, label, raw) in &nums {
                    set_uint(&mut b, k, label, raw.unwrap_or(""))?;
                }
                m.insert(key("background"), Value::Mapping(b));
            } else {
                set_text(m, "background", image);
            }
        }
    }
    Ok(())
}

/// Apply the rows of a map editor to the submap `k` (created when rows exist,
/// dropped when it ends up empty after having had content). A stored value
/// that is not a map is left alone.
fn apply_submap(
    m: &mut Mapping,
    k: &str,
    p: &Pairs,
    prefix: &str,
    masked: bool,
) -> Result<(), AppError> {
    let rs = rows(
        &all(p, &format!("{prefix}_orig")),
        &all(p, &format!("{prefix}_key")),
        &all(p, &format!("{prefix}_type")),
        &all(p, &format!("{prefix}_value")),
    )?;
    let (mut sub, existed) = match m.get(k).cloned() {
        Some(Value::Mapping(s)) => (s, true),
        None | Some(Value::Null) => (Mapping::new(), false),
        Some(_) => {
            // Shown as a read-only stub; rows posted for it are refused.
            if rs.is_empty() {
                return Ok(());
            }
            return Err(AppError::Invalid(format!(
                "{k} is not a map; edit it in Files"
            )));
        }
    };
    let had = !sub.is_empty();
    if masked {
        apply_rows_masked(&mut sub, &[], &rs)?;
    } else {
        apply_rows(&mut sub, &[], &rs)?;
    }
    if sub.is_empty() && !existed {
        // Nothing added: an absent key stays absent, a bare `key:` stays null.
    } else if sub.is_empty() && had {
        m.shift_remove(k);
    } else {
        m.insert(key(k), Value::Mapping(sub));
    }
    Ok(())
}

fn check(sent: Option<&str>, l: &Loaded) -> Result<(), AppError> {
    if sent == Some(l.hash_settings.as_str()) {
        Ok(())
    } else {
        Err(AppError::Conflict(
            "The config changed since this page was loaded. Reload to continue.".into(),
        ))
    }
}

pub async fn save(State(st): State<AppState>, Form(p): Form<Pairs>) -> Result<Response, AppError> {
    let l = load(&st.store)?;
    check(one(&p, "hash_settings"), &l)?;
    let mut doc = l.settings.clone();
    if doc.is_null() {
        doc = Value::Mapping(Mapping::new());
    }
    let m = doc
        .as_mapping_mut()
        .ok_or_else(|| AppError::Invalid("settings.yaml must be a map".into()))?;
    for def in GENERAL.iter().chain(&APPEARANCE).chain(&BEHAVIOUR) {
        if let Some(raw) = one(&p, def.key) {
            apply_def(m, def, raw)?;
        }
    }
    apply_background(m, &p)?;
    apply_submap(m, "quicklaunch", &p, "ql", false)?;
    apply_submap(m, "providers", &p, "prov", true)?;
    // Everything else, except what has its own control and `layout`.
    let known = known_keys();
    let rs = rows(
        &all(&p, "extra_orig"),
        &all(&p, "extra_key"),
        &all(&p, "extra_type"),
        &all(&p, "extra_value"),
    )?;
    if all(&p, "extra_orig")
        .iter()
        .any(|o| known.contains(&o.trim()))
    {
        return Err(AppError::Invalid(
            "that setting has its own input and cannot be renamed here".into(),
        ));
    }
    apply_rows(m, &known, &rs)?;
    st.store
        .save_yaml(
            ConfigFile::Settings,
            &l.hash_settings,
            &doc,
            "Edited settings",
        )
        .await?;
    let fresh = load(&st.store)?;
    let mut resp = saved(render_form(&fresh)?, "Saved");
    // A new theme or colour re-themes the whole page, not just the form.
    let (before, after) = (map_of(&l.settings), map_of(&fresh.settings));
    if ["theme", "color"]
        .iter()
        .any(|k| before.get(*k) != after.get(*k))
    {
        resp.headers_mut()
            .insert("HX-Refresh", axum::http::HeaderValue::from_static("true"));
    }
    Ok(resp)
}

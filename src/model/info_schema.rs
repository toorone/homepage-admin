//! The documented options of each info widget Homepage v2.10.0 knows
//! (`docs/widgets/info/*.md` and `src/components/widgets/*`), as form fields,
//! and the rules that save a posted form back into a widget's options.
//!
//! Options a schema doesn't claim stay editable as "More fields"
//! ([`more_fields`] / [`apply_more`]), so a form never drops one.

use crate::apply;
use crate::kv;
use crate::yaml::{Mapping, Value};

/// How a field is shown and saved. See [`apply_field`] for what each one posts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    /// Text with the icon preview.
    Icon,
    Number,
    /// Homepage default / `yes` / `no`, stored as a boolean.
    Toggle {
        yes: &'static str,
        no: &'static str,
    },
    Choice(&'static [&'static str]),
    /// A choice whose options are stored as numbers (glances `version`).
    ChoiceNum(&'static [&'static str]),
    /// A choice that may also be stored as a list of options (search
    /// `provider`: a list makes the providers switchable).
    ChoiceOrList(&'static [&'static str]),
    Secret,
    /// A list of texts.
    List,
    /// Text, where `true`/`false` mean yes/no (resources `network`).
    TextOrToggle,
    /// Like [`FieldKind::TextOrToggle`], or a list of texts (`disk`).
    TextOrList,
}

#[derive(Debug)]
pub struct FieldSpec {
    /// An option key, or `parent.child` for an option inside a map.
    pub path: &'static str,
    pub label: &'static str,
    pub kind: FieldKind,
    pub hint: &'static str,
    /// Groups fields in the form; `""` is the main group.
    pub section: &'static str,
}

#[derive(Debug)]
pub struct KindInfo {
    pub kind: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub fields: &'static [FieldSpec],
}

/// What a form shows for a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldView {
    /// Not set (also a null value, or a child of a null parent).
    Missing,
    /// A scalar as it displays ([`kv::display`]).
    Scalar(String),
    /// A list of scalars, each as it displays.
    List(Vec<String>),
    Bool(bool),
    /// Read-only: the parent isn't a map, or the value is a map, a tagged
    /// value or a list holding either. The save leaves it alone.
    Locked,
}

const TEXT_SIZES: &[&str] = &["xs", "sm", "md", "lg", "xl", "2xl", "3xl", "4xl"];
const STYLES: &[&str] = &["short", "medium", "long", "full"];
const PROVIDERS: &[&str] = &["google", "duckduckgo", "bing", "baidu", "brave", "custom"];
const TARGETS: &[&str] = &["_self", "_blank", "_parent", "_top"];
const UNITS: &[&str] = &["metric", "imperial"];
const DISK_UNITS: &[&str] = &["bytes", "bbytes"];
const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH"];

const YES_NO: FieldKind = FieldKind::Toggle {
    yes: "Yes",
    no: "No",
};
const SHOW: FieldKind = FieldKind::Toggle {
    yes: "Show",
    no: "Hide",
};

const fn f(
    path: &'static str,
    label: &'static str,
    kind: FieldKind,
    hint: &'static str,
) -> FieldSpec {
    FieldSpec {
        path,
        label,
        kind,
        hint,
        section: "",
    }
}

const fn s(
    section: &'static str,
    path: &'static str,
    label: &'static str,
    kind: FieldKind,
    hint: &'static str,
) -> FieldSpec {
    FieldSpec {
        path,
        label,
        kind,
        hint,
        section,
    }
}

use FieldKind::{
    Choice, ChoiceNum, ChoiceOrList, Icon, List, Number, Secret, Text, TextOrList, TextOrToggle,
};

const WEATHER_KEYED: &[FieldSpec] = &[
    f(
        "label",
        "Label",
        Text,
        "Shown next to the weather, e.g. a city",
    ),
    f("latitude", "Latitude", Number, "e.g. 50.449684"),
    f("longitude", "Longitude", Number, "e.g. 30.525026"),
    f("units", "Units", Choice(UNITS), "Homepage default: metric"),
    f(
        "provider",
        "Provider",
        Text,
        "Name of a provider in Settings → Providers",
    ),
    f(
        "apiKey",
        "API key",
        Secret,
        "Only needed without a provider; it shows in requests",
    ),
    f("cache", "Cache", Number, "Minutes to keep a reply"),
    f(
        "format.maximumFractionDigits",
        "Decimal places",
        Number,
        "Most digits after the point",
    ),
];

pub const INFO_KINDS: [KindInfo; 14] = [
    KindInfo {
        kind: "datetime",
        name: "Date & time",
        description: "Shows the date and time in your format",
        fields: &[
            s(
                "Text",
                "text_size",
                "Text size",
                Choice(TEXT_SIZES),
                "Homepage default: lg",
            ),
            s("Text", "locale", "Locale", Text, "e.g. en-US or nl"),
            s(
                "Format",
                "format.dateStyle",
                "Date style",
                Choice(STYLES),
                "Leave on default to hide the date",
            ),
            s(
                "Format",
                "format.timeStyle",
                "Time style",
                Choice(STYLES),
                "Leave on default to hide the time",
            ),
            s(
                "Format",
                "format.hour12",
                "Clock",
                FieldKind::Toggle {
                    yes: "12-hour",
                    no: "24-hour",
                },
                "",
            ),
        ],
    },
    KindInfo {
        kind: "greeting",
        name: "Greeting",
        description: "A line of text, such as a welcome",
        fields: &[
            f("text", "Text", Text, ""),
            f(
                "text_size",
                "Text size",
                Choice(TEXT_SIZES),
                "Homepage default: xl",
            ),
        ],
    },
    KindInfo {
        kind: "search",
        name: "Search",
        description: "A search box for Google, DuckDuckGo and more",
        fields: &[
            f(
                "provider",
                "Provider",
                ChoiceOrList(PROVIDERS),
                "A list of providers makes them switchable",
            ),
            f(
                "url",
                "Search URL",
                Text,
                "Search URL, for a custom provider",
            ),
            f(
                "suggestionUrl",
                "Suggestion URL",
                Text,
                "For a custom provider",
            ),
            f("target", "Open results in", Choice(TARGETS), ""),
            f("focus", "Focus on page load", YES_NO, ""),
            f(
                "showSearchSuggestions",
                "Search suggestions",
                YES_NO,
                "Homepage default: no",
            ),
        ],
    },
    KindInfo {
        kind: "logo",
        name: "Logo",
        description: "Homepage's logo or your own icon",
        fields: &[f("icon", "Icon", Icon, "Leave empty for Homepage's logo")],
    },
    KindInfo {
        kind: "openmeteo",
        name: "Open-Meteo weather",
        description: "Weather for a location, no key needed",
        fields: &[
            f(
                "label",
                "Label",
                Text,
                "Shown next to the weather, e.g. a city",
            ),
            f("latitude", "Latitude", Number, "e.g. 50.449684"),
            f("longitude", "Longitude", Number, "e.g. 30.525026"),
            f("timezone", "Time zone", Text, "e.g. Europe/Kiev"),
            f("units", "Units", Choice(UNITS), "Homepage default: metric"),
            f("cache", "Cache", Number, "Minutes to keep a reply"),
            f(
                "format.maximumFractionDigits",
                "Decimal places",
                Number,
                "Most digits after the point",
            ),
        ],
    },
    KindInfo {
        kind: "openweathermap",
        name: "OpenWeatherMap",
        description: "Weather from OpenWeatherMap (API key)",
        fields: WEATHER_KEYED,
    },
    KindInfo {
        kind: "weatherapi",
        name: "WeatherAPI",
        description: "Weather from WeatherAPI.com (API key)",
        fields: WEATHER_KEYED,
    },
    KindInfo {
        kind: "resources",
        name: "Resources",
        description: "CPU, memory, disk and more of this host",
        fields: &[
            f("label", "Label", Text, ""),
            f("expanded", "Expanded view", YES_NO, ""),
            s("Show", "cpu", "CPU", SHOW, ""),
            s("Show", "memory", "Memory", SHOW, ""),
            s("Show", "cputemp", "CPU temperature", SHOW, ""),
            s("Show", "uptime", "Uptime", SHOW, ""),
            s(
                "Show",
                "disk",
                "Disks",
                TextOrList,
                "Mount paths, e.g. /mnt/storage",
            ),
            s(
                "Show",
                "network",
                "Network",
                TextOrToggle,
                "true for the default interface, or an interface name",
            ),
            s("Details", "tempmin", "Lowest CPU temperature", Number, ""),
            s("Details", "tempmax", "Highest CPU temperature", Number, ""),
            s("Details", "units", "Temperature units", Choice(UNITS), ""),
            s(
                "Details",
                "refresh",
                "Refresh",
                Number,
                "Milliseconds between updates",
            ),
            s(
                "Details",
                "diskUnits",
                "Disk units",
                Choice(DISK_UNITS),
                "Homepage default: bytes",
            ),
        ],
    },
    KindInfo {
        kind: "glances",
        name: "Glances",
        description: "Stats from a Glances server",
        fields: &[
            s("Connection", "url", "URL", Text, "e.g. http://host:61208"),
            s(
                "Connection",
                "username",
                "Username",
                Text,
                "If Glances asks for a login",
            ),
            s("Connection", "password", "Password", Secret, ""),
            s(
                "Connection",
                "version",
                "Glances version",
                ChoiceNum(&["3", "4", "5"]),
                "Homepage default: 3",
            ),
            s("Display", "label", "Label", Text, ""),
            s("Display", "expanded", "Expanded view", YES_NO, ""),
            s("Display", "cpu", "CPU", SHOW, "Homepage default: show"),
            s("Display", "mem", "Memory", SHOW, "Homepage default: show"),
            s("Display", "cputemp", "CPU temperature", SHOW, ""),
            s("Display", "uptime", "Uptime", SHOW, ""),
            s(
                "Display",
                "cpuSensorLabel",
                "CPU sensor label",
                Text,
                "e.g. Package id",
            ),
            s(
                "Display",
                "unit",
                "Temperature units",
                Choice(UNITS),
                "Homepage default: metric",
            ),
            s(
                "Display",
                "disk",
                "Disks",
                TextOrList,
                "Mount points as Glances names them",
            ),
            s(
                "Display",
                "diskUnits",
                "Disk units",
                Choice(DISK_UNITS),
                "Homepage default: bytes",
            ),
        ],
    },
    KindInfo {
        kind: "stocks",
        name: "Stocks",
        description: "Prices for a watchlist (Finnhub)",
        fields: &[
            f(
                "provider",
                "Provider",
                Choice(&["finnhub"]),
                "Its key goes in Settings → Providers",
            ),
            f("watchlist", "Watchlist", List, "Ticker symbols, e.g. AAPL"),
            f("color", "Colours", YES_NO, "Homepage default: yes"),
            f("cache", "Cache", Number, "Minutes to keep a reply"),
        ],
    },
    KindInfo {
        kind: "kubernetes",
        name: "Kubernetes",
        description: "Cluster and node usage",
        fields: &[
            s("Cluster", "cluster.show", "Cluster", SHOW, ""),
            s("Cluster", "cluster.cpu", "CPU", SHOW, ""),
            s("Cluster", "cluster.memory", "Memory", SHOW, ""),
            s("Cluster", "cluster.showLabel", "Label", SHOW, ""),
            s(
                "Cluster",
                "cluster.label",
                "Label text",
                Text,
                "e.g. cluster",
            ),
            s("Nodes", "nodes.show", "Nodes", SHOW, ""),
            s("Nodes", "nodes.cpu", "CPU", SHOW, ""),
            s("Nodes", "nodes.memory", "Memory", SHOW, ""),
            s("Nodes", "nodes.showLabel", "Node names", SHOW, ""),
        ],
    },
    KindInfo {
        kind: "longhorn",
        name: "Longhorn",
        description: "Longhorn storage nodes",
        fields: &[
            f("expanded", "Expanded view", YES_NO, ""),
            f("total", "Total", SHOW, "A node with the combined values"),
            f("labels", "Node names", SHOW, ""),
            f("nodes", "Nodes", SHOW, ""),
            f(
                "include",
                "Only these nodes",
                List,
                "Leave empty to show every node",
            ),
        ],
    },
    KindInfo {
        kind: "unifi_console",
        name: "UniFi console",
        description: "Status of a UniFi console",
        fields: &[
            f("url", "URL", Text, "e.g. https://unifi.host:443"),
            f("site", "Site", Text, "Site name"),
            f("username", "Username", Text, ""),
            f("password", "Password", Secret, ""),
            f(
                "key",
                "API key",
                Secret,
                "Instead of a username and password",
            ),
        ],
    },
    KindInfo {
        kind: "customapi",
        name: "Custom API",
        description: "Values from any JSON API",
        fields: &[
            f("url", "URL", Text, "The exact API endpoint"),
            f("label", "Label", Text, "Shown below the values"),
            f("icon", "Icon", Icon, ""),
            f("href", "Link", Text, "Makes the widget a link"),
            f("method", "Method", Choice(METHODS), "Homepage default: GET"),
            f(
                "refreshInterval",
                "Refresh",
                Number,
                "Milliseconds between updates",
            ),
            f("username", "Username", Text, ""),
            f("password", "Password", Secret, ""),
        ],
    },
];

pub fn kind_info(kind: &str) -> Option<&'static KindInfo> {
    INFO_KINDS.iter().find(|k| k.kind == kind)
}

/// The maps a schema reaches into (`format`, `cluster`, …), in field order.
pub fn schema_parents(info: &KindInfo) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for p in info.fields.iter().filter_map(|f| f.path.split_once('.')) {
        if !out.contains(&p.0) {
            out.push(p.0);
        }
    }
    out
}

/// The first segment of a path: the top-level key it lives under.
fn root(path: &str) -> &str {
    path.split_once('.').map_or(path, |(p, _)| p)
}

/// Does this kind show a list of scalars as a list? Every other kind holds a
/// single value, so a stored list, map or tagged value locks it.
fn takes_list(kind: FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::List | FieldKind::TextOrList | FieldKind::ChoiceOrList(_)
    )
}

fn view_of(v: Option<&Value>, kind: FieldKind) -> FieldView {
    match v {
        None | Some(Value::Null) => FieldView::Missing,
        Some(Value::Bool(b)) => FieldView::Bool(*b),
        Some(Value::Sequence(_)) if takes_list(kind) => match apply::list_view(v) {
            Some(items) => FieldView::List(items),
            None => FieldView::Locked,
        },
        Some(v) if apply::is_structured(v) => FieldView::Locked,
        Some(v) => FieldView::Scalar(kv::display(v)),
    }
}

/// What the form shows for `spec` in a widget's options. A value the field's
/// kind can't hold (a list in a number field, a map anywhere) is
/// [`FieldView::Locked`].
pub fn field_value(opts: &Mapping, spec: &FieldSpec) -> FieldView {
    match spec.path.split_once('.') {
        None => view_of(opts.get(spec.path), spec.kind),
        Some((p, c)) => match opts.get(p) {
            None | Some(Value::Null) => FieldView::Missing,
            Some(Value::Mapping(m)) => view_of(m.get(c), spec.kind),
            Some(_) => FieldView::Locked,
        },
    }
}

fn parse_list(path: &str, posted: &str) -> Result<Vec<String>, String> {
    serde_json::from_str(posted).map_err(|_| format!("field {path}: must be a list of texts"))
}

/// Applies a field's save rule to key `k` of `m`.
fn apply_leaf(m: &mut Mapping, k: &str, spec: &FieldSpec, posted: &str) -> Result<(), String> {
    let stored = m.get(k);
    // A blank post for a stored null is unedited (it showed as empty).
    if matches!(stored, Some(Value::Null)) && posted.trim().is_empty() {
        return Ok(());
    }
    let unedited =
        stored.is_some_and(|v| !apply::is_structured(v) && kv::display(v) == posted.trim());
    match spec.kind {
        FieldKind::Text | FieldKind::Icon => apply::set_text(m, k, posted),
        FieldKind::Number => apply::set_number(m, k, posted)?,
        // An unknown stored value (`focus: "yes"`) survives an unedited save.
        FieldKind::Toggle { .. } if unedited => {}
        FieldKind::Toggle { .. } => apply::set_tri(m, k, posted)?,
        FieldKind::Choice(allowed) => apply::set_choice(m, k, posted, allowed)?,
        FieldKind::ChoiceNum(allowed) => apply::set_choice_num(m, k, posted, allowed)?,
        FieldKind::ChoiceOrList(allowed) => {
            if posted.trim_start().starts_with('[') && !unedited {
                let items = parse_list(spec.path, posted)?;
                let changed = apply::list_view(stored).as_deref() != Some(items.as_slice());
                // Homepage can't switch to `custom` from a list of providers.
                let bad = |i: &String| {
                    let i = i.trim();
                    !i.is_empty() && (i == "custom" || !allowed.contains(&i))
                };
                if changed && items.iter().any(bad) {
                    let ok: Vec<_> = allowed
                        .iter()
                        .filter(|a| **a != "custom")
                        .copied()
                        .collect();
                    return Err(format!(
                        "field {}: a list can only hold {}",
                        spec.path,
                        ok.join(", ")
                    ));
                }
                apply::set_list(m, k, &items);
            } else {
                apply::set_choice(m, k, posted, allowed)?;
            }
        }
        FieldKind::Secret => apply::set_secret(m, k, posted, ""),
        FieldKind::List => apply::set_list(m, k, &parse_list(spec.path, posted)?),
        FieldKind::TextOrToggle => apply::set_text_or_bool(m, k, posted),
        FieldKind::TextOrList => {
            let items = parse_list(spec.path, posted)?;
            let stored_list = matches!(stored, Some(Value::Sequence(_)));
            match items.as_slice() {
                [one] if !stored_list => apply::set_text_or_bool(m, k, one),
                _ => apply::set_list(m, k, &items),
            }
        }
    }
    Ok(())
}

/// Saves one posted field into a widget's options.
///
/// Posted forms: `Text`, `Icon`, `Number`, `Choice`, `ChoiceNum` and
/// `TextOrToggle` a string; `Toggle` `""`, `"true"` or `"false"`; `List` and
/// `TextOrList` a JSON array of strings (blank items dropped, `[]` removes);
/// `ChoiceOrList` either (a list may hold only the options other than
/// `custom`); `Secret` the raw secret input (blank keeps; to clear one, use
/// [`apply_secret`]).
///
/// A value posted as the form showed it is left as stored. For
/// `parent.child`, the parent map is created when a child is set and removed
/// when this call empties it; a parent that isn't a map (or null) is left
/// alone, as is a [`FieldView::Locked`] value. On an error nothing changes.
pub fn apply_field(opts: &mut Mapping, spec: &FieldSpec, posted: &str) -> Result<(), String> {
    apply_at(opts, spec, |m, k| apply_leaf(m, k, spec, posted))
}

/// Saves a `Secret` field: `clear` removes it, otherwise as [`apply_field`]
/// (blank keeps, anything else sets). Any other kind is an error.
pub fn apply_secret(
    opts: &mut Mapping,
    spec: &FieldSpec,
    posted: &str,
    clear: bool,
) -> Result<(), String> {
    if spec.kind != FieldKind::Secret {
        return Err(format!("field {}: not a secret", spec.path));
    }
    let clear = if clear { "clear" } else { "" };
    apply_at(opts, spec, |m, k| {
        apply::set_secret(m, k, posted, clear);
        Ok(())
    })
}

/// Runs `leaf` on the map and key `spec.path` names, with the nested-parent
/// rules of [`apply_field`].
fn apply_at(
    opts: &mut Mapping,
    spec: &FieldSpec,
    leaf: impl FnOnce(&mut Mapping, &str) -> Result<(), String>,
) -> Result<(), String> {
    if field_value(opts, spec) == FieldView::Locked {
        return Ok(());
    }
    let Some((p, c)) = spec.path.split_once('.') else {
        return leaf(opts, spec.path);
    };
    let mut child = match opts.get(p) {
        Some(Value::Mapping(m)) => m.clone(),
        _ => Mapping::new(), // missing or null (anything else is Locked)
    };
    let before = child.clone();
    leaf(&mut child, c)?;
    if child == before {
        return Ok(()); // keeps a null or empty parent as it is
    }
    if child.is_empty() {
        opts.shift_remove(p);
    } else {
        opts.insert(apply::key(p), Value::Mapping(child));
    }
    Ok(())
}

/// The options the schema's fields don't claim, for the "More fields" list:
/// top-level keys outside every field's root, then each schema parent's
/// unclaimed children as `parent.child` (unless that dotted name is also a
/// literal top-level key, which is listed instead). Non-text keys are skipped
/// (and kept on save).
pub fn more_fields(opts: &Mapping, info: &KindInfo) -> Mapping {
    let roots: Vec<&str> = info.fields.iter().map(|f| root(f.path)).collect();
    let mut out = Mapping::new();
    for (k, v) in opts {
        if let Some(k) = k.as_str().filter(|k| !roots.contains(k)) {
            out.insert(apply::key(k), v.clone());
        }
    }
    for p in schema_parents(info) {
        let Some(Value::Mapping(m)) = opts.get(p) else {
            continue;
        };
        for (c, v) in m {
            let Some(c) = c.as_str() else { continue };
            let dotted = format!("{p}.{c}");
            let claimed = info.fields.iter().any(|f| f.path == dotted);
            if !claimed && !opts.contains_key(dotted.as_str()) {
                out.insert(apply::key(&dotted), v.clone());
            }
        }
    }
    out
}

/// Where a More-fields key lives: `Some((parent, child))` inside a schema
/// parent, `None` at the top level as written.
fn route<'a>(opts: &Mapping, parents: &[&str], k: &'a str) -> Option<(&'a str, &'a str)> {
    if opts.contains_key(k) {
        return None; // a literal top-level key stays top-level, dots and all
    }
    k.split_once('.').filter(|(p, _)| {
        parents.contains(p) && matches!(opts.get(*p), None | Some(Value::Null | Value::Mapping(_)))
    })
}

/// Saves the "More fields" rows: `rendered` is what [`more_fields`] returned
/// when the form was rendered, `edited` those rows after the user's changes.
/// Unchanged rows are left as stored; removed rows are removed; changed and
/// new rows are written in place or appended. A schema parent emptied by a
/// removal here is removed.
pub fn apply_more(opts: &mut Mapping, info: &KindInfo, edited: Mapping, rendered: &Mapping) {
    let parents = schema_parents(info);
    let nonempty: Vec<&str> = parents
        .iter()
        .copied()
        .filter(|p| matches!(opts.get(*p), Some(Value::Mapping(m)) if !m.is_empty()))
        .collect();
    for k in rendered.keys().filter_map(Value::as_str) {
        if edited.contains_key(k) {
            continue;
        }
        match route(opts, &parents, k) {
            None => {
                opts.shift_remove(k);
            }
            Some((p, c)) => {
                if let Some(Value::Mapping(m)) = opts.get_mut(p) {
                    m.shift_remove(c);
                }
            }
        }
    }
    for (k, v) in edited {
        let Some(ks) = k.as_str() else { continue };
        if rendered.get(ks) == Some(&v) {
            continue;
        }
        match route(opts, &parents, ks) {
            None => {
                opts.insert(k, v);
            }
            Some((p, c)) => {
                if !matches!(opts.get(p), Some(Value::Mapping(_))) {
                    opts.insert(apply::key(p), Value::Mapping(Mapping::new()));
                }
                if let Some(Value::Mapping(m)) = opts.get_mut(p) {
                    m.insert(apply::key(c), v);
                }
            }
        }
    }
    for p in nonempty {
        if matches!(opts.get(p), Some(Value::Mapping(m)) if m.is_empty()) {
            opts.shift_remove(p);
        }
    }
}

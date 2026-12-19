use homepage_admin::model::info_schema::{
    apply_field, apply_more, apply_secret, field_value, kind_info, more_fields, schema_parents,
    FieldKind, FieldSpec, FieldView, KindInfo, INFO_KINDS,
};
use homepage_admin::model::widgets::KNOWN_KINDS;
use homepage_admin::yaml::{emit, parse, Mapping, Value};

fn map(y: &str) -> Mapping {
    match parse(y).unwrap() {
        Value::Mapping(m) => m,
        Value::Null => Mapping::new(),
        v => panic!("not a map: {v:?}"),
    }
}

/// Same keys, values and order (Mapping's `==` ignores order).
#[track_caller]
fn same(a: &Mapping, b: &Mapping) {
    let y = |m: &Mapping| emit(&Value::Mapping(m.clone()));
    assert_eq!(y(a), y(b));
}

fn info(kind: &str) -> &'static KindInfo {
    kind_info(kind).unwrap()
}

fn spec(kind: &str, path: &str) -> &'static FieldSpec {
    info(kind)
        .fields
        .iter()
        .find(|f| f.path == path)
        .unwrap_or_else(|| panic!("{kind}: no field {path}"))
}

fn json(items: &[&str]) -> String {
    serde_json::to_string(items).unwrap()
}

fn is_listy(kind: &FieldKind) -> bool {
    matches!(kind, FieldKind::List | FieldKind::TextOrList)
}

/// What a form renders and posts back, untouched, for a field: `None` when the
/// field is read-only (posts nothing).
fn rendered_post(opts: &Mapping, f: &FieldSpec) -> Option<String> {
    let view = field_value(opts, f);
    if matches!(f.kind, FieldKind::Secret) {
        return Some(String::new());
    }
    Some(match view {
        FieldView::Locked => return None,
        FieldView::Missing if is_listy(&f.kind) => "[]".into(),
        FieldView::Missing => String::new(),
        FieldView::Scalar(s) if is_listy(&f.kind) => json(&[&s]),
        FieldView::Scalar(s) => s,
        FieldView::Bool(b) if is_listy(&f.kind) => json(&[&b.to_string()]),
        FieldView::Bool(b) => b.to_string(),
        FieldView::List(items) => match f.kind {
            FieldKind::List | FieldKind::TextOrList | FieldKind::ChoiceOrList(_) => {
                serde_json::to_string(&items).unwrap()
            }
            // A single-value field showing a list renders it read-only.
            _ => return None,
        },
    })
}

#[test]
fn every_known_kind_has_a_schema() {
    for k in KNOWN_KINDS {
        assert!(kind_info(k).is_some(), "{k}")
    }
    assert_eq!(INFO_KINDS.len(), 14);
    let order: Vec<_> = INFO_KINDS.iter().map(|k| k.kind).collect();
    assert_eq!(
        order,
        [
            "datetime",
            "greeting",
            "search",
            "logo",
            "openmeteo",
            "openweathermap",
            "weatherapi",
            "resources",
            "glances",
            "stocks",
            "kubernetes",
            "longhorn",
            "unifi_console",
            "customapi"
        ]
    );
    assert_eq!(info("unifi_console").name, "UniFi console");
    assert_eq!(
        info("openmeteo").description,
        "Weather for a location, no key needed"
    );
    assert!(kind_info("nope").is_none());
}

#[test]
fn datetime_fields() {
    let paths: Vec<_> = info("datetime").fields.iter().map(|f| f.path).collect();
    assert_eq!(
        paths,
        [
            "text_size",
            "locale",
            "format.dateStyle",
            "format.timeStyle",
            "format.hour12"
        ]
    );
    assert!(matches!(
        spec("datetime", "format.hour12").kind,
        FieldKind::Toggle {
            yes: "12-hour",
            no: "24-hour"
        }
    ));
    assert_eq!(schema_parents(info("datetime")), ["format"]);
    assert_eq!(schema_parents(info("kubernetes")), ["cluster", "nodes"]);
    assert!(schema_parents(info("greeting")).is_empty());
}

#[test]
fn nested_set_creates_and_removes_parent() {
    let f = spec("datetime", "format.dateStyle");
    let mut m = Mapping::new();
    apply_field(&mut m, f, "short").unwrap();
    same(&m, &map("format:\n  dateStyle: short\n"));
    assert_eq!(
        field_value(&m, spec("datetime", "format.dateStyle")),
        FieldView::Scalar("short".into())
    );
    apply_field(&mut m, f, "").unwrap();
    same(&m, &Mapping::new());

    let mut m = map("format: {}\n");
    apply_field(&mut m, f, "").unwrap();
    same(&m, &map("format: {}\n"));

    // A sibling keeps the parent alive; the last child out removes it.
    let mut m = map("a: 1\nformat:\n  dateStyle: short\n  timeStyle: long\nb: 2\n");
    apply_field(&mut m, f, "").unwrap();
    same(&m, &map("a: 1\nformat:\n  timeStyle: long\nb: 2\n"));
    apply_field(&mut m, spec("datetime", "format.timeStyle"), "").unwrap();
    same(&m, &map("a: 1\nb: 2\n"));

    // Rejected values leave the map alone.
    let mut m = Mapping::new();
    assert!(apply_field(&mut m, f, "huge").is_err());
    same(&m, &Mapping::new());
}

#[test]
fn null_parent_counts_as_missing() {
    let mut m = map("cluster:\nnodes:\n  show: true\n");
    assert_eq!(
        field_value(&m, spec("kubernetes", "cluster.show")),
        FieldView::Missing
    );
    let show = spec("kubernetes", "cluster.show");
    apply_field(&mut m, show, "").unwrap();
    same(&m, &map("cluster:\nnodes:\n  show: true\n"));
    apply_field(&mut m, show, "true").unwrap();
    same(&m, &map("cluster:\n  show: true\nnodes:\n  show: true\n"));
}

#[test]
fn non_mapping_parent_is_left_alone() {
    let before = map("format: x\n");
    assert_eq!(
        field_value(&before, spec("datetime", "format.dateStyle")),
        FieldView::Locked
    );
    for f in info("datetime")
        .fields
        .iter()
        .filter(|f| f.path.contains('.'))
    {
        for posted in ["", "short", "true"] {
            let mut m = before.clone();
            let _ = apply_field(&mut m, f, posted);
            same(&m, &before);
        }
    }
    let lists = map("include:\n  - a\n  - {b: 1}\n");
    assert_eq!(
        field_value(&lists, spec("longhorn", "include")),
        FieldView::Locked
    );
    let mut m = lists.clone();
    apply_field(&mut m, spec("longhorn", "include"), &json(&["c"])).unwrap();
    same(&m, &lists);
}

#[test]
fn list_keeps_scalar_when_unedited() {
    let f = spec("search", "provider");
    let mut m = map("provider: google\n");
    apply_field(&mut m, f, &json(&["google"])).unwrap();
    same(&m, &map("provider: google\n"));
    apply_field(&mut m, f, "google").unwrap();
    same(&m, &map("provider: google\n"));

    let w = spec("stocks", "watchlist");
    let mut m = map("watchlist: GME\n");
    apply_field(&mut m, w, &json(&["GME"])).unwrap();
    same(&m, &map("watchlist: GME\n"));
    // A list item compares as it displays.
    let mut m = map("watchlist: [1, true]\n");
    apply_field(&mut m, w, &json(&["1", "true"])).unwrap();
    same(&m, &map("watchlist: [1, true]\n"));
}

#[test]
fn list_writes_sequence_when_changed() {
    let f = spec("search", "provider");
    let mut m = map("provider: google\n");
    apply_field(&mut m, f, &json(&["brave", "google"])).unwrap();
    same(&m, &map("provider: [brave, google]\n"));
    apply_field(&mut m, f, "bing").unwrap();
    same(&m, &map("provider: bing\n"));
    assert!(apply_field(&mut m, f, "altavista").is_err());

    let w = spec("stocks", "watchlist");
    let mut m = map("watchlist: GME\n");
    apply_field(&mut m, w, &json(&["AMC"])).unwrap();
    same(&m, &map("watchlist: [AMC]\n"));
    apply_field(&mut m, w, "[]").unwrap();
    same(&m, &Mapping::new());
    assert!(apply_field(&mut m, w, "GME").is_err());
    assert!(apply_field(&mut m, w, "[1]").is_err());
}

#[test]
fn choice_num_stores_number() {
    let f = spec("glances", "version");
    assert!(matches!(f.kind, FieldKind::ChoiceNum(["3", "4", "5"])));
    let mut m = Mapping::new();
    apply_field(&mut m, f, "4").unwrap();
    assert_eq!(m.get("version"), Some(&Value::Number(4.into())));
    let mut m = map("version: \"4\"\n");
    apply_field(&mut m, f, "4").unwrap();
    assert_eq!(m.get("version"), Some(&Value::String("4".into())));
    apply_field(&mut m, f, "5").unwrap();
    assert_eq!(m.get("version"), Some(&Value::Number(5.into())));
    assert!(apply_field(&mut m, f, "6").is_err());
    apply_field(&mut m, f, "").unwrap();
    same(&m, &Mapping::new());
}

#[test]
fn text_or_toggle_rules() {
    let f = spec("resources", "network");
    let mut m = map("network: \"true\"\n");
    apply_field(&mut m, f, "true").unwrap();
    assert_eq!(m.get("network"), Some(&Value::String("true".into())));
    let mut m = Mapping::new();
    apply_field(&mut m, f, "true").unwrap();
    assert_eq!(m.get("network"), Some(&Value::Bool(true)));
    apply_field(&mut m, f, "eth0").unwrap();
    assert_eq!(m.get("network"), Some(&Value::String("eth0".into())));
    apply_field(&mut m, f, "").unwrap();
    same(&m, &Mapping::new());

    // disk: a single item behaves like network unless a list is stored.
    let d = spec("resources", "disk");
    let mut m = map("disk: \"false\"\n");
    apply_field(&mut m, d, &json(&["false"])).unwrap();
    same(&m, &map("disk: \"false\"\n"));
    apply_field(&mut m, d, &json(&["/mnt"])).unwrap();
    same(&m, &map("disk: /mnt\n"));
    apply_field(&mut m, d, &json(&["/mnt", "/boot"])).unwrap();
    same(&m, &map("disk: [/mnt, /boot]\n"));
    apply_field(&mut m, d, &json(&["/mnt"])).unwrap();
    same(&m, &map("disk: [/mnt]\n"));
    let mut m = Mapping::new();
    apply_field(&mut m, d, &json(&["true"])).unwrap();
    same(&m, &map("disk: true\n"));
    apply_field(&mut m, d, "[]").unwrap();
    same(&m, &Mapping::new());
}

#[test]
fn secret_blank_keeps() {
    let f = spec("openweathermap", "apiKey");
    let mut m = map("apiKey: S3CR3T-apikey-1\n");
    assert!(matches!(f.kind, FieldKind::Secret));
    apply_field(&mut m, f, "").unwrap();
    same(&m, &map("apiKey: S3CR3T-apikey-1\n"));
    apply_field(&mut m, f, "S3CR3T-apikey-2").unwrap();
    same(&m, &map("apiKey: S3CR3T-apikey-2\n"));
}

#[test]
fn more_fields_lists_unclaimed() {
    let opts = map("text_size: xl\nformat:\n  dateStyle: short\n  hourCycle: h23\nextra: 1\n");
    let more = more_fields(&opts, info("datetime"));
    let keys: Vec<_> = more.keys().map(|k| k.as_str().unwrap()).collect();
    assert_eq!(keys, ["extra", "format.hourCycle"]);
    assert_eq!(more.get("format.hourCycle").unwrap().as_str(), Some("h23"));
    assert_eq!(more.get("extra"), Some(&Value::Number(1.into())));
}

#[test]
fn more_fields_skips_literal_dotted_collision() {
    let opts = map("format.hourCycle: a\nformat:\n  hourCycle: b\n");
    let more = more_fields(&opts, info("datetime"));
    assert_eq!(more.len(), 1);
    assert_eq!(more.get("format.hourCycle").unwrap().as_str(), Some("a"));
}

#[test]
fn apply_more_routes_keys() {
    let k = info("datetime");
    let mut opts =
        map("text_size: xl\nformat:\n  dateStyle: short\n  hourCycle: h23\nextra: 1\na.b: keep\n");
    let rendered = more_fields(&opts, k);
    let mut edited = rendered.clone();
    edited.insert("format.hourCycle".into(), "h12".into());
    edited.insert("format.weekday".into(), "long".into());
    edited.insert("x.y".into(), Value::Number(1.into()));
    edited.insert("a.b".into(), "changed".into());
    edited.shift_remove("extra");
    apply_more(&mut opts, k, edited, &rendered);
    assert_eq!(
        opts,
        map("text_size: xl\nformat:\n  dateStyle: short\n  hourCycle: h12\n  weekday: long\na.b: changed\nx.y: 1\n")
    );

    // Removing the last child of a parent removes the parent; a null parent
    // takes a new child in its place.
    let mut opts = map("format:\n  hourCycle: h23\nz: 1\n");
    let rendered = more_fields(&opts, k);
    let mut edited = rendered.clone();
    edited.shift_remove("format.hourCycle");
    apply_more(&mut opts, k, edited, &rendered);
    same(&opts, &map("z: 1\n"));

    let mut opts = map("format:\nz: 1\n");
    let rendered = more_fields(&opts, k);
    let mut edited = rendered.clone();
    edited.insert("format.hourCycle".into(), "h23".into());
    apply_more(&mut opts, k, edited, &rendered);
    same(&opts, &map("format:\n  hourCycle: h23\nz: 1\n"));
}

fn unedited_save(kind: &str, src: &str) {
    let k = info(kind);
    let before = map(src);
    let mut opts = before.clone();
    for f in k.fields {
        if let Some(posted) = rendered_post(&before, f) {
            apply_field(&mut opts, f, &posted).unwrap_or_else(|e| panic!("{kind}.{}: {e}", f.path));
        }
    }
    let rendered = more_fields(&before, k);
    apply_more(&mut opts, k, rendered.clone(), &rendered);
    let y = |m: &Mapping| emit(&Value::Mapping(m.clone()));
    assert_eq!(y(&opts), y(&before), "{kind}: {src}");
}

#[test]
fn structured_values_lock_single_value_fields() {
    let m = map("latitude: [1, 2]\nunits: [metric]\nversion: [4]\ncpu: [true]\nnetwork: [eth0]\nlabel: {a: 1}\n");
    for (kind, path) in [
        ("openmeteo", "latitude"),
        ("openmeteo", "units"),
        ("glances", "version"),
        ("glances", "cpu"),
        ("resources", "network"),
        ("openmeteo", "label"),
    ] {
        let f = spec(kind, path);
        assert_eq!(field_value(&m, f), FieldView::Locked, "{kind}.{path}");
        for posted in ["", "4", "metric", "true", "[\"4\"]", "[]"] {
            let mut after = m.clone();
            apply_field(&mut after, f, posted).unwrap();
            same(&after, &m);
        }
    }
    // List fields still show a list of scalars as a list.
    let l = map("include: [a, 1]\ndisk: [/]\n");
    assert_eq!(
        field_value(&l, spec("longhorn", "include")),
        FieldView::List(vec!["a".into(), "1".into()])
    );
    assert_eq!(
        field_value(&l, spec("resources", "disk")),
        FieldView::List(vec!["/".into()])
    );
}

#[test]
fn provider_list_takes_only_known_providers() {
    let f = spec("search", "provider");
    let mut m = map("provider: google\n");
    assert!(apply_field(&mut m, f, &json(&["google", "custom"])).is_err());
    assert!(apply_field(&mut m, f, &json(&["google", "altavista"])).is_err());
    same(&m, &map("provider: google\n"));
    // A stored list holding anything is kept when unedited.
    let mut m = map("provider: [custom, x]\n");
    apply_field(&mut m, f, &json(&["custom", "x"])).unwrap();
    same(&m, &map("provider: [custom, x]\n"));
}

#[test]
fn list_drops_blank_items() {
    let w = spec("stocks", "watchlist");
    let mut m = Mapping::new();
    apply_field(&mut m, w, &json(&["GME", " ", "", "AMC"])).unwrap();
    same(&m, &map("watchlist: [GME, AMC]\n"));
    apply_field(&mut m, w, &json(&["", " "])).unwrap();
    same(&m, &Mapping::new());
    // Only blank rows added: nothing changes (a null stays null).
    let mut m = map("watchlist:\n");
    apply_field(&mut m, w, &json(&[""])).unwrap();
    same(&m, &map("watchlist:\n"));
    let mut m = map("watchlist: GME\n");
    apply_field(&mut m, w, &json(&["GME", ""])).unwrap();
    same(&m, &map("watchlist: GME\n"));
    // A stored blank item survives an unedited save.
    let mut m = map("watchlist: [GME, \"\"]\n");
    apply_field(&mut m, w, &json(&["GME", ""])).unwrap();
    same(&m, &map("watchlist: [GME, \"\"]\n"));
}

#[test]
fn secret_can_be_cleared() {
    let f = spec("unifi_console", "key");
    let mut m = map("key: S3CR3T-apikey-1\nurl: u\n");
    apply_secret(&mut m, f, "", false).unwrap();
    same(&m, &map("key: S3CR3T-apikey-1\nurl: u\n"));
    apply_secret(&mut m, f, "S3CR3T-apikey-2", true).unwrap();
    same(&m, &map("url: u\n"));
    apply_secret(&mut m, f, "S3CR3T-apikey-3", false).unwrap();
    same(&m, &map("url: u\nkey: S3CR3T-apikey-3\n"));
    assert!(apply_secret(&mut m, spec("unifi_console", "url"), "", true).is_err());
    same(&m, &map("url: u\nkey: S3CR3T-apikey-3\n"));
}

#[test]
fn unedited_save_is_identical_for_odd_types() {
    for (kind, src) in [
        (
            "openmeteo",
            "latitude: \"50.4\"\nlongitude: 30.5\ncache: \nunits: kelvin\n",
        ),
        ("search", "provider: [brave, google]\nfocus: \"yes\"\n"),
        ("search", "provider: google\ntarget: _blank\n"),
        (
            "resources",
            "network: \"true\"\ndisk: [/, /boot]\ncpu: true\nrefresh: 3000\n",
        ),
        ("resources", "disk: \"false\"\nnetwork: 5\n"),
        ("datetime", "format: short\nlocale: nl\nother: [1, 2]\n"),
        (
            "datetime",
            "text_size: 9xl\nformat:\n  hour12: \"on\"\n  hourCycle: h23\n",
        ),
        (
            "glances",
            "version: \"4\"\nurl: http://g\npassword: S3CR3T-apikey-1\n",
        ),
        ("kubernetes", "cluster:\nnodes: {}\n"),
        (
            "kubernetes",
            "cluster:\n  show: true\n  extra: {a: 1}\nnodes: [1]\n",
        ),
        ("longhorn", "include: [a, {b: 1}]\nexpanded: false\n"),
        ("stocks", "watchlist: GME\ncolor: false\n"),
        (
            "customapi",
            "url: http://x\nmappings:\n  - field: a\nmethod: DELETE\nlabel: {a: 1}\n",
        ),
        ("logo", "icon:\n"),
        ("openmeteo", "latitude: [1, 2]\nunits: [metric]\n"),
        ("glances", "version: [4]\nunit: {a: b}\ncpu: [true]\n"),
        ("resources", "network: [eth0]\n"),
    ] {
        unedited_save(kind, src);
    }
}

#[test]
fn every_kind_saves_its_docs_example_unchanged() {
    for kind in KNOWN_KINDS {
        let src = match kind {
            "datetime" => "text_size: xl\nlocale: nl\nformat:\n  dateStyle: long\n  timeStyle: long\n  hour12: true\n",
            "greeting" => "text_size: xl\ntext: Greeting Text\n",
            "search" => "provider: custom\nurl: https://e/q=\ntarget: _blank\nsuggestionUrl: https://e/s\nshowSearchSuggestions: true\nfocus: true\n",
            "logo" => "icon: https://x/y.png\n",
            "openmeteo" => "label: Kyiv\nlatitude: 50.449684\nlongitude: 30.525026\ntimezone: Europe/Kiev\nunits: metric\ncache: 5\nformat:\n  maximumFractionDigits: 1\n",
            "openweathermap" | "weatherapi" => "label: Kyiv\nlatitude: 50.449684\nlongitude: 30.525026\nunits: metric\nprovider: openweathermap\napiKey: S3CR3T-apikey-1\ncache: 5\nformat:\n  maximumFractionDigits: 1\n",
            "resources" => "cpu: true\nmemory: true\ndisk: /disk/mount/path\ncputemp: true\ntempmin: 0\ntempmax: 100\nuptime: true\nunits: imperial\nrefresh: 3000\ndiskUnits: bytes\nnetwork: true\nlabel: System\nexpanded: true\n",
            "glances" => "url: http://h:61208\nusername: user\npassword: S3CR3T-apikey-1\nversion: 4\ncpu: true\nmem: true\ncputemp: true\ncpuSensorLabel: Package id\nunit: imperial\nuptime: true\ndisk: [/, /boot]\ndiskUnits: bytes\nexpanded: true\nlabel: MyMachine\n",
            "stocks" => "provider: finnhub\ncolor: true\ncache: 1\nwatchlist:\n  - GME\n  - BRK.A\n",
            "kubernetes" => "cluster:\n  show: true\n  cpu: true\n  memory: true\n  showLabel: true\n  label: cluster\nnodes:\n  show: true\n  cpu: true\n  memory: true\n  showLabel: true\n",
            "longhorn" => "expanded: true\ntotal: true\nlabels: true\nnodes: true\ninclude:\n  - node1\n  - node2\n",
            "unifi_console" => "url: https://u\nsite: Site Name\nusername: user\npassword: S3CR3T-apikey-1\nkey: S3CR3T-apikey-2\n",
            "customapi" => "url: http://c\nicon: mdi-api\nlabel: My API\nhref: https://c\nrefreshInterval: 10000\nusername: u\npassword: S3CR3T-apikey-1\nmethod: GET\nheaders:\n  X-API-Token: t\nmappings:\n  - field: key\n    label: Field 1\n",
            _ => unreachable!(),
        };
        unedited_save(kind, src);
        // Every documented option has a field, except what stays in More fields.
        let more = more_fields(&map(src), info(kind));
        let left: Vec<_> = more.keys().map(|k| k.as_str().unwrap()).collect();
        let expect: &[&str] = if kind == "customapi" {
            &["headers", "mappings"]
        } else {
            &[]
        };
        assert_eq!(left, expect, "{kind}");
    }
}

use homepage_admin::model::layout::Layout;
use homepage_admin::model::ops::*;
use homepage_admin::model::services::{Item, ItemPath, ServicesDoc};
use homepage_admin::yaml::{parse, Mapping, Value};
use std::fs;

fn doc() -> ServicesDoc {
    ServicesDoc::from_value(
        &parse(&fs::read_to_string("tests/fixtures/complex/services.yaml").unwrap()).unwrap(),
    )
    .unwrap()
}
fn layout() -> Layout {
    Layout::from_settings(
        &parse(&fs::read_to_string("tests/fixtures/complex/settings.yaml").unwrap()).unwrap(),
    )
    .unwrap()
}
fn names(items: &[Item]) -> Vec<&str> {
    items.iter().map(|i| i.name()).collect()
}
fn p(s: &str) -> ItemPath {
    ItemPath::parse(s).unwrap()
}

#[test]
fn complex_and_skeleton_round_trip() {
    for path in [
        "tests/fixtures/complex/services.yaml",
        "tests/fixtures/v2.10.0/services.yaml",
    ] {
        let v = parse(&fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(ServicesDoc::from_value(&v).unwrap().to_value(), v, "{path}");
    }
}
#[test]
fn nested_group_parsed() {
    let d = doc();
    assert!(matches!(d.item(&p("1.0")), Some(Item::Group(g)) if g.name == "Network"));
    assert!(matches!(d.item(&p("1.0.0")), Some(Item::Service(s)) if s.name == "Pi-hole"));
}
#[test]
fn null_file_is_empty_doc() {
    assert_eq!(
        ServicesDoc::from_value(&Value::Null).unwrap().groups.len(),
        0
    );
}
#[test]
fn map_at_top_is_shape_error() {
    let e = ServicesDoc::from_value(&parse("Media: []").unwrap()).unwrap_err();
    assert!(
        e.0.contains("services.yaml") && e.0.contains("list"),
        "{}",
        e.0
    );
}
#[test]
fn move_across_groups() {
    let mut d = doc();
    move_item(&mut d, &p("0.0"), &p("1"), 1).unwrap();
    assert_eq!(names(&d.groups[0].items), ["Plex: Movies", "Empty Service"]);
    assert_eq!(names(&d.groups[1].items), ["Network", "Sonarr", "Proxmox"]);
}
#[test]
fn move_into_subgroup_and_within_group() {
    let mut d = doc();
    move_item(&mut d, &p("1.1"), &p("1.0"), 0).unwrap();
    assert!(matches!(d.item(&p("1.0.0")), Some(i) if i.name() == "Proxmox"));
    move_item(&mut d, &p("0.2"), &p("0"), 0).unwrap();
    assert_eq!(
        names(&d.groups[0].items),
        ["Empty Service", "Sonarr", "Plex: Movies"]
    );
}
#[test]
fn illegal_moves_rejected() {
    let mut d = doc();
    assert_eq!(
        move_item(&mut d, &p("0.0"), &p(""), 0),
        Err(OpError::ServiceAtTop)
    );
    assert_eq!(
        move_item(&mut d, &p("1.0"), &p("1.0"), 0),
        Err(OpError::IntoSelf)
    );
    assert_eq!(
        move_item(&mut d, &p("9.9"), &p("0"), 0),
        Err(OpError::NotFound)
    );
}
#[test]
fn effective_order_is_layout_then_rest() {
    let order: Vec<_> = effective_group_order(&doc(), &layout())
        .into_iter()
        .map(|i| doc().groups[i].name.clone())
        .collect();
    assert_eq!(order, ["Infrastructure", "Media", "Empty Group"]);
}
#[test]
fn reorder_keeps_stale_layout_and_adds_missing() {
    let (mut d, mut l) = (doc(), layout());
    reorder_groups(
        &mut d,
        &mut l,
        &[
            "Empty Group".into(),
            "Media".into(),
            "Infrastructure".into(),
        ],
    )
    .unwrap();
    assert_eq!(
        d.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(),
        ["Empty Group", "Media", "Infrastructure"]
    );
    assert_eq!(
        l.names(),
        ["Empty Group", "Media", "Infrastructure", "Gone"]
    );
    assert_eq!(l.get("Empty Group"), Some(&Value::Mapping(Mapping::new())));
    assert_eq!(l.tab("Infrastructure").as_deref(), Some("Ops"));
    assert_eq!(
        reorder_groups(&mut d, &mut l, &["Media".into()]),
        Err(OpError::BadOrder)
    );
}
#[test]
fn layout_list_form_is_preserved() {
    let mut s = parse("layout:\n  - B:\n      style: row\n  - A: {}\n").unwrap();
    let mut l = Layout::from_settings(&s).unwrap();
    l.set_tab("A", Some("T".into()));
    l.write_into(&mut s);
    assert!(s["layout"].is_sequence());
    assert_eq!(
        Layout::from_settings(&s).unwrap().tab("A").as_deref(),
        Some("T")
    );
}
#[test]
fn move_adjusts_for_earlier_sibling() {
    let mut d =
        ServicesDoc::from_value(&parse("- G:\n    - A:\n    - Sub:\n        - B:\n").unwrap())
            .unwrap();
    move_item(&mut d, &p("0.0"), &p("0.1"), 1).unwrap();
    assert!(matches!(d.item(&p("0.0")), Some(Item::Group(g)) if names(&g.items) == ["B", "A"]));
}
#[test]
fn rename_delete_duplicate_add() {
    let (mut d, mut l) = (doc(), layout());
    rename_item(&mut d, &mut l, &p("0"), "Movies & TV").unwrap();
    assert_eq!(l.names(), ["Infrastructure", "Gone", "Movies & TV"]);
    assert_eq!(
        rename_item(&mut d, &mut l, &p("0.0"), "Plex: Movies"),
        Err(OpError::DuplicateName("Plex: Movies".into()))
    );
    assert_eq!(
        rename_item(&mut d, &mut l, &p("0.0"), "  "),
        Err(OpError::BadName)
    );
    let dup = duplicate_service(&mut d, &p("0.0")).unwrap();
    assert_eq!(
        (dup.clone(), d.item(&dup).unwrap().name()),
        (p("0.1"), "Sonarr (copy)")
    );
    let dup2 = duplicate_service(&mut d, &p("0.0")).unwrap();
    assert_eq!(d.item(&dup2).unwrap().name(), "Sonarr (copy 2)");
    delete_item(&mut d, &mut l, &p("1")).unwrap();
    assert!(!l.names().contains(&"Infrastructure".to_string()));
    let g = add_group(&mut d, &p(""), "New").unwrap();
    assert_eq!(
        add_service(&mut d, &g, "Svc").unwrap(),
        ItemPath(vec![g.0[0], 0])
    );
    assert_eq!(add_service(&mut d, &p(""), "X"), Err(OpError::ServiceAtTop));
}
#[test]
fn write_into_leaves_other_settings_untouched() {
    let src = "title: T\nlayout:\n  A:\n    style: row\n    columns: 2\nfiveColumns: true\nhideErrors: true\n";
    let mut s = parse(src).unwrap();
    let mut l = Layout::from_settings(&s).unwrap();
    l.set_tab("A", Some("X".into()));
    l.write_into(&mut s);
    let keys: Vec<_> = s
        .as_mapping()
        .unwrap()
        .keys()
        .map(|k| k.as_str().unwrap().to_string())
        .collect();
    assert_eq!(keys, ["title", "layout", "fiveColumns", "hideErrors"]);
    assert_eq!(s["layout"]["A"]["style"].as_str(), Some("row"));
    assert_eq!(s["layout"]["A"]["columns"].as_i64(), Some(2));
}
#[test]
fn move_rejects_duplicate_name_in_destination() {
    let mut d =
        ServicesDoc::from_value(&parse("- A:\n    - X:\n    - Y:\n- B:\n    - X:\n").unwrap())
            .unwrap();
    let before = d.clone();
    assert_eq!(
        move_item(&mut d, &p("0.0"), &p("1"), 0),
        Err(OpError::DuplicateName("X".into()))
    );
    assert_eq!(d, before);
    move_item(&mut d, &p("0.0"), &p("0"), 1).unwrap();
    assert_eq!(names(&d.groups[0].items), ["Y", "X"]);
    move_item(&mut d, &p("0.0"), &p("1"), 0).unwrap();
    assert_eq!(names(&d.groups[1].items), ["Y", "X"]);
}

#[test]
fn empty_map_service_round_trips_as_map_and_null_stays_null() {
    let v = parse("- G:\n    - A: {}\n    - B:\n").unwrap();
    let d = ServicesDoc::from_value(&v).unwrap();
    assert_eq!(d.to_value(), v);
    let g = v.as_sequence().unwrap()[0].as_mapping().unwrap();
    let items = g.get("G").unwrap().as_sequence().unwrap();
    let a = items[0].as_mapping().unwrap().get("A").unwrap();
    assert_eq!(a, &Value::Mapping(Mapping::new()));
}

#[test]
fn new_and_duplicated_services_are_maps() {
    let mut d = doc();
    let p_new = add_service(&mut d, &p("0"), "Fresh").unwrap();
    let p_dup = duplicate_service(&mut d, &p("0.2")).unwrap(); // Empty Service (null)
    let v = d.to_value();
    let back = ServicesDoc::from_value(&v).unwrap();
    for path in [p_new, p_dup] {
        let Some(Item::Service(s)) = back.item(&path) else {
            panic!("no service at {path}");
        };
        assert!(!s.was_null, "{} came back null", s.name);
    }
    // The original stays null.
    let Some(Item::Service(s)) = back.item(&p("0.2")) else {
        panic!()
    };
    assert!(s.was_null);
}

// ---- model gaps (plan 3, task 5) ----
fn small(src: &str) -> ServicesDoc {
    ServicesDoc::from_value(&parse(src).unwrap()).unwrap()
}

#[test]
fn move_top_level_group_into_later_group_adjusts_index() {
    let mut d = small("- A:\n    - a:\n- B:\n    - b:\n");
    move_item(&mut d, &p("0"), &p("1"), 0).unwrap();
    assert_eq!(d.groups.len(), 1);
    assert_eq!(d.groups[0].name, "B");
    assert_eq!(names(&d.groups[0].items), ["A", "b"]);
}
#[test]
fn move_top_level_group_within_root() {
    let mut d = small("- A:\n- B:\n- C:\n");
    move_item(&mut d, &p("0"), &p(""), 2).unwrap();
    let n: Vec<_> = d.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(n, ["B", "C", "A"]);
}
#[test]
fn move_adjusts_deep_destination_after_earlier_sibling_removed() {
    let mut d = small("- G:\n    - Sub:\n        - x:\n        - Inner:\n            - y:\n");
    move_item(&mut d, &p("0.0.0"), &p("0.0.1"), 0).unwrap();
    let Some(Item::Group(sub)) = d.item(&p("0.0")) else {
        panic!("Sub");
    };
    assert_eq!(names(&sub.items), ["Inner"]);
    let Some(Item::Group(inner)) = d.item(&p("0.0.0")) else {
        panic!("Inner");
    };
    assert_eq!(names(&inner.items), ["x", "y"]);
}
#[test]
fn move_group_into_its_descendant_is_refused_and_changes_nothing() {
    let mut d = small("- G:\n    - Sub:\n        - Inner:\n            - y:\n");
    let before = d.to_value();
    assert_eq!(
        move_item(&mut d, &p("0"), &p("0.0.0"), 0),
        Err(OpError::IntoSelf)
    );
    assert_eq!(
        move_item(&mut d, &p("0.0"), &p("0.0.0"), 0),
        Err(OpError::IntoSelf)
    );
    assert_eq!(d.to_value(), before);
}
#[test]
fn move_to_index_past_the_end_is_clamped() {
    let mut d = small("- A:\n    - a:\n    - b:\n- B:\n    - c:\n");
    move_item(&mut d, &p("0.0"), &p("1"), 99).unwrap();
    assert_eq!(names(&d.groups[1].items), ["c", "a"]);
    move_item(&mut d, &p("1"), &p(""), 99).unwrap();
    assert_eq!(d.groups[1].name, "B");
}
#[test]
fn reorder_with_unknown_duplicate_or_missing_names_is_refused() {
    let src = "- A:\n- B:\n- C:\n";
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    for bad in [
        s(&["A", "B", "Nope"]),
        s(&["A", "B", "B"]),
        s(&["A", "B"]),
        s(&["A", "B", "C", "A"]),
        s(&[]),
    ] {
        let mut d = small(src);
        let mut l = Layout::from_settings(&parse("layout:\n  B: {style: row}\n").unwrap()).unwrap();
        let (dv, ln) = (d.to_value(), l.names());
        assert_eq!(reorder_groups(&mut d, &mut l, &bad), Err(OpError::BadOrder));
        assert_eq!(d.to_value(), dv, "{bad:?}");
        assert_eq!(l.names(), ln, "{bad:?}");
    }
}
#[test]
fn shape_errors_name_the_file_and_the_problem() {
    for (src, want) in [
        ("- A: 5\n", "must contain a list"),
        ("- A:\n    - 5\n", "single"),
        ("- A:\n    - B: [1]\n    - C: x\n", "\"B\""),
        ("- 5\n", "single"),
        ("A: []\n", "must be a list of groups"),
    ] {
        let e = ServicesDoc::from_value(&parse(src).unwrap()).unwrap_err();
        assert!(
            e.0.contains("services.yaml") && e.0.contains(want),
            "{src}: {}",
            e.0
        );
    }
    for src in ["5", "- a", "just text"] {
        let e = Layout::from_settings(&parse(src).unwrap()).unwrap_err();
        assert!(e.0.contains("settings.yaml"), "{}", e.0);
    }
    for src in [
        "layout: 5\n",
        "layout: [x]\n",
        "layout:\n  - A: {}\n    B: {}\n",
        "layout:\n  - {}\n",
        "layout:\n  1: {}\n",
    ] {
        let e = Layout::from_settings(&parse(src).unwrap()).unwrap_err();
        assert!(e.0.contains("layout must be"), "{src}: {}", e.0);
    }
}

// ---- tab model (plan 3, task 1) ----
mod tabs {
    use homepage_admin::model::layout::{tab_slug, Layout};
    use homepage_admin::yaml::{parse, Value};

    fn lay(y: &str) -> Layout {
        Layout::from_settings(&parse(y).unwrap()).unwrap()
    }
    fn roundtrip(l: &Layout, form_src: &str) -> Layout {
        let mut v = parse(form_src).unwrap();
        l.write_into(&mut v);
        Layout::from_settings(&v).unwrap()
    }
    fn write_out(l: &Layout) -> Value {
        let mut v = parse(MAP).unwrap();
        l.write_into(&mut v);
        v
    }
    const MAP: &str = "layout:\n  A: {tab: t1}\n  U: {}\n  B: {tab: t2}\n  C: {tab: t1}\n";
    const LIST: &str = "layout:\n  - A: {tab: t1}\n  - U: {}\n  - B: {tab: t2}\n  - C: {tab: t1}\n";

    #[test]
    fn slug() {
        assert_eq!(tab_slug("My  Apps"), "my-apps");
        assert_eq!(tab_slug("Café/1"), "caf%C3%A9%2F1");
        assert_eq!(tab_slug("a_b.c!~*'()-"), "a_b.c!~*'()-");
    }
    #[test]
    fn tabs_distinct_ordered_with_int_and_stale() {
        let l = lay("layout:\n  A: {tab: Web}\n  B: {tab: 2}\n  C: {tab: Web}\n  Stale: {tab: Old}\n  D: {tab: ''}\n  E: {tab: 1.0}\n  F: {tab: true}\n  G:\n");
        assert_eq!(l.tabs(), ["Web", "2", "Old", "1", "true"]);
        assert_eq!(l.tab("D"), None);
        assert_eq!(l.tab("G"), None);
        assert_eq!(l.tab_users("Web"), ["A", "C"]);
    }
    #[test]
    fn set_tab_same_value_keeps_type() {
        let mut l = lay("layout:\n  A: {tab: 2}\n");
        l.set_tab("A", Some("2".into()));
        let v = l
            .get("A")
            .unwrap()
            .as_mapping()
            .unwrap()
            .get("tab")
            .unwrap();
        assert!(matches!(v, Value::Number(_)));
        l.set_tab("A", Some("x".into()));
        assert_eq!(l.tab("A").as_deref(), Some("x"));
    }
    #[test]
    fn tab_of_fractional_number_is_its_decimal_text() {
        let l = lay("layout:\n  A: {tab: 1.5}\n");
        assert_eq!(l.tab("A").as_deref(), Some("1.5"));
        assert_eq!(l.tabs(), ["1.5"]);
    }
    #[test]
    fn clear_tab_works_on_an_int_tab() {
        let mut l = lay("layout:\n  A: {tab: 2, style: row}\n  B: {tab: 3}\n");
        l.clear_tab("2");
        assert_eq!(l.tab("A"), None);
        assert_eq!(l.tab("B").as_deref(), Some("3"));
        assert!(l
            .get("A")
            .unwrap()
            .as_mapping()
            .unwrap()
            .get("style")
            .is_some());
    }
    #[test]
    fn set_tab_none_on_missing_adds_nothing() {
        let mut l = lay("layout:\n  A: {}\n");
        l.set_tab("Nope", None);
        assert_eq!(l.names(), ["A"]);
    }
    #[test]
    fn rename_and_clear() {
        for src in [MAP, LIST] {
            let mut l = lay(src);
            l.rename_tab("t1", "T9");
            l.rename_tab("T9", "T9");
            let r = roundtrip(&l, src);
            assert_eq!(r.tab("A").as_deref(), Some("T9"));
            assert_eq!(r.tab("C").as_deref(), Some("T9"));
            assert_eq!(r.tab("B").as_deref(), Some("t2"));
            assert_eq!(r.tab("U"), None);
        }
        let mut l = lay("layout:\n  A: {tab: t1, style: row}\n  B: {tab: t2}\n");
        l.clear_tab("t1");
        assert_eq!(l.tab("A"), None);
        assert!(l
            .get("A")
            .unwrap()
            .as_mapping()
            .unwrap()
            .get("style")
            .is_some());
        assert_eq!(l.tab("B").as_deref(), Some("t2"));
        assert_eq!(l.names(), ["A", "B"]);
    }
    #[test]
    fn reorder_keeps_untabbed_slots() {
        for src in [MAP, LIST] {
            let mut l = lay(src);
            l.reorder_tabs(&["t2".into(), "t1".into()]).unwrap();
            assert_eq!(roundtrip(&l, src).names(), ["B", "U", "A", "C"]);
        }
    }
    #[test]
    fn reorder_bad_order_leaves_layout_untouched() {
        for bad in [
            vec!["t1".to_string()],
            vec!["t1".into(), "t2".into(), "t3".into()],
            vec!["t1".into(), "t1".into()],
            vec!["t1".into(), "zz".into()],
        ] {
            let mut l = lay(MAP);
            let before = write_out(&l);
            let e = l.reorder_tabs(&bad).unwrap_err();
            assert!(e.0.contains("tab order"), "{}", e.0);
            assert_eq!(write_out(&l), before, "{bad:?}");
        }
    }
    #[test]
    fn check_names() {
        let l = lay(MAP.replace("t1", "Media").as_str());
        assert_eq!(
            l.check_tab_name("  ", None).unwrap_err(),
            "Give the tab a name."
        );
        let e = l.check_tab_name("media", None).unwrap_err();
        assert!(
            e.contains("too close to the tab \u{201c}Media\u{201d}"),
            "{e}"
        );
        assert_eq!(l.check_tab_name(" Media ", None).unwrap(), "Media");
        assert_eq!(l.check_tab_name("media", Some("Media")).unwrap(), "media");
        assert_eq!(l.check_tab_name("New", None).unwrap(), "New");
    }
    #[test]
    fn rename_onto_stale_name_leaves_one_entry() {
        for src in [
            "layout:\n  A: {}\n  Stale: {tab: x}\n",
            "layout:\n  - A: {}\n  - Stale: {tab: x}\n",
        ] {
            let mut l = lay(src);
            l.rename("A", "Stale");
            assert_eq!(l.names(), ["Stale"]);
        }
    }
    #[test]
    fn permute_among_keeps_values() {
        let mut l = lay("layout:\n  A: {style: row}\n  X: {}\n  B: {style: column, tab: t}\n");
        l.permute_among(&["B".into(), "A".into()]);
        assert_eq!(l.names(), ["B", "X", "A"]);
        let a = l.get("A").unwrap().as_mapping().unwrap();
        assert_eq!(a.get("style").and_then(|v| v.as_str()), Some("row"));
        assert_eq!(l.tab("B").as_deref(), Some("t"));
    }
}

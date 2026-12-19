use homepage_admin::model::bookmarks::*;
use homepage_admin::model::layout::Layout;
use homepage_admin::model::ops::OpError;
use homepage_admin::yaml::parse;
use std::fs;

fn read(p: &str) -> homepage_admin::yaml::Value {
    parse(&fs::read_to_string(p).unwrap()).unwrap()
}
fn user() -> BookmarksDoc {
    BookmarksDoc::from_value(&read("tests/fixtures/user/bookmarks.yaml")).unwrap()
}
fn layout(src: &str) -> Layout {
    Layout::from_settings(&parse(src).unwrap()).unwrap()
}
fn gnames(d: &BookmarksDoc) -> Vec<&str> {
    d.groups.iter().map(|g| g.name.as_str()).collect()
}

#[test]
fn fixture_and_skeleton_round_trip() {
    for p in [
        "tests/fixtures/user/bookmarks.yaml",
        "tests/fixtures/v2.10.0/bookmarks.yaml",
    ] {
        let v = read(p);
        assert_eq!(BookmarksDoc::from_value(&v).unwrap().to_value(), v, "{p}");
    }
    assert_eq!(user().groups.len(), 6);
}

#[test]
fn bookmark_shapes_round_trip() {
    let v = parse("- G:\n    - A:\n        abbr: X\n    - B:\n        - href: h\n        - href: second\n    - C:\n").unwrap();
    let d = BookmarksDoc::from_value(&v).unwrap();
    assert_eq!(
        d.groups[0].items[1].fields.get("href").unwrap().as_str(),
        Some("h")
    );
    assert_eq!(d.groups[0].items[0].shape, BShape::Map);
    assert_eq!(d.groups[0].items[2].shape, BShape::Null);
    assert_eq!(d.to_value(), v);
}

#[test]
fn bad_entry_is_shape_error() {
    let v = parse("- G:\n    - A:\n        - x\n").unwrap();
    let e = BookmarksDoc::from_value(&v).unwrap_err().to_string();
    assert!(
        e.contains("bookmarks.yaml") && e.contains("A") && e.contains("G"),
        "{e}"
    );
}

#[test]
fn effective_order_layout_first() {
    let d = user();
    let l = layout("layout:\n  Developer: {}\n  Local Lan: {}\n");
    assert_eq!(bm_effective_order(&d, &l), vec![3, 0, 1, 2, 4, 5]);
}

#[test]
fn reorder_never_adds_layout_entries() {
    let mut d = user();
    let mut l = layout(
        "layout:\n  Core Network Services: {}\n  Developer: {}\n  Arr Stack: {}\n  Local Lan: {}\n",
    );
    let order: Vec<String> = [
        "Local Lan",
        "Developer",
        "Projects",
        "Cloud Hosting",
        "Social & News",
        "Video Entertainment",
    ]
    .map(String::from)
    .to_vec();
    bm_reorder_groups(&mut d, &mut l, &order).unwrap();
    assert_eq!(
        l.names(),
        [
            "Core Network Services",
            "Local Lan",
            "Arr Stack",
            "Developer"
        ]
    );
    assert_eq!(
        gnames(&d),
        order.iter().map(String::as_str).collect::<Vec<_>>()
    );
    let bad = vec!["Local Lan".to_string()];
    assert_eq!(
        bm_reorder_groups(&mut d, &mut l, &bad),
        Err(OpError::BadOrder)
    );
}

#[test]
fn move_rename_duplicate_delete() {
    let mut d = user();
    let l = layout("layout:\n  Developer: {}\n");
    // move Router (0,0) into Developer at index 1
    bm_move(&mut d, (0, 0), 3, 1).unwrap();
    assert_eq!(d.groups[3].items[1].name, "Router");
    assert_eq!(d.groups[0].items.len(), 1);
    // same name in the destination
    let n = bm_add(&mut d, 0, "Router").unwrap();
    assert_eq!(n, (0, 1));
    assert_eq!(
        bm_move(&mut d, (0, 1), 3, 0),
        Err(OpError::DuplicateName("Router".into()))
    );
    // reorder inside a group, clamped
    bm_move(&mut d, (3, 0), 3, 99).unwrap();
    assert_eq!(d.groups[3].items.last().unwrap().name, "Github");
    // duplicate
    let p = bm_duplicate(&mut d, (0, 0)).unwrap();
    assert_eq!(d.groups[0].items[p.1].name, "NAS (copy)");
    let p = bm_duplicate(&mut d, (0, 0)).unwrap();
    assert_eq!(d.groups[0].items[p.1].name, "NAS (copy 2)");
    // names
    assert_eq!(bm_add(&mut d, 0, "  "), Err(OpError::BadName));
    assert_eq!(
        bm_add_group(&mut d, "Local Lan"),
        Err(OpError::DuplicateName("Local Lan".into()))
    );
    assert_eq!(
        bm_rename(&mut d, (0, 0), "Router"),
        Err(OpError::DuplicateName("Router".into()))
    );
    bm_rename(&mut d, (0, 0), " Box ").unwrap();
    assert_eq!(d.groups[0].items[0].name, "Box");
    bm_rename_group(&mut d, 3, "Dev").unwrap();
    assert_eq!(bm_rename_group(&mut d, 3, ""), Err(OpError::BadName));
    // delete group leaves layout alone
    bm_delete_group(&mut d, 3).unwrap();
    bm_delete(&mut d, (0, 0)).unwrap();
    assert_eq!(bm_delete(&mut d, (9, 0)), Err(OpError::NotFound));
    assert_eq!(l.names(), ["Developer"]);
}

#[test]
fn empty_list_entry_round_trips() {
    let v = parse("- G:\n    - A: []\n").unwrap();
    let mut d = BookmarksDoc::from_value(&v).unwrap();
    assert_eq!(d.groups[0].items[0].shape, BShape::EmptyList);
    assert_eq!(d.to_value(), v);
    d.groups[0].items[0]
        .fields
        .insert("href".into(), "h".into());
    assert_eq!(
        d.to_value(),
        parse("- G:\n    - A:\n        - href: h\n").unwrap()
    );
}

#[test]
fn null_entry_with_fields_becomes_list() {
    let v = parse("- G:\n    - A:\n").unwrap();
    let mut d = BookmarksDoc::from_value(&v).unwrap();
    assert_eq!(d.to_value(), v);
    d.groups[0].items[0]
        .fields
        .insert("href".into(), "h".into());
    assert_eq!(
        d.to_value(),
        parse("- G:\n    - A:\n        - href: h\n").unwrap()
    );
}

fn items_of(d: &BookmarksDoc, g: usize) -> Vec<&str> {
    d.groups[g].items.iter().map(|b| b.name.as_str()).collect()
}

#[test]
fn bm_move_within_one_group_and_into_an_empty_group() {
    let mut d =
        BookmarksDoc::from_value(&parse("- G:\n    - A:\n    - B:\n    - C:\n- E:\n").unwrap())
            .unwrap();
    bm_move(&mut d, (0, 0), 0, 2).unwrap();
    assert_eq!(items_of(&d, 0), ["B", "C", "A"]);
    bm_move(&mut d, (0, 2), 0, 0).unwrap();
    assert_eq!(items_of(&d, 0), ["A", "B", "C"]);
    bm_move(&mut d, (0, 1), 1, 0).unwrap();
    assert_eq!(items_of(&d, 0), ["A", "C"]);
    assert_eq!(items_of(&d, 1), ["B"]);
    bm_move(&mut d, (0, 0), 1, 7).unwrap();
    assert_eq!(items_of(&d, 1), ["B", "A"]);
}

#[test]
fn failed_bm_reorder_leaves_doc_and_layout_unchanged() {
    let mut d = user();
    let mut l = layout("layout:\n  Developer: {style: row}\n  Local Lan: {}\n");
    let (dv, lv) = (d.to_value(), {
        let mut v = parse("layout: {}\n").unwrap();
        l.write_into(&mut v);
        v
    });
    let names: Vec<String> = gnames(&d).iter().map(|s| s.to_string()).collect();
    let mut dup = names.clone();
    dup[1] = dup[0].clone();
    let mut unknown = names.clone();
    unknown[0] = "Nope".into();
    for bad in [names[1..].to_vec(), dup, unknown] {
        assert_eq!(
            bm_reorder_groups(&mut d, &mut l, &bad),
            Err(OpError::BadOrder)
        );
        assert_eq!(d.to_value(), dv);
        let mut v = parse("layout: {}\n").unwrap();
        l.write_into(&mut v);
        assert_eq!(v, lv);
    }
}

#[test]
fn null_group_value_is_an_empty_list_on_save() {
    let d = BookmarksDoc::from_value(&parse("- G:\n- H:\n    - A:\n").unwrap()).unwrap();
    assert!(d.groups[0].items.is_empty());
    assert_eq!(d.to_value(), parse("- G: []\n- H:\n    - A:\n").unwrap());
}

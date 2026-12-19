//! Pure model of `bookmarks.yaml`: groups of bookmarks, each written back in
//! the shape it was read in.

use super::layout::Layout;
use super::ops::{clean_name, copy_name, OpError};
use super::ShapeError;
use crate::yaml::{Mapping, Value};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq)]
pub struct BookmarksDoc {
    pub groups: Vec<BGroup>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BGroup {
    pub name: String,
    pub items: Vec<Bookmark>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bookmark {
    pub name: String,
    pub fields: Mapping,
    pub shape: BShape,
}

/// How a bookmark is stored. Homepage reads `entries[name][0]`.
#[derive(Clone, Debug, PartialEq)]
pub enum BShape {
    /// `Name: [ {fields}, ...rest ]`; `rest` is kept untouched.
    List { rest: Vec<Value> },
    /// `Name: {fields}`
    Map,
    /// `Name: []`; written as a one-item list once any field is set.
    EmptyList,
    /// `Name:`
    Null,
}

fn single_entry(v: &Value) -> Option<(&str, &Value)> {
    let m = v.as_mapping()?;
    if m.len() != 1 {
        return None;
    }
    let (k, v) = m.iter().next()?;
    Some((k.as_str()?, v))
}

fn parse_bookmark(name: &str, val: &Value, group: &str) -> Result<Bookmark, ShapeError> {
    let bad = || {
        ShapeError(format!(
            "bookmarks.yaml: \"{name}\" in group \"{group}\" must be a list whose first item is a map of fields"
        ))
    };
    let (fields, shape) = match val {
        Value::Null => (Mapping::new(), BShape::Null),
        Value::Mapping(m) => (m.clone(), BShape::Map),
        Value::Sequence(s) if s.is_empty() => (Mapping::new(), BShape::EmptyList),
        Value::Sequence(s) => {
            let first = s.first().and_then(Value::as_mapping).ok_or_else(bad)?;
            (
                first.clone(),
                BShape::List {
                    rest: s[1..].to_vec(),
                },
            )
        }
        _ => return Err(bad()),
    };
    Ok(Bookmark {
        name: name.to_string(),
        fields,
        shape,
    })
}

fn bookmark_to_value(b: &Bookmark) -> Value {
    let v = match &b.shape {
        BShape::Null if b.fields.is_empty() => Value::Null,
        BShape::EmptyList if b.fields.is_empty() => Value::Sequence(Vec::new()),
        // Homepage reads `entries[name][0]`, so a Null or empty-list entry
        // that gains fields becomes a one-item list.
        BShape::Null | BShape::EmptyList => Value::Sequence(vec![Value::Mapping(b.fields.clone())]),
        BShape::Map => Value::Mapping(b.fields.clone()),
        BShape::List { rest } => {
            let mut seq = vec![Value::Mapping(b.fields.clone())];
            seq.extend(rest.iter().cloned());
            Value::Sequence(seq)
        }
    };
    let mut m = Mapping::new();
    m.insert(Value::String(b.name.clone()), v);
    Value::Mapping(m)
}

impl BookmarksDoc {
    pub fn from_value(v: &Value) -> Result<BookmarksDoc, ShapeError> {
        let seq = match v {
            Value::Null => return Ok(BookmarksDoc { groups: Vec::new() }),
            Value::Sequence(s) => s,
            _ => return Err(ShapeError("bookmarks.yaml must be a list of groups".into())),
        };
        let groups = seq
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let (name, val) = single_entry(e).ok_or_else(|| {
                    ShapeError(format!(
                        "bookmarks.yaml: entry {} must be a single \"Group: …\" entry",
                        i + 1
                    ))
                })?;
                let items = match val {
                    Value::Null => Vec::new(),
                    Value::Sequence(s) => s
                        .iter()
                        .enumerate()
                        .map(|(j, b)| {
                            let (bn, bv) = single_entry(b).ok_or_else(|| {
                                ShapeError(format!(
                                    "bookmarks.yaml: entry {} in group \"{name}\" must be a single \"Name: …\" entry",
                                    j + 1
                                ))
                            })?;
                            parse_bookmark(bn, bv, name)
                        })
                        .collect::<Result<Vec<_>, ShapeError>>()?,
                    _ => {
                        return Err(ShapeError(format!(
                            "bookmarks.yaml: group \"{name}\" must contain a list"
                        )))
                    }
                };
                Ok(BGroup {
                    name: name.to_string(),
                    items,
                })
            })
            .collect::<Result<Vec<_>, ShapeError>>()?;
        Ok(BookmarksDoc { groups })
    }

    pub fn to_value(&self) -> Value {
        Value::Sequence(
            self.groups
                .iter()
                .map(|g| {
                    let mut m = Mapping::new();
                    m.insert(
                        Value::String(g.name.clone()),
                        Value::Sequence(g.items.iter().map(bookmark_to_value).collect()),
                    );
                    Value::Mapping(m)
                })
                .collect(),
        )
    }
}

/// Indices into `doc.groups`: layout order first, then the rest in file order.
pub fn bm_effective_order(doc: &BookmarksDoc, layout: &Layout) -> Vec<usize> {
    let mut out = Vec::new();
    for name in layout.names() {
        if let Some(i) = doc.groups.iter().position(|g| g.name == name) {
            if !out.contains(&i) {
                out.push(i);
            }
        }
    }
    for i in 0..doc.groups.len() {
        if !out.contains(&i) {
            out.push(i);
        }
    }
    out
}

fn item_ref(doc: &BookmarksDoc, (g, i): (usize, usize)) -> Result<&Bookmark, OpError> {
    doc.groups
        .get(g)
        .and_then(|g| g.items.get(i))
        .ok_or(OpError::NotFound)
}

pub fn bm_move(
    doc: &mut BookmarksDoc,
    from: (usize, usize),
    to_group: usize,
    to_index: usize,
) -> Result<(), OpError> {
    let name = item_ref(doc, from)?.name.clone();
    let dest = doc.groups.get(to_group).ok_or(OpError::NotFound)?;
    if from.0 != to_group && dest.items.iter().any(|b| b.name == name) {
        return Err(OpError::DuplicateName(name));
    }
    let b = doc.groups[from.0].items.remove(from.1);
    let list = &mut doc.groups[to_group].items;
    list.insert(to_index.min(list.len()), b);
    Ok(())
}

pub fn bm_reorder_groups(
    doc: &mut BookmarksDoc,
    layout: &mut Layout,
    order: &[String],
) -> Result<(), OpError> {
    let unique: HashSet<&String> = order.iter().collect();
    let current: HashSet<&String> = doc.groups.iter().map(|g| &g.name).collect();
    if order.len() != doc.groups.len() || unique.len() != order.len() || unique != current {
        return Err(OpError::BadOrder);
    }
    let mut old = std::mem::take(&mut doc.groups);
    for name in order {
        let i = old
            .iter()
            .position(|g| &g.name == name)
            .ok_or(OpError::BadOrder)?;
        doc.groups.push(old.remove(i));
    }
    layout.permute_among(order);
    Ok(())
}

pub fn bm_add_group(doc: &mut BookmarksDoc, name: &str) -> Result<usize, OpError> {
    let name = clean_name(name)?;
    if doc.groups.iter().any(|g| g.name == name) {
        return Err(OpError::DuplicateName(name.to_string()));
    }
    doc.groups.push(BGroup {
        name: name.to_string(),
        items: Vec::new(),
    });
    Ok(doc.groups.len() - 1)
}

pub fn bm_add(doc: &mut BookmarksDoc, group: usize, name: &str) -> Result<(usize, usize), OpError> {
    let name = clean_name(name)?;
    let g = doc.groups.get_mut(group).ok_or(OpError::NotFound)?;
    if g.items.iter().any(|b| b.name == name) {
        return Err(OpError::DuplicateName(name.to_string()));
    }
    g.items.push(Bookmark {
        name: name.to_string(),
        fields: Mapping::new(),
        shape: BShape::List { rest: Vec::new() },
    });
    Ok((group, g.items.len() - 1))
}

pub fn bm_duplicate(
    doc: &mut BookmarksDoc,
    (g, i): (usize, usize),
) -> Result<(usize, usize), OpError> {
    let orig = item_ref(doc, (g, i))?.clone();
    let taken: Vec<String> = doc.groups[g].items.iter().map(|b| b.name.clone()).collect();
    let copy = Bookmark {
        name: copy_name(&orig.name, &taken),
        ..orig
    };
    doc.groups[g].items.insert(i + 1, copy);
    Ok((g, i + 1))
}

pub fn bm_delete_group(doc: &mut BookmarksDoc, g: usize) -> Result<(), OpError> {
    if g >= doc.groups.len() {
        return Err(OpError::NotFound);
    }
    doc.groups.remove(g);
    Ok(())
}

pub fn bm_delete(doc: &mut BookmarksDoc, (g, i): (usize, usize)) -> Result<(), OpError> {
    item_ref(doc, (g, i))?;
    doc.groups[g].items.remove(i);
    Ok(())
}

pub fn bm_rename_group(doc: &mut BookmarksDoc, g: usize, new: &str) -> Result<(), OpError> {
    let new = clean_name(new)?;
    if g >= doc.groups.len() {
        return Err(OpError::NotFound);
    }
    if doc
        .groups
        .iter()
        .enumerate()
        .any(|(j, x)| j != g && x.name == new)
    {
        return Err(OpError::DuplicateName(new.to_string()));
    }
    doc.groups[g].name = new.to_string();
    Ok(())
}

pub fn bm_rename(doc: &mut BookmarksDoc, (g, i): (usize, usize), new: &str) -> Result<(), OpError> {
    let new = clean_name(new)?;
    item_ref(doc, (g, i))?;
    let items = &mut doc.groups[g].items;
    if items
        .iter()
        .enumerate()
        .any(|(j, b)| j != i && b.name == new)
    {
        return Err(OpError::DuplicateName(new.to_string()));
    }
    items[i].name = new.to_string();
    Ok(())
}

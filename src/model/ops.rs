use super::layout::Layout;
use super::services::{Group, Item, ItemPath, Service, ServicesDoc};
use crate::yaml::{Mapping, Value};
use std::collections::HashSet;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum OpError {
    NotFound,
    ServiceAtTop,
    IntoSelf,
    DuplicateName(String),
    BadName,
    BadOrder,
}

impl fmt::Display for OpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpError::NotFound => f.write_str("item not found"),
            OpError::ServiceAtTop => f.write_str("services must live inside a group"),
            OpError::IntoSelf => f.write_str("cannot move a group into itself"),
            OpError::DuplicateName(n) => write!(f, "\"{n}\" already exists here"),
            OpError::BadName => f.write_str("name must not be empty"),
            OpError::BadOrder => f.write_str("order must list every group exactly once"),
        }
    }
}

impl std::error::Error for OpError {}

pub(crate) fn clean_name(name: &str) -> Result<&str, OpError> {
    let n = name.trim();
    if n.is_empty() {
        Err(OpError::BadName)
    } else {
        Ok(n)
    }
}

/// "Name (copy)", then "Name (copy 2)" … the first not in `taken`.
pub(crate) fn copy_name(orig: &str, taken: &[String]) -> String {
    let mut name = format!("{orig} (copy)");
    let mut n = 2;
    while taken.contains(&name) {
        name = format!("{orig} (copy {n})");
        n += 1;
    }
    name
}

fn parent_of(path: &ItemPath) -> ItemPath {
    let mut v = path.0.clone();
    v.pop();
    ItemPath(v)
}

/// Names of the siblings in the list that `parent` owns (groups for the root).
fn sibling_names(doc: &ServicesDoc, parent: &ItemPath) -> Result<Vec<String>, OpError> {
    if parent.0.is_empty() {
        return Ok(doc.groups.iter().map(|g| g.name.clone()).collect());
    }
    let items = match parent.0.len() {
        1 => &doc.groups.get(parent.0[0]).ok_or(OpError::NotFound)?.items,
        _ => match doc.item(parent) {
            Some(Item::Group(g)) => &g.items,
            _ => return Err(OpError::NotFound),
        },
    };
    Ok(items.iter().map(|i| i.name().to_string()).collect())
}

fn exists(doc: &ServicesDoc, path: &ItemPath) -> bool {
    match path.0.len() {
        0 => false,
        1 => path.0[0] < doc.groups.len(),
        _ => doc.item(path).is_some(),
    }
}

fn is_service(doc: &ServicesDoc, path: &ItemPath) -> bool {
    matches!(doc.item(path), Some(Item::Service(_)))
}

pub fn move_item(
    doc: &mut ServicesDoc,
    from: &ItemPath,
    to_parent: &ItemPath,
    to_index: usize,
) -> Result<(), OpError> {
    if !exists(doc, from) {
        return Err(OpError::NotFound);
    }
    if to_parent.0.starts_with(&from.0) {
        return Err(OpError::IntoSelf);
    }
    if to_parent.0.is_empty() {
        if is_service(doc, from) {
            return Err(OpError::ServiceAtTop);
        }
    } else if doc.children_mut(to_parent).is_none() {
        return Err(OpError::NotFound);
    }

    if parent_of(from) != *to_parent {
        let name = match from.0.len() {
            1 => doc.groups[from.0[0]].name.clone(),
            _ => doc.item(from).ok_or(OpError::NotFound)?.name().to_string(),
        };
        if sibling_names(doc, to_parent)?.contains(&name) {
            return Err(OpError::DuplicateName(name));
        }
    }

    // Removing the source shifts later siblings along the destination path.
    let n = from.0.len() - 1;
    let mut dest = to_parent.clone();
    if dest.0.len() > n && dest.0[..n] == from.0[..n] && from.0[n] < dest.0[n] {
        dest.0[n] -= 1;
    }

    let item = if n == 0 {
        Item::Group(doc.groups.remove(from.0[0]))
    } else {
        doc.children_mut(&parent_of(from))
            .ok_or(OpError::NotFound)?
            .remove(from.0[n])
    };

    if dest.0.is_empty() {
        let Item::Group(g) = item else {
            return Err(OpError::ServiceAtTop);
        };
        let i = to_index.min(doc.groups.len());
        doc.groups.insert(i, g);
    } else {
        let list = doc.children_mut(&dest).ok_or(OpError::NotFound)?;
        let i = to_index.min(list.len());
        list.insert(i, item);
    }
    Ok(())
}

pub fn reorder_groups(
    doc: &mut ServicesDoc,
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

    let previous: Vec<(String, Value)> = layout
        .names()
        .into_iter()
        .map(|n| {
            let v = layout.get(&n).cloned().unwrap_or(Value::Null);
            (n, v)
        })
        .collect();
    for (n, _) in &previous {
        layout.remove(n);
    }
    for name in order {
        let v = previous
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| Value::Mapping(Mapping::new()));
        layout.set(name, v);
    }
    for (n, v) in &previous {
        if !unique.contains(n) {
            layout.set(n, v.clone());
        }
    }
    Ok(())
}

/// Indices into `doc.groups`: layout order first, then the rest in file order.
pub fn effective_group_order(doc: &ServicesDoc, layout: &Layout) -> Vec<usize> {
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

fn add_item(
    doc: &mut ServicesDoc,
    parent: &ItemPath,
    name: &str,
    group: bool,
) -> Result<ItemPath, OpError> {
    let name = clean_name(name)?;
    if parent.0.is_empty() && !group {
        return Err(OpError::ServiceAtTop);
    }
    if sibling_names(doc, parent)?.iter().any(|n| n == name) {
        return Err(OpError::DuplicateName(name.to_string()));
    }
    let new_group = Group {
        name: name.to_string(),
        items: Vec::new(),
    };
    if parent.0.is_empty() {
        doc.groups.push(new_group);
        return Ok(ItemPath(vec![doc.groups.len() - 1]));
    }
    let list = doc.children_mut(parent).ok_or(OpError::NotFound)?;
    list.push(if group {
        Item::Group(new_group)
    } else {
        Item::Service(Service {
            name: name.to_string(),
            fields: Mapping::new(),
            was_null: false,
        })
    });
    let mut p = parent.0.clone();
    p.push(list.len() - 1);
    Ok(ItemPath(p))
}

pub fn add_service(
    doc: &mut ServicesDoc,
    parent: &ItemPath,
    name: &str,
) -> Result<ItemPath, OpError> {
    add_item(doc, parent, name, false)
}

pub fn add_group(
    doc: &mut ServicesDoc,
    parent: &ItemPath,
    name: &str,
) -> Result<ItemPath, OpError> {
    add_item(doc, parent, name, true)
}

pub fn delete_item(
    doc: &mut ServicesDoc,
    layout: &mut Layout,
    path: &ItemPath,
) -> Result<(), OpError> {
    if !exists(doc, path) {
        return Err(OpError::NotFound);
    }
    if path.0.len() == 1 {
        let g = doc.groups.remove(path.0[0]);
        layout.remove(&g.name);
    } else {
        let last = *path.0.last().ok_or(OpError::NotFound)?;
        doc.children_mut(&parent_of(path))
            .ok_or(OpError::NotFound)?
            .remove(last);
    }
    Ok(())
}

pub fn duplicate_service(doc: &mut ServicesDoc, path: &ItemPath) -> Result<ItemPath, OpError> {
    let Some(Item::Service(orig)) = doc.item(path) else {
        return Err(OpError::NotFound);
    };
    let orig = orig.clone();
    let parent = parent_of(path);
    let taken = sibling_names(doc, &parent)?;
    let name = copy_name(&orig.name, &taken);
    let idx = *path.0.last().ok_or(OpError::NotFound)? + 1;
    doc.children_mut(&parent).ok_or(OpError::NotFound)?.insert(
        idx,
        Item::Service(Service {
            name,
            fields: orig.fields,
            was_null: false,
        }),
    );
    let mut p = parent.0;
    p.push(idx);
    Ok(ItemPath(p))
}

pub fn rename_item(
    doc: &mut ServicesDoc,
    layout: &mut Layout,
    path: &ItemPath,
    new: &str,
) -> Result<(), OpError> {
    let new = clean_name(new)?;
    if !exists(doc, path) {
        return Err(OpError::NotFound);
    }
    let last = *path.0.last().ok_or(OpError::NotFound)?;
    let siblings = sibling_names(doc, &parent_of(path))?;
    if siblings
        .iter()
        .enumerate()
        .any(|(i, n)| i != last && n == new)
    {
        return Err(OpError::DuplicateName(new.to_string()));
    }
    if path.0.len() == 1 {
        let g = &mut doc.groups[last];
        layout.rename(&g.name, new);
        g.name = new.to_string();
    } else {
        match doc.item_mut(path).ok_or(OpError::NotFound)? {
            Item::Service(s) => s.name = new.to_string(),
            Item::Group(g) => g.name = new.to_string(),
        }
    }
    Ok(())
}

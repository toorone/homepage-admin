use super::ShapeError;
use crate::yaml::{Mapping, Value};
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub struct ServicesDoc {
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Service(Service),
    Group(Group),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Service {
    pub name: String,
    pub fields: Mapping,
    /// Stored as `Name:` (null). Kept as null only while `fields` stays empty;
    /// Homepage v2.10.0 skips null service entries, so we never create one.
    pub was_null: bool,
}

impl Item {
    pub fn name(&self) -> &str {
        match self {
            Item::Service(s) => &s.name,
            Item::Group(g) => &g.name,
        }
    }
}

/// Position of an item: `[group, item, item, ...]`. Empty means the root.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ItemPath(pub Vec<usize>);

impl ItemPath {
    /// Parse `"0.2.1"`; `""` is the root.
    pub fn parse(s: &str) -> Option<ItemPath> {
        if s.is_empty() {
            return Some(ItemPath(Vec::new()));
        }
        s.split('.')
            .map(|p| {
                if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                    None
                } else {
                    p.parse::<usize>().ok()
                }
            })
            .collect::<Option<Vec<_>>>()
            .map(ItemPath)
    }
}

impl fmt::Display for ItemPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, n) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(".")?;
            }
            write!(f, "{n}")?;
        }
        Ok(())
    }
}

fn single_entry(v: &Value) -> Option<(&str, &Value)> {
    let m = v.as_mapping()?;
    if m.len() != 1 {
        return None;
    }
    let (k, v) = m.iter().next()?;
    Some((k.as_str()?, v))
}

fn parse_items(v: &Value, trail: &str) -> Result<Vec<Item>, ShapeError> {
    let seq = match v {
        Value::Null => return Ok(Vec::new()),
        Value::Sequence(s) => s,
        _ => {
            return Err(ShapeError(format!(
                "services.yaml: {trail} must contain a list"
            )))
        }
    };
    seq.iter()
        .enumerate()
        .map(|(i, e)| {
            let (name, val) = single_entry(e).ok_or_else(|| {
                ShapeError(format!(
                    "services.yaml: entry {} in {trail} must be a single \"Name: …\" entry",
                    i + 1
                ))
            })?;
            match val {
                Value::Sequence(_) => Ok(Item::Group(Group {
                    name: name.to_string(),
                    items: parse_items(val, &format!("{trail} > \"{name}\""))?,
                })),
                Value::Null => Ok(Item::Service(Service { name: name.to_string(), fields: Mapping::new(), was_null: true })),
                Value::Mapping(m) => Ok(Item::Service(Service { name: name.to_string(), fields: m.clone(), was_null: false })),
                _ => Err(ShapeError(format!(
                    "services.yaml: \"{name}\" in {trail} must be a service (a map) or a group (a list)"
                ))),
            }
        })
        .collect()
}

fn item_to_value(item: &Item) -> Value {
    let mut m = Mapping::new();
    match item {
        Item::Service(s) => {
            let v = if s.fields.is_empty() && s.was_null {
                Value::Null
            } else {
                Value::Mapping(s.fields.clone())
            };
            m.insert(Value::String(s.name.clone()), v);
        }
        Item::Group(g) => {
            m.insert(Value::String(g.name.clone()), items_to_value(&g.items));
        }
    }
    Value::Mapping(m)
}

fn items_to_value(items: &[Item]) -> Value {
    Value::Sequence(items.iter().map(item_to_value).collect())
}

impl ServicesDoc {
    pub fn from_value(v: &Value) -> Result<ServicesDoc, ShapeError> {
        let seq = match v {
            Value::Null => return Ok(ServicesDoc { groups: Vec::new() }),
            Value::Sequence(s) => s,
            _ => return Err(ShapeError("services.yaml must be a list of groups".into())),
        };
        let groups = seq
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let (name, val) = single_entry(e).ok_or_else(|| {
                    ShapeError(format!(
                        "services.yaml: entry {} must be a single \"Group: …\" entry",
                        i + 1
                    ))
                })?;
                Ok(Group {
                    name: name.to_string(),
                    items: parse_items(val, &format!("group \"{name}\""))?,
                })
            })
            .collect::<Result<Vec<_>, ShapeError>>()?;
        Ok(ServicesDoc { groups })
    }

    pub fn to_value(&self) -> Value {
        Value::Sequence(
            self.groups
                .iter()
                .map(|g| item_to_value(&Item::Group(g.clone())))
                .collect(),
        )
    }

    /// Item at `path`. Top-level groups live in `groups`, not in an item
    /// list, so a one-element path returns `None`; index `doc.groups[i]` directly.
    pub fn item(&self, path: &ItemPath) -> Option<&Item> {
        let (&first, rest) = path.0.split_first()?;
        let (&last, mid) = rest.split_last()?;
        let mut items = &self.groups.get(first)?.items;
        for &i in mid {
            match items.get(i)? {
                Item::Group(g) => items = &g.items,
                Item::Service(_) => return None,
            }
        }
        items.get(last)
    }

    pub fn item_mut(&mut self, path: &ItemPath) -> Option<&mut Item> {
        let (&first, rest) = path.0.split_first()?;
        let (&last, mid) = rest.split_last()?;
        let mut items = &mut self.groups.get_mut(first)?.items;
        for &i in mid {
            match items.get_mut(i)? {
                Item::Group(g) => items = &mut g.items,
                Item::Service(_) => return None,
            }
        }
        items.get_mut(last)
    }

    /// Item list of the group at `parent`. The root has no item list: `None`.
    pub fn children_mut(&mut self, parent: &ItemPath) -> Option<&mut Vec<Item>> {
        match parent.0.len() {
            0 => None,
            1 => Some(&mut self.groups.get_mut(parent.0[0])?.items),
            _ => match self.item_mut(parent)? {
                Item::Group(g) => Some(&mut g.items),
                Item::Service(_) => None,
            },
        }
    }
}

//! Pure model of `widgets.yaml`: an ordered list of info widgets, each a
//! single `kind: options` entry. Order is data; duplicates are allowed.

use super::ops::OpError;
use super::ShapeError;
use crate::yaml::{Mapping, Value};

/// Widget types Homepage v2.10.0 can render: the keys of `widgetMappings` in
/// `src/components/widgets/widget.jsx`, which are the `type` names the docs in
/// `docs/widgets/info/` use.
pub const KNOWN_KINDS: [&str; 14] = [
    "customapi",
    "datetime",
    "glances",
    "greeting",
    "kubernetes",
    "logo",
    "longhorn",
    "openmeteo",
    "openweathermap",
    "resources",
    "search",
    "stocks",
    "unifi_console",
    "weatherapi",
];

#[derive(Clone, Debug, PartialEq)]
pub struct WidgetsDoc {
    pub items: Vec<InfoWidget>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InfoWidget {
    pub kind: String,
    pub options: Mapping,
    /// Written as `kind:` (no value) while it has no options.
    pub was_null: bool,
}

impl WidgetsDoc {
    pub fn from_value(v: &Value) -> Result<WidgetsDoc, ShapeError> {
        let seq = match v {
            Value::Null => return Ok(WidgetsDoc { items: Vec::new() }),
            Value::Sequence(s) => s,
            _ => return Err(ShapeError("widgets.yaml must be a list of widgets".into())),
        };
        let items = seq
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let pos = i + 1;
                let bad = || {
                    ShapeError(format!(
                        "widgets.yaml: entry {pos} must be a single \"widget: …\" entry"
                    ))
                };
                let m = e.as_mapping().filter(|m| m.len() == 1).ok_or_else(bad)?;
                let (k, val) = m.iter().next().ok_or_else(bad)?;
                let kind = k.as_str().ok_or_else(bad)?.to_string();
                let (options, was_null) = match val {
                    Value::Null => (Mapping::new(), true),
                    Value::Mapping(o) => (o.clone(), false),
                    _ => {
                        return Err(ShapeError(format!(
                            "widgets.yaml: the options of entry {pos} (\"{kind}\") must be a map"
                        )))
                    }
                };
                Ok(InfoWidget {
                    kind,
                    options,
                    was_null,
                })
            })
            .collect::<Result<Vec<_>, ShapeError>>()?;
        Ok(WidgetsDoc { items })
    }

    pub fn to_value(&self) -> Value {
        Value::Sequence(
            self.items
                .iter()
                .map(|w| {
                    let v = if w.was_null && w.options.is_empty() {
                        Value::Null
                    } else {
                        Value::Mapping(w.options.clone())
                    };
                    let mut m = Mapping::new();
                    m.insert(Value::String(w.kind.clone()), v);
                    Value::Mapping(m)
                })
                .collect(),
        )
    }

    /// Moves the widget at `from` so it ends up at `to` in the new order.
    pub fn move_to(&mut self, from: usize, to: usize) -> Result<(), OpError> {
        if from >= self.items.len() || to >= self.items.len() {
            return Err(OpError::NotFound);
        }
        let w = self.items.remove(from);
        self.items.insert(to, w);
        Ok(())
    }

    /// Appends `kind` with no options (`- kind: {}`); returns its index.
    pub fn add(&mut self, kind: &str) -> usize {
        self.items.push(InfoWidget {
            kind: kind.to_string(),
            options: Mapping::new(),
            was_null: false,
        });
        self.items.len() - 1
    }

    /// Inserts a copy right after `i`; returns the copy's index.
    pub fn duplicate(&mut self, i: usize) -> Result<usize, OpError> {
        let w = self.items.get(i).ok_or(OpError::NotFound)?.clone();
        self.items.insert(i + 1, w);
        Ok(i + 1)
    }

    pub fn delete(&mut self, i: usize) -> Result<(), OpError> {
        if i >= self.items.len() {
            return Err(OpError::NotFound);
        }
        self.items.remove(i);
        Ok(())
    }
}

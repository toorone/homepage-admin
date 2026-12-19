use super::ShapeError;
use crate::yaml::{Mapping, Value};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Form {
    Map,
    List,
}

/// The `layout` section of `settings.yaml`, in either map or list form.
#[derive(Clone, Debug)]
pub struct Layout {
    form: Form,
    existed: bool,
    entries: Vec<(String, Value)>,
}

fn bad() -> ShapeError {
    ShapeError(
        "settings.yaml: layout must be a map of groups, or a list of single-group maps".into(),
    )
}

/// Homepage's tab slug: `encodeURIComponent(t.replace(/\s+/g, "-").toLowerCase())`.
///
/// JS `\s` and Rust `char::is_whitespace` agree on nearly every character
/// but not all: JS counts U+FEFF as whitespace and Rust does not, and Rust
/// counts U+0085 where JS does not. Tab names with those are not worth
/// special-casing; the tab-name check only has to catch realistic clashes.
pub fn tab_slug(t: &str) -> String {
    let mut dashed = String::new();
    let mut in_ws = false;
    for c in t.chars() {
        if c.is_whitespace() {
            if !in_ws {
                dashed.push('-');
            }
            in_ws = true;
        } else {
            dashed.push(c);
            in_ws = false;
        }
    }
    let mut out = String::new();
    for b in dashed.to_lowercase().bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Layout {
    pub fn from_settings(settings: &Value) -> Result<Layout, ShapeError> {
        let empty = Layout {
            form: Form::Map,
            existed: false,
            entries: Vec::new(),
        };
        let m = match settings {
            Value::Null => return Ok(empty),
            Value::Mapping(m) => m,
            _ => return Err(ShapeError("settings.yaml must be a map".into())),
        };
        let Some(l) = m.get("layout") else {
            return Ok(empty);
        };
        let (form, entries) = match l {
            Value::Null => (Form::Map, Vec::new()),
            Value::Mapping(lm) => (
                Form::Map,
                lm.iter()
                    .map(|(k, v)| Ok((k.as_str().ok_or_else(bad)?.to_string(), v.clone())))
                    .collect::<Result<Vec<_>, ShapeError>>()?,
            ),
            Value::Sequence(seq) => (
                Form::List,
                seq.iter()
                    .map(|e| {
                        let em = e.as_mapping().filter(|m| m.len() == 1).ok_or_else(bad)?;
                        let (k, v) = em.iter().next().ok_or_else(bad)?;
                        Ok((k.as_str().ok_or_else(bad)?.to_string(), v.clone()))
                    })
                    .collect::<Result<Vec<_>, ShapeError>>()?,
            ),
            _ => return Err(bad()),
        };
        Ok(Layout {
            form,
            existed: true,
            entries,
        })
    }

    /// Write the layout into `settings`, leaving every other key untouched.
    pub fn write_into(&self, settings: &mut Value) {
        if self.entries.is_empty() && !self.existed {
            return;
        }
        if settings.is_null() {
            *settings = Value::Mapping(Mapping::new());
        }
        let Some(m) = settings.as_mapping_mut() else {
            return;
        };
        let v = match self.form {
            Form::Map => {
                let mut lm = Mapping::new();
                for (k, v) in &self.entries {
                    lm.insert(Value::String(k.clone()), v.clone());
                }
                Value::Mapping(lm)
            }
            Form::List => Value::Sequence(
                self.entries
                    .iter()
                    .map(|(k, v)| {
                        let mut em = Mapping::new();
                        em.insert(Value::String(k.clone()), v.clone());
                        Value::Mapping(em)
                    })
                    .collect(),
            ),
        };
        m.insert(Value::String("layout".into()), v);
    }

    pub fn names(&self) -> Vec<String> {
        self.entries.iter().map(|(k, _)| k.clone()).collect()
    }

    pub fn get(&self, name: &str) -> Option<&Value> {
        self.entries.iter().find(|(k, _)| k == name).map(|(_, v)| v)
    }

    /// Replace the entry in place, or append it.
    pub fn set(&mut self, name: &str, value: Value) {
        match self.entries.iter_mut().find(|(k, _)| k == name) {
            Some((_, v)) => *v = value,
            None => self.entries.push((name.to_string(), value)),
        }
    }

    /// Rename an entry, keeping its position.
    pub fn rename(&mut self, old: &str, new: &str) {
        if old != new && self.entries.iter().any(|(k, _)| k == old) {
            self.entries.retain(|(k, _)| k != new);
        }
        if let Some((k, _)) = self.entries.iter_mut().find(|(k, _)| k == old) {
            *k = new.to_string();
        }
    }

    /// Put `name` right after `anchor` (at the end if `anchor` has no entry),
    /// replacing any entry `name` already has.
    pub fn insert_after(&mut self, anchor: &str, name: &str, value: Value) {
        self.entries.retain(|(k, _)| k != name);
        let at = self
            .entries
            .iter()
            .position(|(k, _)| k == anchor)
            .map_or(self.entries.len(), |i| i + 1);
        self.entries.insert(at, (name.to_string(), value));
    }

    pub fn remove(&mut self, name: &str) {
        self.entries.retain(|(k, _)| k != name);
    }

    /// Remove the entry of `name` if it is an empty mapping. Returns whether
    /// it did. A bare `name:` (null) that the user wrote is left alone.
    pub fn remove_if_empty(&mut self, name: &str) -> bool {
        if matches!(self.get(name), Some(Value::Mapping(m)) if m.is_empty()) {
            self.remove(name);
            return true;
        }
        false
    }

    /// Rewrite the entries named in `order` into `order`'s relative sequence,
    /// each slot being one that such an entry already held. Other entries
    /// stay where they are; names not in the layout are not added.
    pub fn permute_among(&mut self, order: &[String]) {
        let slots: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, (k, _))| order.contains(k))
            .map(|(i, _)| i)
            .collect();
        let mut picked: Vec<(String, Value)> = Vec::new();
        for name in order {
            if let Some((k, v)) = self.entries.iter().find(|(k, _)| k == name) {
                if !picked.iter().any(|(p, _)| p == k) {
                    picked.push((k.clone(), v.clone()));
                }
            }
        }
        for (slot, entry) in slots.into_iter().zip(picked) {
            self.entries[slot] = entry;
        }
    }

    /// The entry's tab as Homepage would see it (`toString` of the value).
    /// Empty strings and non-scalar values are no tab.
    pub fn tab(&self, name: &str) -> Option<String> {
        let t = match self.get(name)?.as_mapping()?.get("tab")? {
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => match (n.as_i64(), n.as_u64(), n.as_f64()) {
                (Some(i), _, _) => i.to_string(),
                (_, Some(u), _) => u.to_string(),
                (_, _, Some(f)) if f.is_finite() && f.fract() == 0.0 && f.abs() < 1e21 => {
                    format!("{f:.0}")
                }
                (_, _, Some(f)) => f.to_string(),
                _ => return None,
            },
            _ => return None,
        };
        (!t.is_empty()).then_some(t)
    }

    /// Distinct non-empty tabs, in entry order.
    pub fn tabs(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (k, _) in &self.entries {
            if let Some(t) = self.tab(k) {
                if !out.contains(&t) {
                    out.push(t);
                }
            }
        }
        out
    }

    /// Names of the entries on `tab`, in order.
    pub fn tab_users(&self, tab: &str) -> Vec<String> {
        self.entries
            .iter()
            .filter(|(k, _)| self.tab(k).as_deref() == Some(tab))
            .map(|(k, _)| k.clone())
            .collect()
    }

    /// Validate a new tab name. `current` is the tab being renamed, if any.
    pub fn check_tab_name(&self, name: &str, current: Option<&str>) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the tab a name.".into());
        }
        for t in self.tabs() {
            if t != name && Some(t.as_str()) != current && tab_slug(&t) == tab_slug(name) {
                return Err(format!(
                    "\u{201c}{name}\u{201d} is too close to the tab \u{201c}{t}\u{201d}: Homepage would treat them as one tab. Use \u{201c}{t}\u{201d} or pick another name."
                ));
            }
        }
        Ok(name.to_string())
    }

    /// Give every entry on tab `from` the tab `to`.
    pub fn rename_tab(&mut self, from: &str, to: &str) {
        if from == to {
            return;
        }
        let users = self.tab_users(from);
        for name in users {
            self.set_tab(&name, Some(to.to_string()));
        }
    }

    /// Remove the `tab` key from every entry on `tab`; the entries stay.
    pub fn clear_tab(&mut self, tab: &str) {
        for name in self.tab_users(tab) {
            self.set_tab(&name, None);
        }
    }

    /// Reorder tabs. `order` must be a permutation of `tabs()`. Tabbed
    /// entries are rewritten into the slots tabbed entries already hold,
    /// stably sorted by tab rank; untabbed entries keep their slots.
    pub fn reorder_tabs(&mut self, order: &[String]) -> Result<(), ShapeError> {
        let mut have = self.tabs();
        let mut want: Vec<String> = order.to_vec();
        have.sort();
        want.sort();
        if have != want {
            return Err(ShapeError(
                "The tab order doesn't match the tabs in settings.yaml. Reload and try again."
                    .into(),
            ));
        }
        let ranked: Vec<(usize, usize)> = self
            .entries
            .iter()
            .enumerate()
            .filter_map(|(i, (k, _))| {
                let t = self.tab(k)?;
                Some((i, order.iter().position(|o| *o == t)?))
            })
            .collect();
        let slots: Vec<usize> = ranked.iter().map(|(i, _)| *i).collect();
        let mut sorted = ranked;
        sorted.sort_by_key(|(_, rank)| *rank);
        let picked: Vec<(String, Value)> = sorted
            .iter()
            .map(|(i, _)| self.entries[*i].clone())
            .collect();
        for (slot, entry) in slots.into_iter().zip(picked) {
            self.entries[slot] = entry;
        }
        Ok(())
    }

    /// Set or clear the `tab` of an entry. An entry whose value is neither
    /// null nor a map is left alone.
    pub fn set_tab(&mut self, name: &str, tab: Option<String>) {
        if self.get(name).is_none() {
            match tab {
                Some(_) => self
                    .entries
                    .push((name.to_string(), Value::Mapping(Mapping::new()))),
                None => return,
            }
        }
        if tab.is_some() && self.tab(name) == tab {
            return;
        }
        let Some((_, v)) = self.entries.iter_mut().find(|(k, _)| k == name) else {
            return;
        };
        if v.is_null() {
            *v = Value::Mapping(Mapping::new());
        }
        let Some(m) = v.as_mapping_mut() else { return };
        match tab {
            Some(t) => {
                m.insert(Value::String("tab".into()), Value::String(t));
            }
            None => {
                m.shift_remove("tab");
            }
        }
    }
}

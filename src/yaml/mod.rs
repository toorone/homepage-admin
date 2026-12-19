//! YAML layer: parse with a serde_yaml fork, write with our own emitter.

pub mod emit;
pub mod quote;

pub use emit::emit;
pub use quote::needs_quotes;
pub use yaml_crate::{Mapping, Number, Value};

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError(pub String);

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ParseError {}

/// Parse YAML. Empty or whitespace-only input is `Null`; merge keys are expanded.
pub fn parse(src: &str) -> Result<Value, ParseError> {
    if src.trim().is_empty() {
        return Ok(Value::Null);
    }
    let mut v: Value = yaml_crate::from_str(src).map_err(|e| ParseError(e.to_string()))?;
    merge_all(&mut v)?;
    Ok(v)
}

fn merge_all(v: &mut Value) -> Result<(), ParseError> {
    match v {
        Value::Sequence(items) => items.iter_mut().try_for_each(merge_all)?,
        Value::Mapping(m) => {
            for (_, child) in m.iter_mut() {
                merge_all(child)?;
            }
            v.apply_merge().map_err(|e| ParseError(e.to_string()))?;
        }
        Value::Tagged(t) => merge_all(&mut t.value)?,
        _ => {}
    }
    Ok(())
}

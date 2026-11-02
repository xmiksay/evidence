//! Parameter schema defined on a device type and validation of device params against it.

use std::collections::{BTreeMap, HashSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::error::{AppError, AppResult};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParamType {
    Text,
    Number,
    Integer,
    Bool,
    Date,
    Enum,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParamDef {
    pub key: String,
    #[serde(default)]
    pub label: String,
    #[serde(rename = "type")]
    pub kind: ParamType,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default)]
    pub description: String,
}

pub fn parse_schema(v: &Value) -> AppResult<Vec<ParamDef>> {
    serde_json::from_value(v.clone()).map_err(|e| AppError::field("params", e.to_string()))
}

/// Checks the schema itself (unique keys, enum options, defaults of the right type).
pub fn validate_schema(defs: &[ParamDef]) -> AppResult<()> {
    let mut errors = BTreeMap::new();
    let mut seen = HashSet::new();
    for (i, d) in defs.iter().enumerate() {
        let at = format!("params[{i}]");
        let valid_key = !d.key.is_empty()
            && d.key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !d.key.starts_with(|c: char| c.is_ascii_digit());
        if !valid_key {
            errors.insert(format!("{at}.key"), "klíč smí obsahovat jen a-z, 0-9 a _".into());
        } else if !seen.insert(d.key.as_str()) {
            errors.insert(format!("{at}.key"), "duplicitní klíč".into());
        }
        if d.kind == ParamType::Enum && d.options.as_ref().is_none_or(Vec::is_empty) {
            errors.insert(format!("{at}.options"), "výběr musí mít alespoň jednu možnost".into());
        }
        if let Some(def) = &d.default
            && !def.is_null()
            && let Err(e) = check_value(d, def)
        {
            errors.insert(format!("{at}.default"), e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(AppError::fields(errors))
    }
}

fn check_value(def: &ParamDef, v: &Value) -> Result<Value, String> {
    match def.kind {
        ParamType::Text => v
            .as_str()
            .map(|s| Value::String(s.to_string()))
            .ok_or("očekáván text".into()),
        ParamType::Number => match v {
            Value::Number(_) => Ok(v.clone()),
            Value::String(s) => s
                .trim()
                .replace(',', ".")
                .parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64)
                .map(Value::Number)
                .ok_or("očekáváno číslo".into()),
            _ => Err("očekáváno číslo".into()),
        },
        ParamType::Integer => match v {
            Value::Number(n) if n.is_i64() => Ok(v.clone()),
            Value::String(s) => s
                .trim()
                .parse::<i64>()
                .map(Value::from)
                .map_err(|_| "očekáváno celé číslo".into()),
            _ => Err("očekáváno celé číslo".into()),
        },
        ParamType::Bool => match v {
            Value::Bool(_) => Ok(v.clone()),
            Value::String(s) if s == "true" || s == "false" => Ok(Value::Bool(s == "true")),
            _ => Err("očekáváno ano/ne".into()),
        },
        ParamType::Date => v
            .as_str()
            .filter(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok())
            .map(|s| Value::String(s.to_string()))
            .ok_or("očekáváno datum RRRR-MM-DD".into()),
        ParamType::Enum => {
            let s = v.as_str().ok_or("očekávána jedna z možností")?;
            if def.options.as_ref().is_some_and(|o| o.iter().any(|x| x == s)) {
                Ok(v.clone())
            } else {
                Err(format!("„{s}“ není povolená možnost"))
            }
        }
    }
}

fn is_empty(v: &Value) -> bool {
    v.is_null() || v.as_str().is_some_and(|s| s.trim().is_empty())
}

/// Validates device params: rejects unknown keys, coerces values, applies defaults and
/// requires the mandatory ones. Returns the normalized object.
pub fn validate_values(defs: &[ParamDef], input: &Value) -> AppResult<Value> {
    let empty = Map::new();
    let input = match input {
        Value::Object(m) => m,
        Value::Null => &empty,
        _ => return Err(AppError::field("params", "parametry musí být objekt")),
    };
    let mut errors = BTreeMap::new();
    for key in input.keys() {
        if !defs.iter().any(|d| &d.key == key) {
            errors.insert(format!("params.{key}"), "neznámý parametr".into());
        }
    }
    let mut out = Map::new();
    for d in defs {
        let field = format!("params.{}", d.key);
        let value = match input.get(&d.key) {
            Some(v) if !is_empty(v) => Some(v),
            _ => d.default.as_ref().filter(|v| !v.is_null()),
        };
        match value {
            Some(v) => match check_value(d, v) {
                Ok(v) => {
                    out.insert(d.key.clone(), v);
                }
                Err(e) => {
                    errors.insert(field, e);
                }
            },
            None if d.required => {
                errors.insert(field, "povinný parametr".into());
            }
            None => {}
        }
    }
    if errors.is_empty() {
        Ok(Value::Object(out))
    } else {
        Err(AppError::fields(errors))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Vec<ParamDef> {
        parse_schema(&json!([
            { "key": "voltage", "label": "Napětí", "type": "number", "required": true, "unit": "V" },
            { "key": "ports", "type": "integer", "default": 8 },
            { "key": "color", "type": "enum", "options": ["red", "blue"] },
            { "key": "made", "type": "date" },
            { "key": "note", "type": "text" }
        ]))
        .unwrap()
    }

    #[test]
    fn applies_defaults_and_coerces() {
        let v = validate_values(&schema(), &json!({ "voltage": "24,5", "color": "red" })).unwrap();
        assert_eq!(v, json!({ "voltage": 24.5, "ports": 8, "color": "red" }));
    }

    #[test]
    fn reports_errors() {
        let Err(AppError::Validation { fields, .. }) =
            validate_values(&schema(), &json!({ "color": "green", "made": "2026-13-01", "x": 1 }))
        else {
            panic!("expected validation error")
        };
        assert_eq!(
            fields.keys().collect::<Vec<_>>(),
            ["params.color", "params.made", "params.voltage", "params.x"]
        );
    }

    #[test]
    fn validates_schema() {
        assert!(validate_schema(&schema()).is_ok());
        let bad = parse_schema(&json!([
            { "key": "a", "type": "enum" },
            { "key": "a", "type": "text" },
            { "key": "b", "type": "integer", "default": "x" }
        ]))
        .unwrap();
        let Err(AppError::Validation { fields, .. }) = validate_schema(&bad) else {
            panic!()
        };
        assert_eq!(fields.len(), 3);
    }
}

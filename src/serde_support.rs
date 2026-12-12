//! Optional `serde` support: `Value` serializes as JSON, and JSON converts
//! back into a `Value` (object keys become symbols, matching the embedding
//! convention for hash input).

use serde::ser::{Serialize, Serializer};

use crate::value::Value;

fn key_string(v: &Value) -> String {
    v.to_rust_string().unwrap_or_else(|| match v {
        Value::Int(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Nil => String::new(),
        _ => format!("{v:?}"),
    })
}

fn scalar_repr(v: &Value) -> String {
    match v {
        Value::Nil => String::new(),
        Value::Int(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        Value::Str(s) => s.borrow().s.clone(),
        Value::Symbol(s) => s.to_string(),
        _ => String::new(),
    }
}

/// Convert a Ruby `Value` into a `serde_json::Value`.
pub fn json_from_value(v: &Value) -> serde_json::Value {
    use serde_json::Value as J;
    match v {
        Value::Nil => J::Null,
        Value::Bool(b) => J::Bool(*b),
        Value::Int(i) => J::Number((*i).into()),
        Value::Float(f) => serde_json::Number::from_f64(*f)
            .map(J::Number)
            .unwrap_or(J::Null),
        Value::Str(s) => J::String(s.borrow().s.clone()),
        Value::Symbol(s) => J::String(s.to_string()),
        Value::Array(a) => {
            let elems = a.borrow().elems.clone();
            J::Array(elems.iter().map(json_from_value).collect())
        }
        Value::Hash(h) => {
            let entries = h.borrow().entries.clone();
            let mut map = serde_json::Map::new();
            for (k, v) in &entries {
                map.insert(key_string(k), json_from_value(v));
            }
            J::Object(map)
        }
        Value::Range(r) => {
            let dots = if r.exclude_end { "..." } else { ".." };
            J::String(format!(
                "{}{}{}",
                scalar_repr(&r.begin),
                dots,
                scalar_repr(&r.end)
            ))
        }
        Value::Class(c) => J::String(c.borrow().name.clone()),
        Value::Proc(_) => J::Null,
        Value::Obj(_) => J::String("#<object>".to_string()),
        Value::Ex(e) => {
            let e = e.borrow();
            J::String(format!("{}: {}", e.class.borrow().name, e.message))
        }
    }
}

/// Convert JSON into a Ruby `Value`.
pub fn value_from_json(j: &serde_json::Value) -> Value {
    use serde_json::Value as J;
    match j {
        J::Null => Value::Nil,
        J::Bool(b) => Value::Bool(*b),
        J::Number(n) => match n.as_i64() {
            Some(i) => Value::Int(i),
            None => Value::Float(n.as_f64().unwrap_or(0.0)),
        },
        J::String(s) => Value::string(s.clone()),
        J::Array(a) => Value::array(a.iter().map(value_from_json).collect()),
        J::Object(o) => Value::hash(
            o.iter()
                .map(|(k, v)| (Value::symbol(k.clone()), value_from_json(v)))
                .collect(),
        ),
    }
}

impl Serialize for Value {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        json_from_value(self).serialize(serializer)
    }
}

impl Value {
    /// Convert JSON into a `Value`. Object keys become Ruby symbols.
    pub fn from_json(j: &serde_json::Value) -> Value {
        value_from_json(j)
    }

    /// Convert this value into a `serde_json::Value`.
    pub fn to_json(&self) -> serde_json::Value {
        json_from_value(self)
    }
}

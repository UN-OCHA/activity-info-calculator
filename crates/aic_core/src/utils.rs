//! Small serde helpers shared by ActivityInfo record deserialization.

use serde::{Deserialize, Deserializer};
use serde_json::Value;

/// Helper function to deserialize a string (like "02") into an optional usize.
pub fn from_str_to_optional_usize<'de, D>(deserializer: D) -> Result<Option<usize>, D::Error>
where
    D: Deserializer<'de>,
{
    let value: Option<Value> = Option::<Value>::deserialize(deserializer)?;
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                trimmed
                    .parse::<usize>()
                    .map(Some)
                    .map_err(serde::de::Error::custom)
            }
        }
        Some(Value::Number(n)) => {
            if let Some(v) = n.as_u64() {
                usize::try_from(v)
                    .map(Some)
                    .map_err(serde::de::Error::custom)
            } else {
                Err(serde::de::Error::custom(
                    "expected a non-negative integer for optional usize",
                ))
            }
        }
        Some(other) => Err(serde::de::Error::custom(format!(
            "expected string, number, or null for optional usize, got {other}"
        ))),
    }
}

/// Deserialize a string/number value into usize, defaulting to 1 when blank or missing.
pub fn from_str_or_num_to_usize_default_one<'de, D>(deserializer: D) -> Result<usize, D::Error>
where
    D: Deserializer<'de>,
{
    let value: Option<Value> = Option::<Value>::deserialize(deserializer)?;
    match value {
        None | Some(Value::Null) => Ok(1),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(1)
            } else {
                trimmed.parse::<usize>().map_err(serde::de::Error::custom)
            }
        }
        Some(Value::Number(n)) => {
            if let Some(v) = n.as_u64() {
                usize::try_from(v).map_err(serde::de::Error::custom)
            } else if let Some(v) = n.as_i64() {
                if v >= 0 {
                    usize::try_from(v as u64).map_err(serde::de::Error::custom)
                } else {
                    Err(serde::de::Error::custom(
                        "expected a non-negative integer for repeat",
                    ))
                }
            } else if let Some(v) = n.as_f64() {
                if v >= 0.0 && v.fract() == 0.0 {
                    usize::try_from(v as u64).map_err(serde::de::Error::custom)
                } else {
                    Err(serde::de::Error::custom(
                        "expected a non-negative integer for repeat",
                    ))
                }
            } else {
                Err(serde::de::Error::custom(
                    "expected a non-negative integer for repeat",
                ))
            }
        }
        Some(other) => Err(serde::de::Error::custom(format!(
            "expected string or number for repeat, got {other}"
        ))),
    }
}

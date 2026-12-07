//! Tool arguments as a small model writes them: a number or a boolean may come as a string.

use serde_json::Value;

pub fn str_argument<'a>(arguments: &'a Value, key: &str) -> Option<&'a str> {
    arguments
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub fn bool_argument(arguments: &Value, key: &str) -> Option<bool> {
    match arguments.get(key)? {
        Value::Bool(value) => Some(*value),
        Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
            "true" | "yes" => Some(true),
            "false" | "no" => Some(false),
            _ => None,
        },
        _ => None,
    }
}

pub fn number_argument(arguments: &Value, key: &str) -> Option<f64> {
    match arguments.get(key)? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn strings_stand_in_for_booleans_and_numbers() {
        let arguments = json!({"submit": "true", "pages": "2", "text": "  "});
        assert_eq!(bool_argument(&arguments, "submit"), Some(true));
        assert_eq!(number_argument(&arguments, "pages"), Some(2.0));
        assert_eq!(str_argument(&arguments, "text"), None);
    }
}

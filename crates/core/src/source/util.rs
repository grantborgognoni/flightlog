use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::redact::truncate_clear_of_secrets;

/// Cuts `s` to at most `max` characters, on a character boundary.
pub fn truncate_chars(s: &str, max: usize) -> &str {
    match s.char_indices().nth(max) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

/// `n` as a `u32`, saturating at `u32::MAX`.
pub fn sat_u32(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// A string field, or `None` when the field holds null or another type.
pub(crate) fn lenient_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match Option::<Value>::deserialize(d)? {
        Some(Value::String(s)) => Some(s),
        _ => None,
    })
}

/// A boolean field, or `None` when the field holds null or another type.
pub(crate) fn lenient_bool<'de, D: Deserializer<'de>>(d: D) -> Result<Option<bool>, D::Error> {
    Ok(Option::<Value>::deserialize(d)?.and_then(|v| v.as_bool()))
}

/// A whole number, cut from a float when it is one. `None` for null,
/// negative or non-numeric values.
fn whole(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| {
        v.as_f64()
            .filter(|f| f.is_finite() && *f >= 0.0)
            .map(|f| f as u64)
    })
}

/// A token count. Null, missing or odd values count as 0.
pub(crate) fn lenient_count<'de, D: Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    Ok(Option::<Value>::deserialize(d)?
        .as_ref()
        .and_then(whole)
        .unwrap_or(0))
}

/// A duration in milliseconds, given as an integer or a float.
pub(crate) fn lenient_millis<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Ok(Option::<Value>::deserialize(d)?
        .as_ref()
        .and_then(whole)
        .and_then(|n| i64::try_from(n).ok()))
}

/// Parses an RFC 3339 timestamp into Unix milliseconds.
pub(crate) fn parse_ts(s: Option<&str>) -> Option<i64> {
    let s = s?;
    chrono::DateTime::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.timestamp_millis())
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or("").trim()
}

/// The string at `key`, or "" when it is missing or not a string.
pub(crate) fn string_field<'a>(v: &'a Value, key: &str) -> &'a str {
    str_field(v, &[key]).unwrap_or("")
}

/// The string at the first of `keys` that holds one.
pub(crate) fn str_field<'a>(input: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| input.get(*k).and_then(Value::as_str))
}

/// Joins a command given as an argv array, unwrapping `bash -lc "<script>"`.
pub fn command_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(parts) => {
            let parts: Vec<&str> = parts.iter().filter_map(Value::as_str).collect();
            if parts.len() == 3
                && matches!(parts[0], "bash" | "sh" | "zsh")
                && parts[1].starts_with('-')
            {
                return Some(parts[2].to_string());
            }
            Some(parts.join(" "))
        }
        _ => None,
    }
}

/// The command of a shell call's input. Claude Code and Codex's `shell`
/// name it `command`; Codex's `exec_command` names it `cmd`.
pub fn shell_command(input: &Value) -> Option<String> {
    input
        .get("command")
        .or_else(|| input.get("cmd"))
        .and_then(command_text)
}

/// True for tools that run a shell command: Claude Code's `Bash` and
/// Codex's shell tools.
pub fn is_shell_tool(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "bash" | "shell" | "local_shell" | "exec_command" | "container.exec" | "powershell"
    )
}

/// One line that says what a tool call does, for lists and the timeline.
pub fn summarize_tool(name: &str, input: &Value) -> String {
    let lower = name.to_ascii_lowercase();
    let text = match lower.as_str() {
        _ if is_shell_tool(name) => shell_command(input),
        "read" | "edit" | "write" | "multiedit" | "notebookedit" => {
            str_field(input, &["file_path", "notebook_path", "path"]).map(str::to_string)
        }
        "grep" | "glob" => str_field(input, &["pattern"]).map(str::to_string),
        "agent" | "task" => str_field(input, &["description", "prompt"]).map(str::to_string),
        "webfetch" => str_field(input, &["url"]).map(str::to_string),
        "websearch" | "web_search" => str_field(input, &["query"]).map(str::to_string),
        "apply_patch" => Some("apply patch".to_string()),
        _ => None,
    };
    let text = text.or_else(|| {
        input.as_object().and_then(|o| {
            o.values()
                .find_map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_string))
        })
    });
    let text = text.unwrap_or_default();
    truncate_clear_of_secrets(first_line(&text), 200).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn truncates_on_char_boundary() {
        assert_eq!(truncate_chars("héllo", 2), "hé");
        assert_eq!(truncate_chars("hi", 10), "hi");
    }

    #[test]
    fn summarizes_common_tools() {
        assert_eq!(
            summarize_tool("Bash", &json!({"command": "cargo test\n# more"})),
            "cargo test"
        );
        assert_eq!(
            summarize_tool("shell", &json!({"command": ["bash", "-lc", "ls -la"]})),
            "ls -la"
        );
        assert_eq!(
            summarize_tool("Edit", &json!({"file_path": "src/lib.rs"})),
            "src/lib.rs"
        );
        assert_eq!(summarize_tool("mystery", &json!({"x": 1})), "");
    }
}

//! Reading and writing the three formats Hugo accepts: TOML, YAML and JSON.
//! Used for the site configuration (hugo.toml / .yaml / .json ...) and for
//! front matter (+++ / --- / { }). Ported from the original HugoDesk formats.js.

use serde_json::{json, Map, Value};
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    Toml,
    Yaml,
    Json,
}

impl Format {
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Toml => "toml",
            Format::Yaml => "yaml",
            Format::Json => "json",
        }
    }
    #[allow(dead_code)]
    pub fn parse(s: &str) -> Option<Format> {
        if s.eq_ignore_ascii_case("toml") {
            Some(Format::Toml)
        } else if s.eq_ignore_ascii_case("yaml") || s.eq_ignore_ascii_case("yml") {
            Some(Format::Yaml)
        } else if s.eq_ignore_ascii_case("json") {
            Some(Format::Json)
        } else {
            None
        }
    }
}

pub fn format_of_file(file: &str) -> Option<Format> {
    let lower = file.to_lowercase();
    if lower.ends_with(".toml") {
        Some(Format::Toml)
    } else if lower.ends_with(".yaml") || lower.ends_with(".yml") {
        Some(Format::Yaml)
    } else if lower.ends_with(".json") {
        Some(Format::Json)
    } else {
        None
    }
}

/// Text -> Value
pub fn parse_text(text: &str, format: Format) -> Result<Value, String> {
    match format {
        Format::Toml => {
            let v: toml::Table = toml::from_str(text).map_err(|e: toml::de::Error| e.to_string())?;
            Ok(serde_json::to_value(v).map_err(|e| e.to_string())?)
        }
        Format::Yaml => {
            let v: serde_yaml::Value = serde_yaml::from_str(text).map_err(|e| e.to_string())?;
            Ok(serde_json::to_value(v).map_err(|e| e.to_string())?)
        }
        Format::Json => {
            if text.trim().is_empty() {
                Ok(Value::Object(Map::new()))
            } else {
                serde_json::from_str::<Value>(text).map_err(|e| e.to_string())
            }
        }
    }
}

/// Value -> text (no trailing newline guarantees; callers add one)
pub fn stringify_text(obj: &Value, format: Format) -> Result<String, String> {
    match format {
        Format::Toml => {
            let v: toml::Value = serde_json::from_value(obj.clone()).map_err(|e| e.to_string())?;
            toml::to_string(&v).map_err(|e| e.to_string())
        }
        Format::Yaml => serde_yaml::to_string(obj).map_err(|e| e.to_string()),
        Format::Json => serde_json::to_string_pretty(obj).map_err(|e| e.to_string()),
    }
}

/// The comment block at the top of a TOML or YAML file (both use #), so a rewrite can keep it.
pub fn leading_comments(text: &str, format: Format) -> String {
    if format == Format::Json {
        return String::new();
    }
    let mut lines: Vec<&str> = Vec::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim_start().starts_with('#') || (!lines.is_empty() && line.trim().is_empty()) {
            lines.push(line);
        } else {
            break;
        }
    }
    while lines.last().map_or(false, |l| l.trim().is_empty()) {
        lines.pop();
    }
    if lines.is_empty() {
        String::new()
    } else {
        let mut s = lines.join("\n");
        s.push_str("\n\n");
        s
    }
}

/// Remove empty strings / empty objects so saved files stay tidy. Empty arrays are kept.
pub fn clean(v: Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.into_iter().filter_map(|x| match clean(x) {
            Value::Null => None,
            other => Some(other),
        }).collect()),
        Value::Object(m) => {
            let mut out = Map::new();
            for (k, x) in m {
                match clean(x) {
                    Value::String(s) if s.is_empty() => {}
                    Value::Object(o) if o.is_empty() => {}
                    other => {
                        out.insert(k, other);
                    }
                }
            }
            Value::Object(out)
        }
        other => other,
    }
}

// ---------------------------------------------------------------- front matter

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FmFormat {
    Toml,
    Yaml,
    Json,
    None,
}

pub struct Split {
    pub format: FmFormat,
    pub fm: Value,
    pub body: String,
}

/// Split a content file into front matter and body. JSON front matter is the first
/// complete JSON object at the top of the file.
pub fn split_front_matter(text: &str) -> Result<Split, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if let Some(rest) = text.strip_prefix("+++") {
        // +++ ... +++
        let after_open = rest.strip_prefix(|c: char| c == ' ' || c == '\t').unwrap_or(rest);
        let after_open = after_open.strip_prefix('\n').or_else(|| after_open.strip_prefix("\r\n")).unwrap_or(after_open);
        if let Some(end) = find_delim(after_open, "+++") {
            let (raw, body) = after_open.split_at(end);
            let fm_text = raw.strip_suffix("+++").unwrap_or(raw);
            let fm_text = fm_text.strip_suffix('\n').or_else(|| fm_text.strip_suffix("\r\n")).unwrap_or(fm_text);
            let fm = parse_text(fm_text, Format::Toml).unwrap_or(Value::Object(Map::new()));
            return Ok(Split {
                format: FmFormat::Toml,
                fm,
                body: strip_leading_newlines(body),
            });
        }
    }
    if let Some(rest) = text.strip_prefix("---") {
        let after_open = rest.strip_prefix(|c: char| c == ' ' || c == '\t').unwrap_or(rest);
        let after_open = after_open.strip_prefix('\n').or_else(|| after_open.strip_prefix("\r\n")).unwrap_or(after_open);
        if let Some(end) = find_delim(after_open, "---") {
            let (raw, body) = after_open.split_at(end);
            let fm_text = raw.strip_suffix("---").unwrap_or(raw);
            let fm_text = fm_text.strip_suffix('\n').or_else(|| fm_text.strip_suffix("\r\n")).unwrap_or(fm_text);
            let fm = parse_text(fm_text, Format::Yaml).unwrap_or(Value::Object(Map::new()));
            return Ok(Split {
                format: FmFormat::Yaml,
                fm,
                body: strip_leading_newlines(body),
            });
        }
    }
    if text.trim_start().starts_with('{') {
        if let Some(end) = json_object_end(text) {
            let fm = serde_json::from_str(&text[..end]).map_err(|e| e.to_string())?;
            let body = text[end..]
                .strip_prefix('\n')
                .or_else(|| text[end..].strip_prefix("\r\n"))
                .unwrap_or(&text[end..]);
            let body = body.strip_prefix('\n').or_else(|| body.strip_prefix("\r\n")).unwrap_or(body);
            return Ok(Split {
                format: FmFormat::Json,
                fm,
                body: body.to_string(),
            });
        }
    }
    Ok(Split {
        format: FmFormat::None,
        fm: Value::Object(Map::new()),
        body: text.to_string(),
    })
}

/// Strip up to two leading newlines: the one ending the closing delimiter line and the
/// blank separator line (mirrors the original's regex + single replace).
fn strip_leading_newlines(s: &str) -> String {
    let s = s.strip_prefix("\r\n").or_else(|| s.strip_prefix('\n')).unwrap_or(s);
    let s = s.strip_prefix("\r\n").or_else(|| s.strip_prefix('\n')).unwrap_or(s);
    s.to_string()
}

/// Index just after the closing } of the JSON object that starts at 0, or None.
fn json_object_end(text: &str) -> Option<usize> {
    let b = text.as_bytes();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if in_str {
            if esc {
                esc = false;
            } else if c == b'\\' {
                esc = true;
            } else if c == b'"' {
                in_str = false;
            }
        } else if c == b'"' {
            in_str = true;
        } else if c == b'{' {
            depth += 1;
        } else if c == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i + 1);
            }
        }
        i += 1;
    }
    None
}

/// Byte index of the next delimiter line (e.g. "+++" or "---") at the start of a line.
fn find_delim(text: &str, delim: &str) -> Option<usize> {
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\n', '\r']);
        let t = trimmed.trim_end_matches([' ', '\t']);
        if t == delim {
            return Some(start + trimmed.len());
        }
        start += line.len();
    }
    None
}

/// front matter + body -> file text.
pub fn join_front_matter(fm: &Value, body: &str, format: FmFormat) -> Result<String, String> {
    let body = body.replace("\r\n", "\n").trim_start_matches('\n').to_string();
    let fm = clean(fm.clone());
    match format {
        FmFormat::Yaml => Ok(format!("---\n{}\n---\n\n{}", stringify_text(&fm, Format::Yaml)?, body)),
        FmFormat::Json => Ok(format!("{}\n\n{}", stringify_text(&fm, Format::Json)?, body)),
        _ => Ok(format!("+++\n{}\n+++\n\n{}", stringify_text(&fm, Format::Toml)?, body)),
    }
}

/// Change one top-level front matter value while keeping the rest of the file exactly as
/// it is (used for bulk publish / unpublish). Returns the new text.
pub fn set_top_level_front_matter(text: &str, key: &str, value: &Value) -> Result<String, String> {
    let bom = if text.starts_with('\u{feff}') { "\u{feff}" } else { "" };
    let src = text.strip_prefix('\u{feff}').unwrap_or(text);
    let split = split_front_matter(src)?;
    match split.format {
        FmFormat::None => Err("No front matter".to_string()),
        FmFormat::Json => {
            let mut fm = split.fm;
            fm[key] = value.clone();
            Ok(format!("{}{}", bom, join_front_matter(&fm, &split.body, FmFormat::Json)?))
        }
        FmFormat::Toml | FmFormat::Yaml => {
            let delim = if split.format == FmFormat::Toml { "+++" } else { "---" };
            // Re-locate the raw front matter block in src.
            let open_len = 3 + src[3..].find('\n').map(|i| i + 1).unwrap_or(0);
            let after_open = &src[open_len..];
            let end = find_delim(after_open, delim).ok_or("Could not read the front matter")?;
            let raw = &after_open[..end];
            let fm_lines = raw.strip_suffix(delim).unwrap_or(raw);
            let eol = if fm_lines.contains("\r\n") { "\r\n" } else { "\n" };
            let mut lines: Vec<&str> = fm_lines.split(if eol == "\r\n" { "\r\n" } else { "\n" }).collect();
            let literal = if split.format == FmFormat::Toml {
                format!("{} = {}", key, serde_json::to_string(value).unwrap())
            } else {
                format!("{}: {}", key, serde_json::to_string(value).unwrap())
            };
            let is_key = |l: &str| {
                if split.format == FmFormat::Toml {
                    let l = l.trim_start();
                    l.starts_with(key) && l[key.len()..].trim_start().starts_with('=')
                } else {
                    l.starts_with(key) && l[key.len()..].trim_start().starts_with(':')
                }
            };
            // TOML: only before the first [table]. YAML: only unindented keys.
            let limit = if split.format == FmFormat::Toml {
                lines.iter().position(|l| l.trim_start().starts_with('[')).unwrap_or(lines.len())
            } else {
                lines.len()
            };
            if let Some(pos) = (0..limit).find(|&i| is_key(lines[i])) {
                lines[pos] = Box::leak(literal.clone().into_boxed_str());
            } else {
                lines.insert(0, Box::leak(literal.clone().into_boxed_str()));
            }
            let mut out = String::from(bom);
            out.push_str(delim);
            out.push_str(eol);
            out.push_str(&lines.join(eol));
            out.push_str(eol);
            out.push_str(delim);
            out.push_str(eol);
            out.push_str(&src[open_len + end..]);
            Ok(out)
        }
    }
}

/// Set a (possibly nested) key in a config file, preserving as much of the original
/// text as possible. TOML uses toml_edit (keeps comments and layout); YAML top-level
/// scalars are edited line-wise, everything else is rewritten keeping leading comments;
/// JSON is rewritten.
pub fn update_config_value(text: &str, format: Format, path: &[&str], value: &Value) -> Result<String, String> {
    match format {
        Format::Toml => {
            let mut doc: toml_edit::DocumentMut = if text.trim().is_empty() {
                toml_edit::DocumentMut::new()
            } else {
                text.parse().map_err(|e: toml_edit::TomlError| e.to_string())?
            };
            let mut cur: &mut toml_edit::Table = doc.as_table_mut();
            for key in &path[..path.len() - 1] {
                cur = cur
                    .entry(*key)
                    .or_insert(toml_edit::Item::Table(toml_edit::Table::new()))
                    .as_table_mut()
                    .ok_or("Not a table")?;
            }
            let last = path[path.len() - 1];
            if value.is_null() {
                cur.remove(last);
            } else {
                cur[last] = json_to_toml_item(value);
            }
            let out = doc.to_string();
            parse_text(&out, Format::Toml)?; // sanity check
            Ok(out)
        }
        Format::Yaml => {
            if path.len() == 1 && !text.trim().is_empty() {
                // line-wise update of a top-level key
                let key = path[0];
                let literal = format!("{}: {}", key, yaml_scalar(value));
                let mut found = false;
                let mut out_lines: Vec<String> = Vec::new();
                for line in text.split('\n') {
                    let line = line.strip_suffix('\r').unwrap_or(line);
                    if line.starts_with(key) && line[key.len()..].trim_start().starts_with(':') {
                        out_lines.push(literal.clone());
                        found = true;
                    } else {
                        out_lines.push(line.to_string());
                    }
                }
                if !found {
                    out_lines.push(literal);
                }
                let mut out = out_lines.join("\n");
                if !out.ends_with('\n') {
                    out.push('\n');
                }
                parse_text(&out, Format::Yaml)?;
                return Ok(out);
            }
            let mut obj = parse_text(text, Format::Yaml).unwrap_or(Value::Object(Map::new()));
            set_path(&mut obj, path, value.clone());
            let mut out = leading_comments(text, Format::Yaml);
            out.push_str(&stringify_text(&clean(obj), Format::Yaml)?);
            out.push('\n');
            parse_text(&out, Format::Yaml)?;
            Ok(out)
        }
        Format::Json => {
            let mut obj = parse_text(text, Format::Json).unwrap_or(Value::Object(Map::new()));
            set_path(&mut obj, path, value.clone());
            let mut out = stringify_text(&obj, Format::Json)?;
            out.push('\n');
            Ok(out)
        }
    }
}

fn json_to_toml_item(v: &Value) -> toml_edit::Item {
    match v {
        Value::Null => toml_edit::Item::None,
        Value::Bool(b) => toml_edit::Item::Value(toml_edit::Value::Boolean(toml_edit::Formatted::new(*b))),
        Value::Number(n) => toml_edit::Item::Value(if let Some(i) = n.as_i64() {
            toml_edit::Value::Integer(toml_edit::Formatted::new(i))
        } else {
            toml_edit::Value::Float(toml_edit::Formatted::new(n.as_f64().unwrap_or(0.0)))
        }),
        Value::String(s) => toml_edit::Item::Value(toml_edit::Value::String(toml_edit::Formatted::new(s.clone()))),
        Value::Array(a) => {
            let mut arr = toml_edit::Array::new();
            for x in a {
                arr.push(json_to_toml_value(x));
            }
            toml_edit::Item::Value(toml_edit::Value::Array(arr))
        }
        Value::Object(m) => {
            let mut t = toml_edit::Table::new();
            for (k, x) in m {
                let item = json_to_toml_item(x);
                if !matches!(item, toml_edit::Item::None) {
                    t.insert(k, item);
                }
            }
            toml_edit::Item::Table(t)
        }
    }
}

/// Any JSON value as a toml_edit value (objects become inline tables, so they can sit in arrays).
fn json_to_toml_value(v: &Value) -> toml_edit::Value {
    match json_to_toml_item(v) {
        toml_edit::Item::Value(val) => val,
        toml_edit::Item::Table(t) => toml_edit::Value::InlineTable(t.into_inline_table()),
        _ => toml_edit::Value::String(toml_edit::Formatted::new(String::new())),
    }
}

fn yaml_scalar(v: &Value) -> String {
    match v {
        Value::String(s) => serde_json::to_string(s).unwrap(),
        other => serde_json::to_string(other).unwrap(),
    }
}

pub fn set_path(obj: &mut Value, path: &[&str], value: Value) {
    if path.is_empty() {
        *obj = value;
        return;
    }
    if !obj.is_object() {
        *obj = json!({});
    }
    let key = path[0];
    if path.len() == 1 {
        if value.is_null() {
            obj.as_object_mut().unwrap().remove(key);
        } else {
            obj[key] = value;
        }
    } else {
        let entry = obj.as_object_mut().unwrap().entry(key.to_string()).or_insert(Value::Null);
        set_path(entry, &path[1..], value);
    }
}

/// "My Post!" -> "my-post"
pub fn slugify(s: &str) -> String {
    let normalized: String = s.nfkd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).collect();
    let lower = normalized.to_lowercase();
    let mut out = String::new();
    let mut last_dash = false;
    for c in lower.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    let out = out.chars().take(80).collect::<String>();
    if out.is_empty() { "untitled".to_string() } else { out }
}

/// Local date-time with numeric timezone offset, e.g. 2026-05-04T12:30:00+02:00
pub fn local_iso_now() -> String {
    let now = chrono::Local::now();
    now.format("%Y-%m-%dT%H:%M:%S%:z").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_yaml() {
        let s = split_front_matter("---\ntitle: Hello\ndraft: true\n---\n\n# Body\n").unwrap();
        assert_eq!(s.format, FmFormat::Yaml);
        assert_eq!(s.fm["title"], json!("Hello"));
        assert_eq!(s.fm["draft"], json!(true));
        assert_eq!(s.body, "# Body\n");
    }

    #[test]
    fn split_toml() {
        let s = split_front_matter("+++\ntitle = \"Hi\"\ntags = [\"a\", \"b\"]\n+++\n\nText\n").unwrap();
        assert_eq!(s.format, FmFormat::Toml);
        assert_eq!(s.fm["title"], json!("Hi"));
        assert_eq!(s.fm["tags"], json!(["a", "b"]));
        assert_eq!(s.body, "Text\n");
    }

    #[test]
    fn split_json() {
        let s = split_front_matter("{\"title\": \"J\", \"n\": {\"a\": 1}}\n\nBody\n").unwrap();
        assert_eq!(s.format, FmFormat::Json);
        assert_eq!(s.fm["title"], json!("J"));
        assert_eq!(s.body, "Body\n");
    }

    #[test]
    fn split_none() {
        let s = split_front_matter("Just text\n").unwrap();
        assert_eq!(s.format, FmFormat::None);
        assert_eq!(s.body, "Just text\n");
    }

    #[test]
    fn join_roundtrip_yaml() {
        let fm = json!({"title": "Hello", "draft": true});
        let text = join_front_matter(&fm, "Body\n", FmFormat::Yaml).unwrap();
        let s = split_front_matter(&text).unwrap();
        assert_eq!(s.format, FmFormat::Yaml);
        assert_eq!(s.fm["title"], json!("Hello"));
        assert_eq!(s.body, "Body\n");
    }

    #[test]
    fn set_top_level_toml_keeps_rest() {
        let orig = "+++\ntitle = \"Keep me\"\ndraft = true\n# a comment\n+++\n\nBody\n";
        let out = set_top_level_front_matter(orig, "draft", &json!(false)).unwrap();
        assert!(out.contains("title = \"Keep me\""), "{out}");
        assert!(out.contains("# a comment"), "{out}");
        assert!(out.contains("draft = false"), "{out}");
        let s = split_front_matter(&out).unwrap();
        assert_eq!(s.fm["draft"], json!(false));
    }

    #[test]
    fn set_top_level_yaml() {
        let orig = "---\ntitle: Keep\ndraft: true\n---\n\nBody\n";
        let out = set_top_level_front_matter(orig, "draft", &json!(false)).unwrap();
        assert!(out.contains("title: Keep"), "{out}");
        assert!(out.contains("draft: false"), "{out}");
    }

    #[test]
    fn set_top_level_adds_missing() {
        let orig = "+++\ntitle = \"T\"\n+++\n\nB\n";
        let out = set_top_level_front_matter(orig, "draft", &json!(true)).unwrap();
        assert!(out.contains("draft = true"), "{out}");
    }

    #[test]
    fn slugify_works() {
        assert_eq!(slugify("Hello World!"), "hello-world");
        assert_eq!(slugify("  Café  "), "cafe");
        assert_eq!(slugify("!!!"), "untitled");
    }

    #[test]
    fn config_toml_preserves_comments() {
        let orig = "# Site config\ntitle = \"Old\"\n\n[params]\nfoo = 1 # inline\n";
        let out = update_config_value(orig, Format::Toml, &["title"], &json!("New")).unwrap();
        assert!(out.contains("# Site config"), "{out}");
        assert!(out.contains("title = \"New\""), "{out}");
        assert!(out.contains("foo = 1 # inline"), "{out}");
    }

    #[test]
    fn config_toml_nested() {
        let orig = "title = \"T\"\n";
        let out = update_config_value(orig, Format::Toml, &["menus", "main"], &json!([{"name": "Home", "url": "/"}])) .unwrap();
        let v = parse_text(&out, Format::Toml).unwrap();
        assert_eq!(v["menus"]["main"][0]["name"], json!("Home"));
    }

    #[test]
    fn config_yaml_top_level() {
        let orig = "# header\ntitle: Old\nbaseURL: https://x.example\n";
        let out = update_config_value(orig, Format::Yaml, &["title"], &json!("New")).unwrap();
        assert!(out.contains("# header"), "{out}");
        assert!(out.contains("title: \"New\"") || out.contains("title: New"), "{out}");
        assert!(out.contains("baseURL: https://x.example"), "{out}");
    }
}


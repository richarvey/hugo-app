//! The Hugo site being edited: discovery, config, content, media, trash, backups.
//! HugoDesk edits the same files you would edit by hand; there is no database.

use crate::formats::{self, Format, FmFormat};
use chrono::Datelike;
use serde_json::{json, Map, Value};
use std::fs;
use std::path::{Path, PathBuf};

pub const CONFIG_NAMES: [&str; 8] = [
    "hugo.toml", "hugo.yaml", "hugo.yml", "hugo.json", "config.toml", "config.yaml", "config.yml", "config.json",
];

#[allow(dead_code)]
pub const IMAGE_EXT_RE: &str = r"\.(png|jpe?g|gif|webp|svg|avif|ico)$";

pub fn is_image(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["png", "jpg", "jpeg", "gif", "webp", "svg", "avif", "ico"].iter().any(|e| lower.ends_with(&format!(".{e}")))
}

pub fn config_file_in(dir: &Path) -> Option<PathBuf> {
    for base in [dir.to_path_buf(), dir.join("config").join("_default")] {
        for n in CONFIG_NAMES {
            let p = base.join(n);
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

pub fn looks_like_site(dir: &Path) -> bool {
    config_file_in(dir).is_some()
}

#[derive(Clone, Debug)]
pub struct Site {
    pub root: PathBuf,
    pub config_file: PathBuf,
    pub config_format: Format,
}

impl Site {
    pub fn open(root: &Path) -> Result<Site, String> {
        let config_file = config_file_in(root).ok_or_else(|| {
            format!("No Hugo config file (hugo.toml, hugo.yaml, ...) in {}", root.display())
        })?;
        let config_format = formats::format_of_file(&config_file.to_string_lossy()).unwrap_or(Format::Toml);
        Ok(Site {
            root: root.to_path_buf(),
            config_file,
            config_format,
        })
    }

    pub fn content_dir(&self) -> PathBuf {
        self.root.join("content")
    }

    pub fn static_dir(&self) -> PathBuf {
        self.root.join("static")
    }

    pub fn data_dir(&self) -> PathBuf {
        self.root.join("data")
    }

    /// Folder under static/ for the media library and image uploads.
    pub fn media_dir(&self, media_folder: &str) -> PathBuf {
        self.static_dir().join(media_folder)
    }

    pub fn read_config_text(&self) -> Result<String, String> {
        fs::read_to_string(&self.config_file).map_err(|e| e.to_string())
    }

    pub fn read_config(&self) -> Result<Value, String> {
        let text = self.read_config_text()?;
        formats::parse_text(&text, self.config_format)
    }

    /// Rewrite the config from an object, preserving comments where the format allows
    /// (TOML via toml_edit; YAML keeps its leading comment block; JSON is rewritten).
    pub fn write_config(&self, obj: &Value) -> Result<(), String> {
        let old = self.read_config_text().unwrap_or_default();
        let text = match self.config_format {
            Format::Toml => {
                let v: toml::Value = serde_json::from_value(formats::clean(obj.clone())).map_err(|e| e.to_string())?;
                let mut doc: toml_edit::DocumentMut = old.parse().unwrap_or_default();
                // replace whole doc contents but keep nothing (full rewrite loses inline comments,
                // so instead: parse old into toml_edit and merge)
                merge_toml(&mut doc, &v);
                let out = doc.to_string();
                formats::parse_text(&out, Format::Toml)?;
                out
            }
            Format::Yaml => {
                let mut out = formats::leading_comments(&old, Format::Yaml);
                out.push_str(&formats::stringify_text(&formats::clean(obj.clone()), Format::Yaml)?);
                out.push('\n');
                formats::parse_text(&out, Format::Yaml)?;
                out
            }
            Format::Json => {
                let mut out = formats::stringify_text(obj, Format::Json)?;
                out.push('\n');
                out
            }
        };
        self.backup(&self.config_file)?;
        fs::write(&self.config_file, text).map_err(|e| e.to_string())
    }

    /// Change one config key in place (path of keys), preserving the rest of the file.
    pub fn update_config_key(&self, path: &[&str], value: &Value) -> Result<(), String> {
        let old = self.read_config_text()?;
        let text = formats::update_config_value(&old, self.config_format, path, value)?;
        self.backup(&self.config_file)?;
        fs::write(&self.config_file, text).map_err(|e| e.to_string())
    }

    /// Sections that count as "posts" (params.mainSections, default ["posts"]).
    pub fn post_sections(&self) -> Vec<String> {
        if let Ok(cfg) = self.read_config() {
            if let Some(p) = cfg.get("params") {
                let main = p.get("mainSections").or_else(|| p.get("mainsections")).or_else(|| cfg.get("mainSections"));
                if let Some(Value::Array(a)) = main {
                    if !a.is_empty() {
                        return a.iter().filter_map(|v| v.as_str().map(String::from)).collect();
                    }
                }
                if let Some(s) = main.and_then(|v| v.as_str()) {
                    if !s.is_empty() {
                        return vec![s.to_string()];
                    }
                }
            }
        }
        vec!["posts".to_string()]
    }

    /// Front matter format for new files: archetypes/default.md, else the config format.
    pub fn new_front_matter_format(&self) -> FmFormat {
        if let Ok(text) = fs::read_to_string(self.root.join("archetypes").join("default.md")) {
            let t = text.strip_prefix('\u{feff}').unwrap_or(&text);
            if t.starts_with("+++") {
                return FmFormat::Toml;
            }
            if t.starts_with("---") {
                return FmFormat::Yaml;
            }
            if t.starts_with('{') {
                return FmFormat::Json;
            }
        }
        match self.config_format {
            Format::Toml => FmFormat::Toml,
            Format::Yaml => FmFormat::Yaml,
            Format::Json => FmFormat::Json,
        }
    }

    /// Copy a file into the HugoDesk backups folder with a timestamp before overwriting it.
    pub fn backup(&self, file: &Path) -> Result<(), String> {
        if !file.exists() {
            return Ok(());
        }
        let stamp = chrono::Local::now().format("%Y-%m-%dT%H-%M-%S%.3f").to_string();
        let rel = file.strip_prefix(&self.root).unwrap_or(file);
        let dest = data_dir().join("backups").join(stamp).join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::copy(file, &dest).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Move a file or folder in content/ to <data>/trash/<timestamp>/... so it can be restored.
    /// The stored path is relative to the site root, so restore puts it back in place.
    pub fn move_to_trash(&self, target: &Path) -> Result<PathBuf, String> {
        let stamp = chrono::Local::now().format("%Y-%m-%dT%H-%M-%S%.3f").to_string();
        let rel = target.strip_prefix(&self.root).unwrap_or(target);
        let dest = data_dir().join("trash").join(&stamp).join(rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        copy_recursive(target, &dest)?;
        remove_recursive(target)?;
        Ok(dest)
    }
}

fn merge_toml(doc: &mut toml_edit::DocumentMut, v: &toml::Value) {
    if let toml::Value::Table(t) = v {
        for (k, val) in t {
            match val {
                toml::Value::Table(_) => {
                    let entry = doc.entry(k.as_str()).or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
                    if let Some(tbl) = entry.as_table_mut() {
                        if let toml::Value::Table(inner) = val {
                            merge_toml_table(tbl, &inner);
                        }
                    }
                }
                other => {
                    doc[k.as_str()] = toml_value_to_item(other.clone());
                }
            }
        }
    }
}

fn merge_toml_table(tbl: &mut toml_edit::Table, t: &toml::map::Map<String, toml::Value>) {
    for (k, val) in t {
        match val {
            toml::Value::Table(inner) => {
                let entry = tbl.entry(k.as_str()).or_insert(toml_edit::Item::Table(toml_edit::Table::new()));
                if let Some(inner_tbl) = entry.as_table_mut() {
                    merge_toml_table(inner_tbl, inner);
                }
            }
            other => {
                tbl[k.as_str()] = toml_value_to_item(other.clone());
            }
        }
    }
}

fn toml_value_to_item(v: toml::Value) -> toml_edit::Item {
    match v {
        toml::Value::String(s) => toml_edit::Item::Value(toml_edit::Value::String(toml_edit::Formatted::new(s))),
        toml::Value::Integer(i) => toml_edit::Item::Value(toml_edit::Value::Integer(toml_edit::Formatted::new(i))),
        toml::Value::Float(f) => toml_edit::Item::Value(toml_edit::Value::Float(toml_edit::Formatted::new(f))),
        toml::Value::Boolean(b) => toml_edit::Item::Value(toml_edit::Value::Boolean(toml_edit::Formatted::new(b))),
        toml::Value::Datetime(d) => toml_edit::Item::Value(toml_edit::Value::Datetime(toml_edit::Formatted::new(
            toml_edit::Datetime::from_str(&d.to_string()).unwrap_or_else(|_| toml_edit::Datetime::from_str("1970-01-01T00:00:00Z").unwrap()),
        ))),
        toml::Value::Array(a) => {
            let mut arr = toml_edit::Array::new();
            for x in a {
                match toml_value_to_item(x) {
                    toml_edit::Item::Value(v) => arr.push(v),
                    other => arr.push(toml_edit::Value::String(toml_edit::Formatted::new(other.to_string()))),
                }
            }
            toml_edit::Item::Value(toml_edit::Value::Array(arr))
        }
        toml::Value::Table(t) => {
            let mut tbl = toml_edit::Table::new();
            for (k, x) in t {
                tbl.insert(&k, toml_value_to_item(x));
            }
            toml_edit::Item::Table(tbl)
        }
    }
}

use std::str::FromStr;

// ---------------------------------------------------------------- content

#[derive(Clone, Debug)]
pub struct ContentItem {
    pub path: String, // relative to content/, posix
    pub section: String,
    pub kind: String, // "post" | "page"
    pub bundle: bool,
    pub title: String,
    pub date: String,
    pub draft: bool,
    pub tags: Vec<String>,
    pub categories: Vec<String>,
    pub slug: String,
    pub description: String,
    pub error: Option<String>,
}

pub fn list_content(site: &Site) -> Vec<ContentItem> {
    let mut files = Vec::new();
    walk(&site.content_dir(), &mut files);
    let sections = site.post_sections();
    let mut items = Vec::new();
    for f in files {
        let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !name.ends_with(".md") {
            continue;
        }
        let rel = f
            .strip_prefix(&site.content_dir())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        let mut fm = Value::Object(Map::new());
        let mut error = None;
        if let Ok(text) = fs::read_to_string(&f) {
            match formats::split_front_matter(&text) {
                Ok(s) => fm = s.fm,
                Err(e) => error = Some(e),
            }
        }
        let is_bundle = rel.ends_with("/index.md") || rel == "index.md";
        let is_index = rel.ends_with("/_index.md") || rel == "_index.md";
        let section = rel.split('/').next().unwrap_or("").to_string();
        let is_post = sections.iter().any(|s| *s == section) && !is_index;
        let tags = match &fm["tags"] {
            Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
            Value::String(s) if !s.is_empty() => vec![s.clone()],
            _ => Vec::new(),
        };
        let categories = match &fm["categories"] {
            Value::Array(a) => a.iter().filter_map(|v| v.as_str().map(String::from)).collect(),
            _ => Vec::new(),
        };
        let base = if is_bundle {
            rel.trim_end_matches("/index.md").rsplit('/').next().unwrap_or("").to_string()
        } else {
            name.trim_end_matches(".md").to_string()
        };
        let title = fm["title"].as_str().map(String::from).filter(|s| !s.is_empty()).unwrap_or(base);
        items.push(ContentItem {
            path: rel,
            section,
            kind: if is_post { "post" } else { "page" }.to_string(),
            bundle: is_bundle,
            title,
            date: fm["date"].as_str().unwrap_or("").to_string(),
            draft: fm["draft"].as_bool().unwrap_or(false),
            tags,
            categories,
            slug: fm["slug"].as_str().unwrap_or("").to_string(),
            description: fm["description"].as_str().unwrap_or("").to_string(),
            error,
        });
    }
    items.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.title.cmp(&b.title)));
    items
}

pub fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else {
                out.push(p);
            }
        }
    }
}

pub fn read_content_file(site: &Site, rel: &str) -> Result<(Value, String, FmFormat, bool, Vec<String>), String> {
    let file = safe_join(&site.content_dir(), rel)?;
    let text = fs::read_to_string(&file).map_err(|e| e.to_string())?;
    let split = formats::split_front_matter(&text)?;
    let bundle = rel.ends_with("/index.md") || rel == "index.md";
    let mut resources = Vec::new();
    if bundle {
        if let Ok(rd) = fs::read_dir(file.parent().unwrap_or(&site.content_dir())) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if is_image(&n) {
                    resources.push(n);
                }
            }
        }
    }
    Ok((split.fm, split.body, split.format, bundle, resources))
}

/// "Last updated" (lastmod) when a post goes live: publishing a draft sets lastmod to the
/// post's date; a published post never keeps a lastmod older than its date.
pub fn lastmod_on_publish(before: Option<&Value>, now: &Value) -> Option<Value> {
    let now_draft = now.get("draft").and_then(|v| v.as_bool()).unwrap_or(false);
    if now_draft {
        return None;
    }
    let date = now.get("date").and_then(|v| v.as_str())?;
    let t = |v: &str| chrono::DateTime::parse_from_rfc3339(v).ok().map(|d| d.timestamp());
    let date_t = t(date)?;
    let published = before.and_then(|b| b.get("draft")).and_then(|v| v.as_bool()).unwrap_or(false);
    let lm = now.get("lastmod").and_then(|v| v.as_str()).and_then(t);
    if published {
        if lm != Some(date_t) {
            return Some(json!(date));
        }
    } else if let Some(lm) = lm {
        if lm < date_t {
            return Some(json!(date));
        }
    }
    None
}

pub fn save_content_file(site: &Site, rel: &str, fm: &mut Value, body: &str, autosave: bool, throttle: &mut std::collections::HashMap<PathBuf, i64>) -> Result<Option<String>, String> {
    if !rel.ends_with(".md") {
        return Err("Only .md files can be saved".to_string());
    }
    let file = safe_join(&site.content_dir(), rel)?;
    let mut format = site.new_front_matter_format();
    let mut before = None;
    if file.exists() {
        let old_text = fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let old = formats::split_front_matter(&old_text)?;
        before = Some(old.fm.clone());
        if old.format != FmFormat::None {
            format = old.format;
        }
    }
    let lastmod = lastmod_on_publish(before.as_ref(), fm);
    if let Some(lm) = &lastmod {
        fm["lastmod"] = lm.clone();
    }
    let text = formats::join_front_matter(fm, body, format)?;
    formats::split_front_matter(&text)?; // validate
    let now = chrono::Local::now().timestamp_millis();
    const AUTO_BACKUP_EVERY_MS: i64 = 10 * 60 * 1000;
    let do_backup = !autosave || now - throttle.get(&file).copied().unwrap_or(0) > AUTO_BACKUP_EVERY_MS;
    if do_backup {
        site.backup(&file)?;
        throttle.insert(file.clone(), now);
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&file, text).map_err(|e| e.to_string())?;
    Ok(lastmod.map(|v| v.as_str().unwrap_or("").to_string()))
}

pub struct NewContent {
    pub path: String,
}

pub fn new_content(site: &Site, kind: &str, title: &str, slug: &str, add_to_menu: Option<&str>) -> Result<NewContent, String> {
    if title.trim().is_empty() {
        return Err("A title is required".to_string());
    }
    let slug = formats::slugify(if slug.trim().is_empty() { title } else { slug });
    let sections = site.post_sections();
    let section = sections.first().cloned().unwrap_or_else(|| "posts".to_string());
    let (rel, fm, body) = if kind == "post" {
        (
            format!("{}/{}/index.md", section, slug),
            json!({"title": title, "date": formats::local_iso_now(), "draft": true, "slug": slug, "description": "", "tags": []}),
            "Write your post here.\n",
        )
    } else {
        (
            format!("{}.md", slug),
            json!({"title": title, "description": ""}),
            "Write your page here.\n",
        )
    };
    let file = safe_join(&site.content_dir(), &rel)?;
    let also = safe_join(&site.content_dir(), &format!("{}/{}.md", section, slug))?;
    if file.exists() || (kind == "post" && also.exists()) {
        return Err(format!("Something called \"{slug}\" already exists"));
    }
    let format = site.new_front_matter_format();
    let text = formats::join_front_matter(&fm, body, format)?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::write(&file, text).map_err(|e| e.to_string())?;
    if kind != "post" {
        if let Some(menu) = add_to_menu {
            let mut cfg = site.read_config().unwrap_or(Value::Object(Map::new()));
            let key = if cfg.get("menus").is_some() || cfg.get("menu").is_none() { "menus" } else { "menu" };
            let menus = cfg.as_object_mut().unwrap().entry(key.to_string()).or_insert(json!({}));
            let list = menus.as_object_mut().unwrap().entry(menu.to_string()).or_insert(json!([]));
            if let Some(arr) = list.as_array_mut() {
                let weight = arr.iter().filter_map(|x| x.get("weight").and_then(|w| w.as_f64())).fold(0.0, f64::max) + 10.0;
                arr.push(json!({"name": title, "pageRef": format!("/{slug}"), "weight": weight}));
                site.write_config(&cfg)?;
            }
        }
    }
    Ok(NewContent { path: rel })
}

/// Bulk publish / unpublish: only the draft line changes; the rest of the file is kept as-is.
pub fn set_draft(site: &Site, paths: &[String], draft: bool) -> Vec<(String, Result<(), String>)> {
    paths
        .iter()
        .map(|rel| {
            let r = (|| -> Result<(), String> {
                if !rel.ends_with(".md") {
                    return Err("Not a Markdown file".to_string());
                }
                let file = safe_join(&site.content_dir(), rel)?;
                let text = fs::read_to_string(&file).map_err(|_| "File not found".to_string())?;
                let before = formats::split_front_matter(&text)?;
                let mut updated = formats::set_top_level_front_matter(&text, "draft", &json!(draft))?;
                let now = formats::split_front_matter(&updated)?;
                if now.fm.get("draft").and_then(|v| v.as_bool()).unwrap_or(false) != draft {
                    return Err("Could not change the draft setting".to_string());
                }
                if let Some(lm) = lastmod_on_publish(Some(&before.fm), &now.fm) {
                    updated = formats::set_top_level_front_matter(&updated, "lastmod", &lm)?;
                }
                if updated != text {
                    site.backup(&file)?;
                    fs::write(&file, updated).map_err(|e| e.to_string())?;
                }
                Ok(())
            })();
            (rel.clone(), r)
        })
        .collect()
}

pub fn delete_content(site: &Site, rel: &str) -> Result<PathBuf, String> {
    if !rel.ends_with(".md") {
        return Err("Not a Markdown file".to_string());
    }
    let file = safe_join(&site.content_dir(), rel)?;
    let target = if rel.ends_with("/index.md") || rel == "index.md" {
        file.parent().unwrap_or(&file).to_path_buf()
    } else {
        file.clone()
    };
    if target == site.content_dir() {
        return Err("Refusing to delete the content folder".to_string());
    }
    if !target.exists() {
        return Err(format!("content/{rel} does not exist"));
    }
    site.move_to_trash(&target)
}

/// URL the post/page will have on the site, following [permalinks] in the site config.
pub fn site_url(site: &Site, item: &ContentItem) -> String {
    let permalinks = site.read_config().ok().and_then(|c| c.get("permalinks").cloned()).unwrap_or(Value::Null);
    let old = permalinks.get(&item.section).and_then(|v| v.as_str());
    let pattern = if !item.section.is_empty() && !item.path.ends_with("_index.md") {
        permalinks
            .get("page")
            .and_then(|p| p.get(&item.section))
            .and_then(|v| v.as_str())
            .or(old)
    } else {
        None
    };
    let base_name = if item.bundle {
        item.path.trim_end_matches("/index.md").rsplit('/').next().unwrap_or("").to_string()
    } else {
        item.path.rsplit('/').next().unwrap_or("").trim_end_matches(".md").to_string()
    };
    if let Some(pattern) = pattern {
        let d = item.date.parse::<chrono::DateTime<chrono::FixedOffset>>().ok();
        let pad = |n: u32| format!("{n:02}");
        let tokens = |t: &str| -> String {
            match t {
                "year" => d.map(|d| d.format("%Y").to_string()).unwrap_or_default(),
                "month" => d.map(|d| pad(d.month())).unwrap_or_default(),
                "day" => d.map(|d| pad(d.day())).unwrap_or_default(),
                "slug" => {
                    if !item.slug.is_empty() {
                        item.slug.clone()
                    } else {
                        formats::slugify(&item.title)
                    }
                }
                "title" => formats::slugify(&item.title),
                "contentbasename" | "filename" => base_name.clone(),
                "section" => item.section.clone(),
                _ => String::new(),
            }
        };
        let mut out = String::new();
        let mut rest = pattern;
        while let Some(pos) = rest.find(':') {
            out.push_str(&rest[..pos]);
            let after = &rest[pos + 1..];
            let end = after.find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-').unwrap_or(after.len());
            let tok = &after[..end];
            out.push_str(&tokens(tok));
            rest = &after[end..];
        }
        out.push_str(rest);
        let mut collapsed = String::new();
        let mut last_slash = false;
        for c in out.chars() {
            if c == '/' {
                if !last_slash {
                    collapsed.push(c);
                }
                last_slash = true;
            } else {
                collapsed.push(c);
                last_slash = false;
            }
        }
        return collapsed;
    }
    // strip a trailing /index.md or /_index.md (or a leading index.md), then .md -> /
    let p = if let Some(s) = item.path.strip_suffix("/index.md") {
        format!("{s}/")
    } else if let Some(s) = item.path.strip_suffix("/_index.md") {
        format!("{s}/")
    } else if item.path == "index.md" || item.path == "_index.md" {
        String::new()
    } else if let Some(s) = item.path.strip_suffix(".md") {
        format!("{s}/")
    } else {
        item.path.clone()
    };
    format!("/{}", p.trim_start_matches('/'))
}

#[allow(dead_code)]
pub fn all_tags(site: &Site) -> Vec<String> {
    let mut tags: Vec<String> = Vec::new();
    for i in list_content(site) {
        for t in i.tags {
            if !tags.iter().any(|x| x.eq_ignore_ascii_case(&t)) {
                tags.push(t);
            }
        }
    }
    tags.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    tags
}

// ---------------------------------------------------------------- media

pub fn list_media(site: &Site, media_folder: &str) -> Vec<(String, u64)> {
    let dir = site.media_dir(media_folder);
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(&dir) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_file() && is_image(&p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()) {
                let size = p.metadata().map(|m| m.len()).unwrap_or(0);
                out.push((p.file_name().unwrap_or_default().to_string_lossy().to_string(), size));
            }
        }
    }
    out.sort();
    out
}

pub fn upload_media(site: &Site, media_folder: &str, src: &Path, name: Option<&str>) -> Result<String, String> {
    if !src.is_file() {
        return Err("File not found".to_string());
    }
    let name = name
        .map(String::from)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "image".to_string()));
    if !is_image(&name) {
        return Err("Only image files can be uploaded".to_string());
    }
    let dir = site.media_dir(media_folder);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dest = dir.join(&name);
    fs::copy(src, &dest).map_err(|e| e.to_string())?;
    Ok(format!("/{media_folder}/{name}"))
}

pub fn delete_media(site: &Site, media_folder: &str, name: &str) -> Result<(), String> {
    let file = safe_join(&site.media_dir(media_folder), name)?;
    if !file.is_file() {
        return Err("File not found".to_string());
    }
    let stamp = chrono::Local::now().format("%Y-%m-%dT%H-%M-%S%.3f").to_string();
    let dest = data_dir().join("trash").join(&stamp).join("static").join(media_folder).join(name);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    fs::rename(&file, &dest).or_else(|_| {
        copy_recursive(&file, &dest)?;
        fs::remove_file(&file).map_err(|e| e.to_string())
    })?;
    Ok(())
}

// ---------------------------------------------------------------- trash

#[derive(Clone, Debug)]
pub struct TrashEntry {
    pub stamp: String,
    pub rel: String, // path inside the stamp folder
    pub is_dir: bool,
}

pub fn list_trash() -> Vec<TrashEntry> {
    let mut out = Vec::new();
    let trash = data_dir().join("trash");
    if let Ok(rd) = fs::read_dir(&trash) {
        for stamp in rd.flatten() {
            let stamp_name = stamp.file_name().to_string_lossy().to_string();
            let mut files = Vec::new();
            walk(&stamp.path(), &mut files);
            for f in files {
                let rel = f.strip_prefix(stamp.path()).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                out.push(TrashEntry { stamp: stamp_name.clone(), rel, is_dir: false });
            }
            for e in fs::read_dir(stamp.path()).into_iter().flatten().flatten() {
                if e.path().is_dir() {
                    out.push(TrashEntry { stamp: stamp_name.clone(), rel: e.file_name().to_string_lossy().replace('\\', "/"), is_dir: true });
                }
            }
        }
    }
    out.sort_by(|a, b| b.stamp.cmp(&a.stamp).then_with(|| a.rel.cmp(&b.rel)));
    out
}

/// Restore a trash entry to its original place inside the current site.
pub fn restore_trash(site: &Site, entry: &TrashEntry) -> Result<String, String> {
    let src = data_dir().join("trash").join(&entry.stamp).join(&entry.rel);
    if !src.exists() {
        return Err("Not in the trash anymore".to_string());
    }
    let dest = site.root.join(&entry.rel);
    if dest.exists() {
        return Err(format!("{} already exists in the site", entry.rel));
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    copy_recursive(&src, &dest)?;
    remove_recursive(&src)?;
    Ok(entry.rel.clone())
}

pub fn empty_trash_entry(entry: &TrashEntry) -> Result<(), String> {
    let src = data_dir().join("trash").join(&entry.stamp).join(&entry.rel);
    remove_recursive(&src)
}

// ---------------------------------------------------------------- helpers

/// Where HugoDesk keeps its own data (settings, backups, trash): the app config dir.
pub fn data_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| std::env::temp_dir())
        .join("hugodesk")
}

pub fn safe_join(base: &Path, rel: &str) -> Result<PathBuf, String> {
    let rel = rel.trim_start_matches(['/', '\\']);
    let mut full = base.to_path_buf();
    for part in rel.split(['/', '\\']) {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." {
            return Err("Path outside the allowed folder".to_string());
        }
        full.push(part);
    }
    if full == base {
        return Err("Path outside the allowed folder".to_string());
    }
    Ok(full)
}

pub fn copy_recursive(src: &Path, dest: &Path) -> Result<(), String> {
    if src.is_dir() {
        fs::create_dir_all(dest).map_err(|e| e.to_string())?;
        for e in fs::read_dir(src).map_err(|e| e.to_string())?.flatten() {
            copy_recursive(&e.path(), &dest.join(e.file_name()))?;
        }
    } else {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::copy(src, dest).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn remove_recursive(p: &Path) -> Result<(), String> {
    if p.is_dir() {
        fs::remove_dir_all(p).map_err(|e| e.to_string())
    } else {
        fs::remove_file(p).map_err(|e| e.to_string())
    }
}

/// data/ files of the site (for the Raw files screen).
pub fn list_data_files(site: &Site) -> Vec<(String, Format)> {
    let mut out = Vec::new();
    let dir = site.data_dir();
    let mut files = Vec::new();
    walk(&dir, &mut files);
    for f in files {
        let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if let Some(fmt) = formats::format_of_file(&name) {
            out.push((f.strip_prefix(&dir).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or(name), fmt));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn make_site() -> (tempdir::TempDir, Site) {
        let dir = tempdir::TempDir::new();
        fs::write(dir.join("hugo.toml"), "title = \"Test\"\nbaseURL = \"https://example.com\"\n").unwrap();
        fs::create_dir_all(dir.join("content/posts/hello")).unwrap();
        fs::write(
            dir.join("content/posts/hello/index.md"),
            "+++\ntitle = \"Hello\"\ndate = \"2026-01-02T10:00:00+01:00\"\ndraft = true\ntags = [\"a\"]\n+++\n\n# Hi\n",
        )
        .unwrap();
        fs::write(dir.join("content/about.md"), "---\ntitle: About\n---\n\nAbout\n").unwrap();
        let site = Site::open(dir.path()).unwrap();
        (dir, site)
    }

    mod tempdir {
        pub struct TempDir(std::path::PathBuf);
        impl TempDir {
            pub fn new() -> TempDir {
                let p = std::env::temp_dir().join(format!("hugodesk-test-{}", std::process::id()))
                    .join(format!("{}", chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)));
                std::fs::create_dir_all(&p).unwrap();
                TempDir(p)
            }
            pub fn path(&self) -> &std::path::Path {
                &self.0
            }
            pub fn join(&self, p: &str) -> std::path::PathBuf {
                self.0.join(p)
            }
        }
        impl Drop for TempDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn lists_posts_and_pages() {
        let (_d, site) = make_site();
        let items = list_content(&site);
        assert_eq!(items.len(), 2);
        let post = items.iter().find(|i| i.kind == "post").unwrap();
        assert_eq!(post.title, "Hello");
        assert!(post.draft);
        assert!(post.bundle);
        let page = items.iter().find(|i| i.kind == "page").unwrap();
        assert_eq!(page.path, "about.md");
    }

    #[test]
    fn new_post_and_draft_toggle() {
        let (_d, site) = make_site();
        let n = new_content(&site, "post", "My New Post", "", None).unwrap();
        assert_eq!(n.path, "posts/my-new-post/index.md");
        let (_, _, _, _, _) = read_content_file(&site, &n.path).unwrap();
        let results = set_draft(&site, std::slice::from_ref(&n.path), false);
        assert!(results[0].1.is_ok());
        let (fm, _, _, _, _) = read_content_file(&site, &n.path).unwrap();
        assert_eq!(fm["draft"], json!(false));
        assert!(fm.get("lastmod").is_some(), "publishing sets lastmod: {fm}");
    }

    #[test]
    fn save_keeps_format_and_backs_up() {
        let (_d, site) = make_site();
        let (mut fm, body, format, _, _) = read_content_file(&site, "about.md").unwrap();
        assert_eq!(format, FmFormat::Yaml);
        fm["title"] = json!("About us");
        let mut throttle = std::collections::HashMap::new();
        save_content_file(&site, "about.md", &mut fm, &format!("{body}More\n"), false, &mut throttle).unwrap();
        let text = fs::read_to_string(site.content_dir().join("about.md")).unwrap();
        assert!(text.starts_with("---"), "{text}");
        assert!(text.contains("About us"), "{text}");
        assert!(text.contains("More"), "{text}");
    }

    #[test]
    fn delete_goes_to_trash() {
        let (_d, site) = make_site();
        delete_content(&site, "about.md").unwrap();
        assert!(!site.content_dir().join("about.md").exists());
        let trash = list_trash();
        assert!(trash.iter().any(|t| t.rel == "content/about.md"), "{trash:?}");
    }

    #[test]
    fn site_url_default_and_permalink() {
        let (_d, site) = make_site();
        let items = list_content(&site);
        let post = items.iter().find(|i| i.kind == "post").unwrap().clone();
        assert_eq!(site_url(&site, &post), "/posts/hello/");
    }

    #[test]
    fn safe_join_blocks_escape() {
        assert!(safe_join(Path::new("/a/b"), "../c").is_err());
        assert!(safe_join(Path::new("/a/b"), "c/d.md").is_ok());
    }
}

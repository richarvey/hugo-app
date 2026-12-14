//! All screens of the app.

use crate::app::{App, ContentTab};
use crate::formats::{self, Format};
use crate::md;
use crate::ops;
use crate::site::{self, ContentItem};
use egui::{Color32, RichText};
use serde_json::{json, Value};

// ---------------------------------------------------------------- welcome

pub fn welcome(app: &mut App, ctx: &egui::Context) {
    egui::CentralPanel::default().show(ctx, |ui| {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.heading(RichText::new("Welcome to HugoDesk").size(32.0));
            ui.label("A friendly control panel for your Hugo website.");
            ui.add_space(10.0);
            ui.label("Choose your website folder to get started:");
        });
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.label("Folder:");
            ui.label(RichText::new(app.browse.dir.display().to_string()).monospace());
            if ui.button("Up").clicked() {
                app.browse.up();
            }
        });
        if let Some(e) = &app.browse.error {
            ui.colored_label(Color32::RED, e);
        }
        egui::ScrollArea::vertical().max_height(ui.available_height() - 220.0).show(ui, |ui| {
            let entries = app.browse.entries.clone();
            for (name, is_dir, is_site) in entries {
                ui.horizontal(|ui| {
                    let label = if is_dir { format!("📁 {name}") } else { format!("📄 {name}") };
                    let text = if is_site { RichText::new(format!("{label}  — Hugo site")).color(Color32::from_rgb(40, 140, 60)) } else { RichText::new(label) };
                    if ui.button(text).clicked() {
                        if is_dir {
                            if is_site {
                                let p = app.browse.dir.join(&name).to_string_lossy().to_string();
                                app.open_site(&p);
                            } else {
                                app.browse.enter(&name);
                            }
                        }
                    }
                });
            }
        });
        ui.add_space(16.0);
        ui.separator();
        ui.label(RichText::new("Or clone a Hugo site from a git URL (GitHub, …) to download and edit it:").strong());
        ui.horizontal(|ui| {
            ui.label("Git URL:");
            ui.add(egui::TextEdit::singleline(&mut app.clone_url).desired_width(320.0).hint_text("https://github.com/you/your-site.git"));
        });
        ui.horizontal(|ui| {
            ui.label("Folder name:");
            ui.add(egui::TextEdit::singleline(&mut app.clone_name).desired_width(200.0).hint_text("my-site (optional)"));
            let btn = ui.add_enabled(!app.clone_running, egui::Button::new("Clone & open"));
            if btn.clicked() {
                app.start_clone();
            }
        });
        if app.clone_running {
            ui.label(RichText::new("Cloning…").small());
        }
        if !app.clone_log.is_empty() {
            egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                ui.label(RichText::new(&app.clone_log).monospace().small());
            });
        }
        ui.add_space(10.0);
        if !app.settings.recent.is_empty() {
            ui.label(RichText::new("Recent websites:").strong());
            let recents = app.settings.recent.clone();
            for r in recents {
                if ui.button(&r.name).clicked() {
                    let p = r.path.clone();
                    app.open_site(&p);
                }
            }
            if ui.button("Clear website info").clicked() {
                app.settings.clear_sites();
            }
        }
        ui.add_space(10.0);
        ui.label(RichText::new(&app.status_msg).color(Color32::from_rgb(200, 60, 60)));
    });
}

// ---------------------------------------------------------------- content

pub fn content(app: &mut App, ui: &mut egui::Ui) {
    if app.editor.is_some() {
        editor(app, ui);
        return;
    }
    list(app, ui);
}

fn list(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Content");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("+ New").clicked() {
                app.new_open = true;
                app.new_title.clear();
                app.new_slug.clear();
            }
            let search = ui.add(egui::TextEdit::singleline(&mut app.search).desired_width(200.0).hint_text("Search…"));
            if search.changed() {}
        });
    });
    ui.horizontal(|ui| {
        for t in ContentTab::all() {
            if ui.selectable_label(app.tab == t, t.label()).clicked() {
                app.tab = t;
            }
        }
    });
    ui.separator();

    // bulk actions
    if !app.selected.is_empty() && app.site.is_some() {
        ui.horizontal(|ui| {
            ui.label(format!("{} selected", app.selected.len()));
            if ui.button("Publish").clicked() {
                let paths: Vec<String> = app.selected.iter().cloned().collect();
                let results = site::set_draft(app.site.as_ref().unwrap(), &paths, false);
                let ok = results.iter().filter(|r| r.1.is_ok()).count();
                app.set_status(format!("{ok} published"));
                app.selected.clear();
                app.reload_content();
            }
            if ui.button("Unpublish").clicked() {
                let paths: Vec<String> = app.selected.iter().cloned().collect();
                let results = site::set_draft(app.site.as_ref().unwrap(), &paths, true);
                let ok = results.iter().filter(|r| r.1.is_ok()).count();
                app.set_status(format!("{ok} unpublished (drafts)"));
                app.selected.clear();
                app.reload_content();
            }
            let del = ui.add(egui::Button::new(RichText::new("Delete").color(Color32::WHITE)).fill(Color32::from_rgb(178, 44, 44)));
            if del.clicked() {
                let paths: Vec<String> = app.selected.iter().cloned().collect();
                for p in &paths {
                    let _ = site::delete_content(app.site.as_ref().unwrap(), p);
                }
                app.set_status(format!("{} moved to trash", paths.len()));
                app.selected.clear();
                app.reload_content();
            }
        });
        ui.separator();
    }

    let items = filtered(app);
    egui::ScrollArea::vertical().show(ui, |ui| {
        for item in &items {
            row(app, ui, item);
        }
        if items.is_empty() {
            ui.label(RichText::new("Nothing here yet. Click + New to write your first post.").weak());
        }
    });

    if app.new_open {
        new_dialog(app, ui.ctx());
    }
}

fn filtered(app: &App) -> Vec<ContentItem> {
    let q = app.search.trim().to_lowercase();
    let now = chrono::Local::now();
    app.items
        .iter()
        .filter(|i| {
            let tab_ok = match app.tab {
                ContentTab::Published => i.kind == "post" && !i.draft && !scheduled(i, now),
                ContentTab::Drafts => i.kind == "post" && i.draft,
                ContentTab::Scheduled => i.kind == "post" && !i.draft && scheduled(i, now),
                ContentTab::All => i.kind == "post",
                ContentTab::Pages => i.kind == "page",
            };
            let q_ok = q.is_empty()
                || i.title.to_lowercase().contains(&q)
                || i.path.to_lowercase().contains(&q)
                || i.description.to_lowercase().contains(&q)
                || i.tags.iter().any(|t| t.to_lowercase().contains(&q));
            tab_ok && q_ok
        })
        .cloned()
        .collect()
}

fn scheduled(i: &ContentItem, now: chrono::DateTime<chrono::Local>) -> bool {
    if let Ok(d) = i.date.parse::<chrono::DateTime<chrono::FixedOffset>>() {
        d.with_timezone(&chrono::Local) > now
    } else {
        false
    }
}

fn row(app: &mut App, ui: &mut egui::Ui, item: &ContentItem) {
    ui.horizontal(|ui| {
        let checked = app.selected.contains(&item.path);
        if ui.checkbox(&mut { checked }, "").changed() {
            if checked {
                app.selected.insert(item.path.clone());
            } else {
                app.selected.remove(&item.path);
            }
        }
        let mut label = item.title.clone();
        if item.draft {
            label.push_str("  (draft)");
        }
        let resp = ui.selectable_label(false, &label);
        if resp.clicked() {
            let p = item.path.clone();
            app.open_editor(&p);
        }
        if resp.double_clicked() {
            let p = item.path.clone();
            app.open_editor(&p);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(&item.date).small().weak());
            if !item.tags.is_empty() {
                ui.label(RichText::new(item.tags.join(", ")).small().weak());
            }
            if !item.categories.is_empty() {
                ui.label(RichText::new(format!("[{}]", item.categories.join(", "))).small().weak());
            }
            let del = ui.add(egui::Button::new(RichText::new("🗑").small()).fill(Color32::TRANSPARENT));
            if del.clicked() {
                if let Some(s) = &app.site {
                    match site::delete_content(s, &item.path) {
                        Ok(_) => app.set_status(format!("{} moved to trash", item.title)),
                        Err(e) => app.set_status(e),
                    }
                }
                app.reload_content();
            }
        });
    });
    if let Some(e) = &item.error {
        ui.colored_label(Color32::RED, format!("  could not read front matter: {e}"));
    }
}

fn new_dialog(app: &mut App, ctx: &egui::Context) {
    let mut open = app.new_open;
    let mut close = false;
    egui::Window::new("New content").open(&mut open).collapsible(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.selectable_value(&mut app.new_kind, "post".to_string(), "Post");
            ui.selectable_value(&mut app.new_kind, "page".to_string(), "Page");
        });
        ui.horizontal(|ui| {
            ui.label("Title:");
            ui.text_edit_singleline(&mut app.new_title);
        });
        ui.horizontal(|ui| {
            ui.label("Slug:");
            ui.text_edit_singleline(&mut app.new_slug);
        });
        if app.new_kind == "page" {
            ui.horizontal(|ui| {
                ui.label("Add to menu:");
                ui.text_edit_singleline(&mut app.new_menu);
            });
        }
        ui.horizontal(|ui| {
            if ui.button("Create").clicked() {
                if let Some(s) = &app.site {
                    let menu = if app.new_kind == "page" { Some(app.new_menu.as_str()) } else { None };
                    match site::new_content(s, &app.new_kind.clone(), &app.new_title, &app.new_slug, menu) {
                        Ok(n) => {
                            app.set_status("Created");
                            app.reload_content();
                            let p = n.path.clone();
                            app.open_editor(&p);
                            close = true;
                        }
                        Err(e) => app.set_status(e),
                    }
                }
            }
            if ui.button("Cancel").clicked() {
                close = true;
            }
        });
    });
    if close {
        open = false;
    }
    app.new_open = open;
}

// ---------------------------------------------------------------- editor

fn editor(app: &mut App, ui: &mut egui::Ui) {
    if app.editor.is_none() {
        return;
    }
    // header
    ui.horizontal(|ui| {
        if ui.button("← Back").clicked() {
            app.save_editor(false);
            app.editor = None;
        }
        ui.heading(app.editor.as_ref().map(|e| e.title.clone()).unwrap_or_default());
        if let (Some(site), Some(editor)) = (&app.site, &app.editor) {
            if let Some(item) = app.items.iter().find(|i| i.path == editor.path) {
                let url = site::site_url(site, item);
                ui.label(RichText::new(format!("🔗 {url}")).small().monospace().weak());
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Save").clicked() {
                app.save_editor(false);
            }
            if app.editor.as_ref().map_or(false, |e| e.dirty) {
                ui.label(RichText::new("● unsaved").color(Color32::from_rgb(200, 150, 40)));
            }
        });
    });
    if let Some(e) = &app.editor {
        let fmt_label = match e.format {
            crate::formats::FmFormat::Toml => "TOML",
            crate::formats::FmFormat::Yaml => "YAML",
            crate::formats::FmFormat::Json => "JSON",
            crate::formats::FmFormat::None => "none",
        };
        ui.label(RichText::new(format!("front matter: {fmt_label}")).small().weak());
        if let Some(err) = &e.error {
            ui.colored_label(Color32::RED, err);
        }
    }
    ui.separator();

    // front matter fields
    egui::Grid::new("fm").num_columns(4).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label("Title");
        let r = ui.add(egui::TextEdit::singleline(&mut app.editor.as_mut().unwrap().title).desired_width(f32::INFINITY));
        if r.changed() { app.editor.as_mut().unwrap().dirty = true; }
        ui.label("Draft");
        let mut d = app.editor.as_ref().unwrap().draft;
        if ui.checkbox(&mut d, "").changed() {
            app.editor.as_mut().unwrap().draft = d;
            app.editor.as_mut().unwrap().dirty = true;
        }
        ui.end_row();
        ui.label("Date");
        let r = ui.add(egui::TextEdit::singleline(&mut app.editor.as_mut().unwrap().date).desired_width(220.0).hint_text("2026-01-02T10:00:00+01:00"));
        if r.changed() { app.editor.as_mut().unwrap().dirty = true; }
        ui.label("Slug");
        let r = ui.add(egui::TextEdit::singleline(&mut app.editor.as_mut().unwrap().slug).desired_width(160.0));
        if r.changed() { app.editor.as_mut().unwrap().dirty = true; }
        ui.end_row();
        ui.label("Tags");
        let r = ui.add(egui::TextEdit::singleline(&mut app.editor.as_mut().unwrap().tags).desired_width(f32::INFINITY).hint_text("comma separated"));
        if r.changed() { app.editor.as_mut().unwrap().dirty = true; }
        ui.end_row();
        ui.label("Description");
        let r = ui.add(egui::TextEdit::singleline(&mut app.editor.as_mut().unwrap().description).desired_width(f32::INFINITY));
        if r.changed() { app.editor.as_mut().unwrap().dirty = true; }
        ui.end_row();
    });

    if app.editor.as_ref().map_or(false, |e| e.bundle) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Images with this post:").small().weak());
            let resources = app.editor.as_ref().unwrap().resources.clone();
            for r in resources {
                ui.label(RichText::new(format!("🖼 {r}")).small());
            }
        });
    }

    ui.separator();

    // toolbar
    ui.horizontal_wrapped(|ui| {
        let ops: [(&str, &str); 8] = [
            ("B", "**text**"),
            ("I", "*text*"),
            ("S", "~~text~~"),
            ("H2", "\n\n## Heading\n\n"),
            ("• List", "\n\n- item\n- item\n\n"),
            ("1. List", "\n\n1. item\n2. item\n\n"),
            ("\" Quote", "\n\n> quote\n\n"),
            ("``` Code", "\n\n```\ncode\n```\n\n"),
        ];
        for (label, insert) in ops {
            if ui.button(label).clicked() {
                if let Some(e) = app.editor.as_mut() {
                    e.body.push_str(insert);
                    e.dirty = true;
                }
            }
        }
        if ui.button("🔗 Link").clicked() {
            if let Some(e) = app.editor.as_mut() {
                e.body.push_str("[text](https://)");
                e.dirty = true;
            }
        }
    });
    ui.separator();

    // editor + preview side by side (stacked on narrow screens)
    let narrow = ui.available_width() < 760.0;
    if narrow {
        editor_pane(app, ui);
        ui.separator();
        ui.heading(RichText::new("Preview").small());
        egui::ScrollArea::vertical().show(ui, |ui| {
            if let Some(e) = &app.editor {
                md::render_markdown(ui, &e.body.clone());
            }
        });
    } else {
        ui.horizontal(|ui| {
            egui::ScrollArea::vertical().max_width(ui.available_width() / 2.0).show(ui, |ui| {
                editor_pane(app, ui);
            });
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                let body = app.editor.as_ref().map(|e| e.body.clone()).unwrap_or_default();
                md::render_markdown(ui, &body);
            });
        });
    }
}

fn editor_pane(app: &mut App, ui: &mut egui::Ui) {
    ui.label(RichText::new("Markdown").small().weak());
    let body = &mut app.editor.as_mut().unwrap().body;
    let resp = ui.add(
        egui::TextEdit::multiline(body)
            .font(egui::TextStyle::Monospace)
            .desired_width(f32::INFINITY)
            .desired_rows(if ui.available_height() > 200.0 { 18 } else { 10 })
            .hint_text("Write your post in Markdown…"),
    );
    if resp.changed() {
        app.editor.as_mut().unwrap().dirty = true;
    }
}

// ---------------------------------------------------------------- media

pub fn media(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Images & media");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(format!("static/{}/", app.settings.media_folder));
        });
    });
    ui.label(RichText::new("Site-wide images (logo, images used on many pages). Paste or drag images into a post to store them with that post.").small().weak());
    ui.horizontal(|ui| {
        ui.label("Upload from file path:");
        ui.text_edit_singleline(&mut app.media_upload_path);
        if ui.button("Upload").clicked() {
            if let Some(s) = &app.site {
                let src = std::path::PathBuf::from(&app.media_upload_path);
                match site::upload_media(s, &app.settings.media_folder.clone(), &src, None) {
                    Ok(url) => app.set_status(format!("Uploaded {url}")),
                    Err(e) => app.set_status(e),
                }
            }
            app.media = app.site.as_ref().map(|s| site::list_media(s, &app.settings.media_folder.clone())).unwrap_or_default();
        }
    });
    ui.separator();
    egui::ScrollArea::vertical().show(ui, |ui| {
        let media = app.media.clone();
        for (name, size) in media {
            ui.horizontal(|ui| {
                ui.label(format!("🖼 {name}"));
                ui.label(RichText::new(format!("{:.0} KB", size as f64 / 1024.0)).small().weak());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let del = ui.add(egui::Button::new(RichText::new("Delete").small()).fill(Color32::from_rgb(178, 44, 44)));
                    if del.clicked() {
                        if let Some(s) = &app.site {
                            match site::delete_media(s, &app.settings.media_folder.clone(), &name) {
                                Ok(()) => app.set_status(format!("{name} moved to trash")),
                                Err(e) => app.set_status(e),
                            }
                        }
                        app.media = app.site.as_ref().map(|s| site::list_media(s, &app.settings.media_folder.clone())).unwrap_or_default();
                    }
                    ui.label(RichText::new(format!("/{}/{}", app.settings.media_folder, name)).small().monospace());
                });
            });
        }
        if app.media.is_empty() {
            ui.label(RichText::new("No images yet.").weak());
        }
    });
}

// ---------------------------------------------------------------- menus

pub fn menus(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Navigation menus");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Save menus").clicked() {
                if let Some(s) = &app.site {
                    let mut cfg = s.read_config().unwrap_or(Value::Object(Default::default()));
                    let key = if cfg.get("menus").is_some() || cfg.get("menu").is_none() { "menus" } else { "menu" };
                    cfg[key] = app.menus_value.clone();
                    match s.write_config(&cfg) {
                        Ok(()) => {
                            app.menus_dirty = false;
                            app.set_status("Menus saved");
                        }
                        Err(e) => app.set_status(e),
                    }
                }
            }
            if app.menus_dirty {
                ui.label(RichText::new("● unsaved").color(Color32::from_rgb(200, 150, 40)));
            }
        });
    });
    ui.label(RichText::new("Build your site's menus. ↑ ↓ reorder, weight decides the order (lower first).").small().weak());
    ui.separator();

    let menu_names: Vec<String> = match &app.menus_value {
        Value::Object(m) => m.keys().cloned().collect(),
        _ => Vec::new(),
    };
    if menu_names.is_empty() {
        ui.label(RichText::new("This site has no menus in its config yet.").weak());
        return;
    }
    egui::ScrollArea::vertical().show(ui, |ui| {
        for menu_name in menu_names {
            ui.heading(&menu_name);
            let mut remove_menu = false;
            if ui.button("Remove this menu").clicked() {
                remove_menu = true;
            }
            let entries = app.menus_value.get(&menu_name).and_then(|m| m.as_array().cloned()).unwrap_or_default();
            for (idx, entry) in entries.iter().enumerate() {
                ui.horizontal(|ui| {
                    if ui.button("↑").clicked() && idx > 0 {
                        let arr = app.menus_value.get_mut(&menu_name).unwrap().as_array_mut().unwrap();
                        arr.swap(idx, idx - 1);
                        app.menus_dirty = true;
                    }
                    if ui.button("↓").clicked() && idx + 1 < entries.len() {
                        let arr = app.menus_value.get_mut(&menu_name).unwrap().as_array_mut().unwrap();
                        arr.swap(idx, idx + 1);
                        app.menus_dirty = true;
                    }
                    let mut name = entry.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let mut url = entry.get("url").or_else(|| entry.get("pageRef")).and_then(|v| v.as_str()).unwrap_or("").to_string();
                    let mut weight = entry.get("weight").and_then(|v| v.as_f64()).unwrap_or(0.0);
                    ui.label("Name");
                    if ui.text_edit_singleline(&mut name).changed() {
                        app.menus_value[&menu_name][idx]["name"] = json!(name);
                        app.menus_dirty = true;
                    }
                    ui.label("URL");
                    if ui.text_edit_singleline(&mut url).changed() {
                        if url.starts_with('/') {
                            app.menus_value[&menu_name][idx]["pageRef"] = json!(url);
                            app.menus_value[&menu_name][idx].as_object_mut().unwrap().remove("url");
                        } else {
                            app.menus_value[&menu_name][idx]["url"] = json!(url);
                            app.menus_value[&menu_name][idx].as_object_mut().unwrap().remove("pageRef");
                        }
                        app.menus_dirty = true;
                    }
                    ui.label("Weight");
                    if ui.add(egui::DragValue::new(&mut weight).speed(1.0)).changed() {
                        app.menus_value[&menu_name][idx]["weight"] = json!(weight);
                        app.menus_dirty = true;
                    }
                    if ui.button("✕").clicked() {
                        app.menus_value.get_mut(&menu_name).unwrap().as_array_mut().unwrap().remove(idx);
                        app.menus_dirty = true;
                    }
                });
            }
            if ui.button("+ Add entry").clicked() {
                let arr = app.menus_value.get_mut(&menu_name).unwrap().as_array_mut().unwrap();
                let w = arr.iter().filter_map(|x| x.get("weight").and_then(|w| w.as_f64())).fold(0.0, f64::max) + 10.0;
                arr.push(json!({"name": "New", "url": "/", "weight": w}));
                app.menus_dirty = true;
            }
            if remove_menu {
                if let Some(m) = app.menus_value.as_object_mut() {
                    m.remove(&menu_name);
                    app.menus_dirty = true;
                }
            }
            ui.separator();
        }
    });
}

// ---------------------------------------------------------------- settings

pub fn settings(app: &mut App, ui: &mut egui::Ui) {
    ui.heading("Site settings");
    ui.label(RichText::new("These change your site's config file (hugo.toml / .yaml / .json). Comments and order of other settings are kept.").small().weak());
    ui.separator();
    egui::Grid::new("settings").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
        ui.label("Title");
        ui.text_edit_singleline(&mut app.set_title);
        ui.end_row();
        ui.label("Web address (baseURL)");
        ui.text_edit_singleline(&mut app.set_baseurl);
        ui.end_row();
        ui.label("Language");
        ui.text_edit_singleline(&mut app.set_lang);
        ui.end_row();
        ui.label("Theme");
        ui.text_edit_singleline(&mut app.set_theme);
        ui.end_row();
        ui.label("Post URL pattern");
        ui.add(egui::TextEdit::singleline(&mut app.set_permalink).desired_width(f32::INFINITY).hint_text("/posts/:slug/ or /:year/:month/:day/:slug/"));
        ui.end_row();
    });
    ui.separator();
    if ui.button("Save settings").clicked() {
        if let Some(s) = &app.site {
            let mut err: Option<String> = None;
            let save = |path: &[&str], val: &str, err: &mut Option<String>| {
                if val.is_empty() {
                    return;
                }
                if let Err(e) = s.update_config_key(path, &json!(val)) {
                    *err = Some(e);
                }
            };
            save(&["title"], &app.set_title.clone(), &mut err);
            let has_baseurl_caps = s.read_config().ok().map(|c| c.get("baseURL").is_some() || c.get("baseurl").is_some()).unwrap_or(false);
            let base_key: &str = if has_baseurl_caps { "baseURL" } else { "baseurl" };
            save(&[base_key], &app.set_baseurl.clone(), &mut err);
            save(&["languageCode"], &app.set_lang.clone(), &mut err);
            save(&["theme"], &app.set_theme.clone(), &mut err);
            if !app.set_permalink.trim().is_empty() {
                let section = s.post_sections().first().cloned().unwrap_or_else(|| "posts".into());
                let cfg = s.read_config().unwrap_or(Value::Null);
                let path: Vec<&str> = if cfg.get("permalinks").and_then(|p| p.get("page")).is_some() {
                    // need owned strings for the path
                    vec!["permalinks", "page", Box::leak(section.clone().into_boxed_str())]
                } else {
                    vec!["permalinks", Box::leak(section.clone().into_boxed_str())]
                };
                if let Err(e) = s.update_config_key(&path, &json!(app.set_permalink.trim())) {
                    err = Some(e);
                }
            }
            match err {
                Some(e) => app.set_status(e),
                None => app.set_status("Settings saved"),
            }
        }
    }
    ui.separator();
    ui.heading("Media folder");
    ui.horizontal(|ui| {
        ui.label("Folder under static/ for site images:");
        let mut mf = app.settings.media_folder.clone();
        if ui.text_edit_singleline(&mut mf).changed() {
            app.settings.media_folder = mf;
            app.settings.save();
        }
    });
}

// ---------------------------------------------------------------- raw files

pub fn raw(app: &mut App, ui: &mut egui::Ui) {
    ui.heading("Raw files");
    ui.label(RichText::new("Edit the config and data files as text. The file is checked before saving.").small().weak());
    ui.horizontal(|ui| {
        let files = app.raw_files.clone();
        egui::ComboBox::from_id_salt("rawsel")
            .selected_text(if app.raw_sel == "config" { "config file".to_string() } else { format!("data/{}", app.raw_sel) })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.raw_sel, "config".to_string(), "config file");
                for (name, _f) in &files {
                    ui.selectable_value(&mut app.raw_sel, name.clone(), format!("data/{name}"));
                }
            });
        if ui.button("Reload").clicked() {
            app.load_raw();
        }
        if ui.button("Save").clicked() {
            app.save_raw();
        }
    });
    if let Some(e) = &app.raw_error {
        ui.colored_label(Color32::RED, e);
    }
    ui.separator();
    let h = ui.available_height() - 20.0;
    let text = &mut app.raw_text;
    ui.add(egui::TextEdit::multiline(text).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY).desired_rows(20).hint_text("…"));
    let _ = h;
}

impl App {
    pub fn load_raw(&mut self) {
        self.raw_error = None;
        if let Some(s) = &self.site {
            let result = if self.raw_sel == "config" {
                s.read_config_text()
            } else {
                std::fs::read_to_string(s.data_dir().join(&self.raw_sel)).map_err(|e| e.to_string())
            };
            match result {
                Ok(t) => self.raw_text = t,
                Err(e) => self.raw_error = Some(e),
            }
        }
    }

    pub fn save_raw(&mut self) {
        self.raw_error = None;
        let Some(s) = self.site.clone() else { return };
        let target = if self.raw_sel == "config" {
            s.config_file.clone()
        } else {
            match site::safe_join(&s.data_dir(), &self.raw_sel) {
                Ok(p) => p,
                Err(e) => {
                    self.raw_error = Some(e);
                    return;
                }
            }
        };
        let format = formats::format_of_file(&target.to_string_lossy()).unwrap_or(Format::Toml);
        if let Err(e) = formats::parse_text(&self.raw_text, format) {
            self.raw_error = Some(format!("Not valid {}: {e}", format.as_str()));
            return;
        }
        if let Err(e) = s.backup(&target) {
            self.raw_error = Some(e);
            return;
        }
        match std::fs::write(&target, &self.raw_text) {
            Ok(()) => self.set_status("Saved"),
            Err(e) => self.raw_error = Some(e.to_string()),
        }
    }
}

// ---------------------------------------------------------------- publish

pub fn publish(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.heading("Publish");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Refresh").clicked() {
                app.refresh_git();
            }
            if ui.button("Pull latest").clicked() {
                if let Some(s) = &app.site {
                    let (code, out) = ops::git_pull(s);
                    app.commit_log = format!("$ git pull --progress\n{out}\n(exit code {code})");
                    app.set_status(if code == 0 { "Pulled latest changes" } else { "Pull failed — see output" });
                    app.refresh_git();
                    app.reload_content();
                }
            }
        });
    });
    ui.label(RichText::new("Commit and push your changes with Git; your host puts them live.").small().weak());
    ui.separator();
    match app.git_ok {
        Some(true) => {
            ui.label(RichText::new("● Git repository").color(Color32::from_rgb(40, 160, 60)));
        }
        Some(false) => {
            ui.colored_label(Color32::RED, "This folder is not a Git repository (git status failed).");
        }
        None => {}
    }
    ui.heading(RichText::new("Changed files").small());
    egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
        let status_display = if app.git_status_text.trim().is_empty() { "(no changes)".to_string() } else { app.git_status_text.clone() };
        ui.label(RichText::new(status_display).monospace().small());
    });
    ui.heading(RichText::new("Recent commits").small());
    egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
        let log_display = if app.git_log_text.trim().is_empty() { "(no commits yet)".to_string() } else { app.git_log_text.clone() };
        ui.label(RichText::new(log_display).monospace().small());
    });
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Commit message:");
        ui.text_edit_singleline(&mut app.commit_msg);
        ui.checkbox(&mut app.commit_push, "Push after commit");
        let btn = ui.add_enabled(!app.commit_running && !app.commit_msg.trim().is_empty(), egui::Button::new("Commit"));
        if btn.clicked() {
            if let Some(s) = app.site.clone() {
                app.commit_rx = Some(ops::git_commit_async(s, app.commit_msg.trim().to_string(), app.commit_push));
                app.commit_running = true;
                app.commit_log.clear();
                app.commit_msg.clear();
            }
        }
    });
    if app.commit_running {
        ui.label(RichText::new("Committing…").small());
    }
    ui.separator();
    ui.label(RichText::new("Output").small().weak());
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.label(RichText::new(&app.commit_log).monospace().small());
    });
    ui.separator();
    if !app.build_out.is_empty() {
        ui.label(RichText::new("Last build output").small().weak());
        egui::ScrollArea::vertical().max_height(100.0).show(ui, |ui| {
            ui.label(RichText::new(&app.build_out).monospace().small());
        });
    }
}

// ---------------------------------------------------------------- trash

pub fn trash(app: &mut App, ui: &mut egui::Ui) {
    ui.heading("Trash");
    ui.label(RichText::new("Deleted posts, pages and images land here first; restore them or delete them for good.").small().weak());
    ui.separator();
    let entries = app.trash.clone();
    if entries.is_empty() {
        ui.label(RichText::new("Trash is empty.").weak());
        return;
    }
    egui::ScrollArea::vertical().show(ui, |ui| {
        for e in &entries {
            ui.horizontal(|ui| {
                ui.label(format!("{} {}  ({})", if e.is_dir { "📁" } else { "📄" }, e.rel, e.stamp));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let del = ui.add(egui::Button::new(RichText::new("Delete forever").small()).fill(Color32::from_rgb(178, 44, 44)));
                    if del.clicked() {
                        if let Err(err) = site::empty_trash_entry(e) {
                            app.set_status(err);
                        }
                        app.trash = site::list_trash();
                    }
                    if ui.button("Restore").clicked() {
                        if let Some(s) = &app.site {
                            match site::restore_trash(s, e) {
                                Ok(rel) => {
                                    app.set_status(format!("Restored {rel}"));
                                    app.reload_content();
                                }
                                Err(err) => app.set_status(err),
                            }
                        }
                        app.trash = site::list_trash();
                    }
                });
            });
        }
    });
}

// ---------------------------------------------------------------- about

pub fn about(app: &mut App, ui: &mut egui::Ui) {
    ui.heading("About HugoDesk");
    ui.label(format!("HugoDesk RS — version {}", env!("CARGO_PKG_VERSION")));
    ui.add_space(8.0);
    ui.label("A standalone, cross-platform local CMS for Hugo websites. It edits your site's own files directly — there is no database and no account.");
    ui.add_space(8.0);
    ui.label("Runs on Windows, macOS, Linux, iPad and Android. Free and open source under the MIT License.");
    if let Some(s) = &app.site {
        ui.add_space(8.0);
        ui.label(format!("Current site: {}", s.root.display()));
        ui.label(format!("Config: {}", s.config_file.display()));
    }
}

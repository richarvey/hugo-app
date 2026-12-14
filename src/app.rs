//! The HugoDesk application: state, navigation, sidebar, bottom preview bar.

use crate::formats;
use crate::ops::{git_status, HugoServer, ProcEvent, Settings};
use crate::screens;
use crate::site::{self, ContentItem, Site, TrashEntry};
use egui::{Color32, RichText};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Content,
    Media,
    Menus,
    Settings,
    Raw,
    Publish,
    Trash,
    About,
}

impl Screen {
    pub fn label(self) -> &'static str {
        match self {
            Screen::Content => "Content",
            Screen::Media => "Images & media",
            Screen::Menus => "Menus",
            Screen::Settings => "Settings",
            Screen::Raw => "Raw files",
            Screen::Publish => "Publish",
            Screen::Trash => "Trash",
            Screen::About => "About",
        }
    }
    pub fn all() -> [Screen; 8] {
        [Screen::Content, Screen::Media, Screen::Menus, Screen::Settings, Screen::Raw, Screen::Publish, Screen::Trash, Screen::About]
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ContentTab {
    Published,
    Drafts,
    Scheduled,
    All,
    Pages,
}

impl ContentTab {
    pub fn label(self) -> &'static str {
        match self {
            ContentTab::Published => "Published",
            ContentTab::Drafts => "Drafts",
            ContentTab::Scheduled => "Scheduled",
            ContentTab::All => "All posts",
            ContentTab::Pages => "Pages",
        }
    }
    pub fn all() -> [ContentTab; 5] {
        [ContentTab::Published, ContentTab::Drafts, ContentTab::Scheduled, ContentTab::All, ContentTab::Pages]
    }
}

#[derive(Clone, Debug)]
pub struct EditorState {
    pub path: String,
    pub title: String,
    pub date: String,
    pub draft: bool,
    pub tags: String,
    pub slug: String,
    pub description: String,
    pub body: String,
    pub format: crate::formats::FmFormat,
    pub bundle: bool,
    pub resources: Vec<String>,
    pub dirty: bool,
    pub last_save: f64,
    pub error: Option<String>,
}

impl EditorState {
    pub fn fm(&self) -> serde_json::Value {
        let tags: Vec<serde_json::Value> = self
            .tags
            .split([',', ';'])
            .map(|t| t.trim())
            .filter(|t| !t.is_empty())
            .map(|t| serde_json::Value::String(t.to_string()))
            .collect();
        serde_json::json!({
            "title": self.title,
            "date": self.date,
            "draft": self.draft,
            "tags": tags,
            "slug": self.slug,
            "description": self.description,
        })
    }
}

#[derive(Clone, Debug)]
pub struct BrowseState {
    pub dir: PathBuf,
    pub entries: Vec<(String, bool, bool)>, // name, is_dir, is_hugo_site
    pub error: Option<String>,
}

impl BrowseState {
    pub fn new() -> BrowseState {
        let dir = dirs::home_dir()
            .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/"));
        let mut b = BrowseState { dir, entries: Vec::new(), error: None };
        b.refresh();
        b
    }

    pub fn refresh(&mut self) {
        self.entries.clear();
        match std::fs::read_dir(&self.dir) {
            Ok(rd) => {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') {
                        continue;
                    }
                    let p = e.path();
                    let is_dir = p.is_dir();
                    let is_site = is_dir && site::looks_like_site(&p);
                    self.entries.push((name, is_dir, is_site));
                }
                self.entries.sort_by(|a, b| (b.1, a.2, a.0.clone()).cmp(&(a.1, b.2, b.0.clone())));
                self.error = None;
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn enter(&mut self, name: &str) {
        let p = self.dir.join(name);
        if p.is_dir() {
            self.dir = p;
            self.refresh();
        }
    }

    pub fn up(&mut self) {
        if let Some(parent) = self.dir.parent().map(|p| p.to_path_buf()) {
            self.dir = parent;
            self.refresh();
        }
    }
}

pub struct App {
    pub settings: Settings,
    pub site: Option<Site>,
    pub screen: Screen,

    pub items: Vec<ContentItem>,
    pub search: String,
    pub tab: ContentTab,
    pub selected: std::collections::HashSet<String>,
    pub editor: Option<EditorState>,
    pub new_open: bool,
    pub new_kind: String,
    pub new_title: String,
    pub new_slug: String,
    pub new_menu: String,

    pub media: Vec<(String, u64)>,
    pub media_upload_path: String,

    pub menus_value: serde_json::Value,
    pub menus_dirty: bool,

    pub set_title: String,
    pub set_baseurl: String,
    pub set_lang: String,
    pub set_theme: String,
    pub set_permalink: String,

    pub raw_files: Vec<(String, crate::formats::Format)>,
    pub raw_sel: String,
    pub raw_text: String,
    pub raw_error: Option<String>,

    pub git_ok: Option<bool>,
    pub git_status_text: String,
    pub git_log_text: String,
    pub commit_msg: String,
    pub commit_push: bool,
    pub commit_rx: Option<Receiver<ProcEvent>>,
    pub commit_log: String,
    pub commit_running: bool,

    pub clone_url: String,
    pub clone_name: String,
    pub clone_dest: String,
    pub clone_rx: Option<Receiver<ProcEvent>>,
    pub clone_log: String,
    pub clone_running: bool,

    pub hugo: HugoServer,
    pub build_out: String,

    pub trash: Vec<TrashEntry>,

    pub palette_open: bool,
    pub palette_query: String,

    pub status_msg: String,
    pub browse: BrowseState,
    pub auto_backup_at: HashMap<PathBuf, i64>,
    last_screen: Option<(u8, bool)>,
}

impl App {
    pub fn new() -> App {
        let settings = Settings::load();
        let mut app = App {
            site: settings.site.as_deref().and_then(|p| Site::open(std::path::Path::new(p)).ok()),
            settings,
            screen: Screen::Content,
            items: Vec::new(),
            search: String::new(),
            tab: ContentTab::Published,
            selected: Default::default(),
            editor: None,
            new_open: false,
            new_kind: "post".to_string(),
            new_title: String::new(),
            new_slug: String::new(),
            new_menu: "main".to_string(),
            media: Vec::new(),
            media_upload_path: String::new(),
            menus_value: serde_json::Value::Null,
            menus_dirty: false,
            set_title: String::new(),
            set_baseurl: String::new(),
            set_lang: String::new(),
            set_theme: String::new(),
            set_permalink: String::new(),
            raw_files: Vec::new(),
            raw_sel: "config".to_string(),
            raw_text: String::new(),
            raw_error: None,
            git_ok: None,
            git_status_text: String::new(),
            git_log_text: String::new(),
            commit_msg: String::new(),
            commit_push: true,
            commit_rx: None,
            commit_log: String::new(),
            commit_running: false,
            clone_url: String::new(),
            clone_name: String::new(),
            clone_dest: String::new(),
            clone_rx: None,
            clone_log: String::new(),
            clone_running: false,
            hugo: HugoServer::new(1313),
            build_out: String::new(),
            trash: Vec::new(),
            palette_open: false,
            palette_query: String::new(),
            status_msg: String::new(),
            browse: BrowseState::new(),
            auto_backup_at: HashMap::new(),
            last_screen: None,
        };
        if let Some(site) = app.site.clone() {
            app.reload_content();
            let _ = site;
        }
        app
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
    }

    /// Drain a background git job channel into `log`; returns Some(exit code) when done.
    fn poll_proc_rx(rx: &Receiver<ProcEvent>, log: &mut String) -> Option<i32> {
        loop {
            match rx.try_recv() {
                Ok(ProcEvent::Line(l)) => {
                    log.push_str(&l);
                    if log.len() > 20000 {
                        *log = log.split_off(log.len() - 20000);
                    }
                }
                Ok(ProcEvent::Done(code)) => {
                    log.push_str(&format!("\nDone (exit code {code}).\n"));
                    return Some(code);
                }
                Err(_) => return None,
            }
        }
    }

    /// Default folder for cloned sites: <app data>/sites/<name>.
    pub fn clone_destination(name: &str) -> String {
        let base = site::data_dir().join("sites");
        let name = if name.trim().is_empty() {
            "site".to_string()
        } else {
            formats::slugify(name)
        };
        base.join(name).to_string_lossy().to_string()
    }

    /// Start cloning a remote Hugo site (git URL) in the background.
    pub fn start_clone(&mut self) {
        if self.clone_running {
            return;
        }
        let url = self.clone_url.trim().to_string();
        if url.is_empty() {
            self.set_status("Enter a git URL to clone, e.g. https://github.com/you/your-site");
            return;
        }
        let dest = Self::clone_destination(&self.clone_name);
        if std::path::Path::new(&dest).exists() {
            self.set_status(format!("{dest} already exists — open it from the list instead"));
            return;
        }
        self.clone_dest = dest.clone();
        self.clone_log.clear();
        self.clone_rx = Some(crate::ops::git_clone_async(url, std::path::PathBuf::from(&dest)));
        self.clone_running = true;
        self.set_status(format!("Cloning into {dest} …"));
    }

    pub fn open_site(&mut self, path: &str) {
        match Site::open(std::path::Path::new(path)) {
            Ok(site) => {
                self.hugo.stop();
                self.site = Some(site);
                self.settings.open_site(path);
                self.screen = Screen::Content;
                self.editor = None;
                self.reload_content();
                self.set_status(format!("Opened {}", path));
            }
            Err(e) => self.set_status(e),
        }
    }

    pub fn reload_content(&mut self) {
        if let Some(site) = &self.site {
            self.items = site::list_content(site);
        }
    }

    pub fn refresh_screen_data(&mut self) {
        match self.screen {
            Screen::Content => self.reload_content(),
            Screen::Media => {
                if let Some(s) = &self.site {
                    self.media = site::list_media(s, &self.settings.media_folder.clone());
                }
            }
            Screen::Menus => {
                if let Some(s) = &self.site {
                    if let Ok(cfg) = s.read_config() {
                        self.menus_value = cfg.get("menus").or_else(|| cfg.get("menu")).cloned().unwrap_or(serde_json::Value::Null);
                        self.menus_dirty = false;
                    }
                }
            }
            Screen::Settings => {
                if let Some(s) = &self.site {
                    if let Ok(cfg) = s.read_config() {
                        self.set_title = cfg["title"].as_str().unwrap_or("").to_string();
                        self.set_baseurl = cfg.get("baseURL").or_else(|| cfg.get("baseurl")).and_then(|v| v.as_str()).unwrap_or("").to_string();
                        self.set_lang = cfg.get("languageCode").or_else(|| cfg.get("language")).and_then(|v| v.as_str()).unwrap_or("").to_string();
                        self.set_theme = cfg["theme"].as_str().unwrap_or("").to_string();
                        let perm = &cfg["permalinks"];
                        let section = s.post_sections().first().cloned().unwrap_or_else(|| "posts".into());
                        self.set_permalink = perm
                            .get("page")
                            .and_then(|p| p.get(&section))
                            .or_else(|| perm.get(&section))
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                    }
                }
            }
            Screen::Raw => {
                if let Some(s) = &self.site {
                    self.raw_files = site::list_data_files(s);
                    self.load_raw();
                }
            }
            Screen::Publish => self.refresh_git(),
            Screen::Trash => self.trash = site::list_trash(),
            Screen::About => {}
        }
    }

    pub fn refresh_git(&mut self) {
        if let Some(s) = &self.site {
            let st = git_status(s);
            self.git_ok = Some(st.ok);
            self.git_status_text = st.status;
            self.git_log_text = st.log;
        }
    }

    pub fn open_editor(&mut self, path: &str) {
        if let Some(site) = &self.site {
            match site::read_content_file(site, path) {
                Ok((fm, body, format, bundle, resources)) => {
                    self.editor = Some(EditorState {
                        path: path.to_string(),
                        title: fm["title"].as_str().unwrap_or("").to_string(),
                        date: fm["date"].as_str().unwrap_or("").to_string(),
                        draft: fm["draft"].as_bool().unwrap_or(false),
                        tags: fm["tags"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
                        slug: fm["slug"].as_str().unwrap_or("").to_string(),
                        description: fm["description"].as_str().unwrap_or("").to_string(),
                        body,
                        format,
                        bundle,
                        resources,
                        dirty: false,
                        last_save: 0.0,
                        error: None,
                    });
                }
                Err(e) => self.set_status(e),
            }
        }
    }

    pub fn save_editor(&mut self, autosave: bool) -> bool {
        let Some(editor) = self.editor.as_mut() else { return false };
        let Some(site) = self.site.clone() else { return false };
        let mut fm = editor.fm();
        let body = editor.body.clone();
        let path = editor.path.clone();
        match site::save_content_file(&site, &path, &mut fm, &body, autosave, &mut self.auto_backup_at) {
            Ok(lastmod) => {
                if let Some(e) = self.editor.as_mut() {
                    e.dirty = false;
                    e.error = None;
                    if let Some(lm) = lastmod {
                        if let Some(d) = fm.get("date").and_then(|v| v.as_str()) {
                            let _ = lm;
                            let _ = d;
                        }
                    }
                }
                self.set_status(if autosave { "Autosaved" } else { "Saved" });
                self.reload_content();
                true
            }
            Err(e) => {
                if let Some(e2) = self.editor.as_mut() {
                    e2.error = Some(e.clone());
                }
                self.set_status(e);
                false
            }
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // theme
        match self.settings.theme.as_str() {
            "light" => ctx.set_theme(egui::ThemePreference::Light),
            "dark" => ctx.set_theme(egui::ThemePreference::Dark),
            _ => ctx.set_theme(egui::ThemePreference::System),
        }

        // Ctrl+K palette
        ctx.input(|i| {
            if i.key_pressed(egui::Key::K) && i.modifiers.command {
                self.palette_open = !self.palette_open;
                self.palette_query.clear();
            }
        });

        // autosave
        if self.settings.autosave {
            let now = ctx.input(|i| i.time);
            let should = self.editor.as_ref().map_or(false, |e| e.dirty && now - e.last_save > 2.0);
            if should {
                if let Some(e) = self.editor.as_mut() {
                    e.last_save = now;
                }
                self.save_editor(true);
            }
        }

        // hugo log polling + background git jobs (commit/push, clone)
        self.hugo.poll_log();
        if let Some(rx) = self.commit_rx.take() {
            match Self::poll_proc_rx(&rx, &mut self.commit_log) {
                Some(code) => {
                    self.commit_running = false;
                    self.refresh_git();
                    let _ = code;
                }
                None => self.commit_rx = Some(rx),
            }
        }
        if let Some(rx) = self.clone_rx.take() {
            match Self::poll_proc_rx(&rx, &mut self.clone_log) {
                Some(0) => {
                    self.clone_running = false;
                    let dest = self.clone_dest.clone();
                    self.open_site(&dest);
                }
                Some(code) => {
                    self.clone_running = false;
                    self.set_status(format!("Clone failed (exit code {code}) — see log"));
                }
                None => self.clone_rx = Some(rx),
            }
        }

        // dropped files into the editor -> save as media next to the post
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if !dropped.is_empty() {
            let bundle_path = self.editor.as_ref().filter(|e| e.bundle).map(|e| e.path.clone());
            if let Some(editor_path) = bundle_path {
                for f in &dropped {
                    if let Some(p) = &f.path {
                        let fname = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        if site::is_image(&fname) {
                            if let Some(site) = &self.site {
                                let dir_rel = editor_path.trim_end_matches("/index.md").to_string();
                                let dest = site.content_dir().join(&dir_rel).join(&fname);
                                if std::fs::copy(p, &dest).is_ok() {
                                    if let Some(e) = self.editor.as_mut() {
                                        if !e.resources.contains(&fname) {
                                            e.resources.push(fname.clone());
                                        }
                                        e.body.push_str(&format!("\n![image]({fname})"));
                                        e.dirty = true;
                                    }
                                    self.set_status("Image added to the post bundle");
                                }
                            }
                        }
                    }
                }
            }
        }

        if self.site.is_none() {
            screens::welcome(self, ctx);
            return;
        }

        // top: sidebar + central
        egui::SidePanel::left("menu").resizable(true).default_width(190.0).show(ctx, |ui| {
            self.sidebar(ui);
        });

        egui::TopBottomPanel::bottom("statusbar").resizable(false).show(ctx, |ui| {
            self.bottom_bar(ui);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            self.refresh_once();
            match self.screen {
                Screen::Content => screens::content(self, ui),
                Screen::Media => screens::media(self, ui),
                Screen::Menus => screens::menus(self, ui),
                Screen::Settings => screens::settings(self, ui),
                Screen::Raw => screens::raw(self, ui),
                Screen::Publish => screens::publish(self, ui),
                Screen::Trash => screens::trash(self, ui),
                Screen::About => screens::about(self, ui),
            }
        });

        if self.palette_open {
            self.palette(ctx);
        }

        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

impl App {
    fn refresh_once(&mut self) {
        // refresh screen data when the screen changes (tracked via a stamp)
        let stamp = (self.screen as u8, self.site.is_some());
        if self.last_screen != Some(stamp) {
            self.last_screen = Some(stamp);
            self.refresh_screen_data();
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.heading("HugoDesk");
        });
        let name = site_name(self);
        if !name.is_empty() {
            ui.menu_button(RichText::new(format!("▾ {name}")).small(), |ui| {
                ui.label(RichText::new("Recent websites").small().weak());
                let recents = self.settings.recent.clone();
                for r in &recents {
                    let current = self.site.as_ref().map(|s| s.root.to_string_lossy().to_string()) == Some(r.path.clone());
                    ui.horizontal(|ui| {
                        if ui.selectable_label(current, &r.name).clicked() {
                            let p = r.path.clone();
                            self.open_site(&p);
                        }
                        if ui.button("✕").clicked() {
                            let p = r.path.clone();
                            self.settings.forget_site(&p);
                        }
                    });
                }
                ui.separator();
                if ui.button("Choose another folder…").clicked() {
                    self.site = None;
                }
                if ui.button("Clear website info").clicked() {
                    self.settings.clear_sites();
                    self.site = None;
                }
            });
        }
        ui.separator();
        for s in Screen::all() {
            if ui.selectable_label(self.screen == s, s.label()).clicked() {
                if self.screen != s {
                    if s == Screen::Content && self.editor.is_some() {
                        self.save_editor(false);
                    }
                    self.screen = s;
                }
            }
        }
        ui.separator();
        ui.label(RichText::new("Appearance").small().weak());
        egui::ComboBox::from_id_salt("theme")
            .selected_text(match self.settings.theme.as_str() { "light" => "Light", "dark" => "Dark", _ => "System" })
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.settings.theme, "system".to_string(), "System");
                ui.selectable_value(&mut self.settings.theme, "light".to_string(), "Light");
                ui.selectable_value(&mut self.settings.theme, "dark".to_string(), "Dark");
            });
        if ui.checkbox(&mut self.settings.autosave, "Autosave").changed() {
            self.settings.save();
        }
        ui.separator();
        ui.label(RichText::new(format!("v{}", env!("CARGO_PKG_VERSION"))).small().weak());
    }

    fn bottom_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let running = self.hugo.running();
            if running {
                ui.label(RichText::new(format!("● Preview running: http://localhost:{}/", self.hugo.port)).color(Color32::from_rgb(40, 160, 60)));
                if ui.button("Stop preview").clicked() {
                    self.hugo.stop();
                }
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                if ui.button("Open preview").clicked() {
                    open_url(&format!("http://localhost:{}/", self.hugo.port));
                }
            } else {
                ui.label(RichText::new("○ Preview stopped").weak());
                if !crate::ops::hugo_available() {
                    ui.label(RichText::new("(Hugo not found on PATH)").small().color(Color32::from_rgb(200, 150, 40)));
                }
                if ui.button("Start preview").clicked() {
                    if let Some(site) = self.site.clone() {
                        self.hugo.start(&site);
                    }
                }
            }
            if ui.button("Build").clicked() {
                if let Some(site) = self.site.clone() {
                    let (code, out) = crate::ops::hugo_build(&site);
                    self.build_out = format!("$ hugo\n{out}\n(exit code {code})");
                    self.set_status(if code == 0 { "Build finished" } else { "Build failed" });
                }
            }
            ui.separator();
            ui.label(RichText::new(&self.status_msg).small());
        });
    }

    fn palette(&mut self, ctx: &egui::Context) {
        let mut open = self.palette_open;
        egui::Window::new("Jump to… (Ctrl+K)")
            .open(&mut open)
            .collapsible(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, -120.0))
            .show(ctx, |ui| {
                let response = ui.add(egui::TextEdit::singleline(&mut self.palette_query).desired_width(380.0).hint_text("Type a screen, post or page…"));
                if self.palette_open {
                    response.request_focus();
                }
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    let q = self.palette_query.to_lowercase();
                    let mut go: Option<Screen> = None;
                    for s in Screen::all() {
                        if q.is_empty() || s.label().to_lowercase().contains(&q) {
                            if ui.selectable_label(false, s.label()).clicked() {
                                go = Some(s);
                            }
                        }
                    }
                    for item in &self.items.clone() {
                        if q.is_empty() || item.title.to_lowercase().contains(&q) || item.path.to_lowercase().contains(&q) {
                            if ui.selectable_label(false, format!("{}  ({})", item.title, item.path)).clicked() {
                                self.open_editor(&item.path);
                                go = Some(Screen::Content);
                            }
                        }
                    }
                    if let Some(s) = go {
                        self.screen = s;
                        self.palette_open = false;
                    }
                });
            });
        self.palette_open = open;
    }
}

fn site_name(app: &App) -> String {
    app.site
        .as_ref()
        .and_then(|s| s.root.file_name().map(|n| n.to_string_lossy().to_string()))
        .unwrap_or_default()
}

#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("cmd").args(["/C", "start", url]).spawn();
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

//! End-to-end flow against a throwaway Hugo site: open, list, create, edit,
//! publish, delete, restore, media, menus, settings.

use hugodesk::formats::{self, Format, FmFormat};
use hugodesk::site::{self, Site};
use serde_json::json;
use std::fs;
use std::path::PathBuf;

struct TestSite {
    dir: PathBuf,
}

impl TestSite {
    fn new() -> TestSite {
        let dir = std::env::temp_dir().join(format!(
            "hugodesk-it-{}-{}",
            std::process::id(),
            chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        fs::create_dir_all(dir.join("content/posts/welcome")).unwrap();
        fs::create_dir_all(dir.join("static/images")).unwrap();
        fs::create_dir_all(dir.join("data")).unwrap();
        fs::write(
            dir.join("hugo.toml"),
            "# My site\ntitle = \"My Site\"\nbaseURL = \"https://example.com\"\nlanguageCode = \"en-us\"\n\n[menus]\nmain = [{name = \"Home\", url = \"/\", weight = 10}]\n",
        )
        .unwrap();
        fs::write(
            dir.join("content/posts/welcome/index.md"),
            "+++\ntitle = \"Welcome\"\ndate = \"2026-01-01T09:00:00+01:00\"\ndraft = true\ntags = [\"intro\"]\n+++\n\nHello world.\n",
        )
        .unwrap();
        fs::write(dir.join("content/about.md"), "---\ntitle: About\n---\n\nAbout page.\n").unwrap();
        TestSite { dir }
    }
    fn path(&self) -> &std::path::Path {
        &self.dir
    }
}

impl Drop for TestSite {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn full_core_flow() {
    let t = TestSite::new();
    let site = Site::open(t.path()).unwrap();
    assert_eq!(site.config_format, Format::Toml);

    // list: one post + one page
    let items = site::list_content(&site);
    assert_eq!(items.len(), 2);
    assert!(items.iter().any(|i| i.kind == "post" && i.draft && i.title == "Welcome"));
    assert!(items.iter().any(|i| i.kind == "page" && i.path == "about.md"));

    // create a new post
    let n = site::new_content(&site, "post", "Second Post", "", None).unwrap();
    assert_eq!(n.path, "posts/second-post/index.md");
    let (fm, body, fmt, bundle, _res) = site::read_content_file(&site, &n.path).unwrap();
    assert_eq!(fmt, FmFormat::Toml);
    assert!(bundle);
    assert_eq!(fm["title"], json!("Second Post"));
    assert_eq!(fm["draft"], json!(true));
    assert!(body.contains("Write your post here"));

    // edit and save (manual save -> backup exists)
    let mut fm2 = fm.clone();
    fm2["title"] = json!("Second Post!");
    let mut throttle = std::collections::HashMap::new();
    site::save_content_file(&site, &n.path, &mut fm2, "Edited body.\n", false, &mut throttle).unwrap();
    let text = fs::read_to_string(site.content_dir().join(&n.path)).unwrap();
    assert!(text.contains("Second Post!"), "{text}");
    assert!(text.starts_with("+++"), "{text}");

    // publish the draft -> draft=false and lastmod set
    let results = site::set_draft(&site, &[n.path.clone()], false);
    assert!(results[0].1.is_ok());
    let (fm3, _, _, _, _) = site::read_content_file(&site, &n.path).unwrap();
    assert_eq!(fm3["draft"], json!(false));
    assert!(fm3.get("lastmod").is_some());

    // YAML page keeps its format
    let (fm4, _, fmt4, _, _) = site::read_content_file(&site, "about.md").unwrap();
    assert_eq!(fmt4, FmFormat::Yaml);
    assert_eq!(fm4["title"], json!("About"));

    // delete -> trash -> restore
    site::delete_content(&site, "about.md").unwrap();
    assert!(!site.content_dir().join("about.md").exists());
    let trash = site::list_trash();
    let entry = trash.iter().find(|e| e.rel == "content/about.md").expect("in trash");
    let restored = site::restore_trash(&site, entry).unwrap();
    assert_eq!(restored, "content/about.md");
    assert!(site.content_dir().join("about.md").exists());

    // media upload + delete to trash
    let src = t.dir.join("pic.png");
    fs::write(&src, b"\x89PNG fake").unwrap();
    let url = site::upload_media(&site, "images", &src, Some("logo.png")).unwrap();
    assert_eq!(url, "/images/logo.png");
    assert!(site.media_dir("images").join("logo.png").exists());
    site::delete_media(&site, "images", "logo.png").unwrap();
    assert!(!site.media_dir("images").join("logo.png").exists());

    // menus: add an entry, preserving the comment header of the config
    let mut cfg = site.read_config().unwrap();
    cfg["menus"]["main"].as_array_mut().unwrap().push(json!({"name": "About", "pageRef": "/about", "weight": 20}));
    site.write_config(&cfg).unwrap();
    let cfg_text = fs::read_to_string(&site.config_file).unwrap();
    assert!(cfg_text.contains("# My site"), "{cfg_text}");
    assert!(cfg_text.contains("About"), "{cfg_text}");

    // settings: in-place key update keeps other lines
    site.update_config_key(&["title"], &json!("Renamed Site")).unwrap();
    let cfg_text = fs::read_to_string(&site.config_file).unwrap();
    assert!(cfg_text.contains("title = \"Renamed Site\""), "{cfg_text}");
    assert!(cfg_text.contains("baseURL"), "{cfg_text}");

    // raw config text round-trip with validation
    let raw = site.read_config_text().unwrap();
    let parsed = formats::parse_text(&raw, Format::Toml).unwrap();
    assert_eq!(parsed["title"], json!("Renamed Site"));

    // site url
    let items = site::list_content(&site);
    let post = items.iter().find(|i| i.path == n.path).unwrap();
    assert_eq!(site::site_url(&site, post), "/posts/second-post/");
}

#[test]
fn git_flow_if_available() {
    if hugodesk::ops::run_capture("git", &["--version"], t_dir()).0 != 0 {
        return;
    }
    let t = TestSite::new();
    let site = Site::open(t.path()).unwrap();
    let (code, _) = hugodesk::ops::run_capture("git", &["init"], t.path());
    assert_eq!(code, 0);
    let (code, _) = hugodesk::ops::run_capture("git", &["add", "-A"], t.path());
    assert_eq!(code, 0);
    let (code, out) = hugodesk::ops::run_capture("git", &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-m", "init"], t.path());
    assert_eq!(code, 0, "{out}");
    let st = hugodesk::ops::git_status(&site);
    assert!(st.ok);
    // commit something new via the async path
    fs::write(site.content_dir().join("about.md"), "---\ntitle: About v2\n---\n\nChanged.\n").unwrap();
    let rx = hugodesk::ops::git_commit_async(site.clone(), "update about".to_string(), false);
    let mut done = None;
    for _ in 0..100 {
        match rx.try_recv() {
            Ok(hugodesk::ops::ProcEvent::Done(c)) => {
                done = Some(c);
                break;
            }
            Ok(_) => continue,
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
    assert_eq!(done, Some(0));
}

fn t_dir() -> &'static std::path::Path {
    std::path::Path::new(".")
}

#[test]
fn git_clone_edit_push_flow() {
    if hugodesk::ops::run_capture("git", &["--version"], t_dir()).0 != 0 {
        return;
    }
    let base = std::env::temp_dir().join(format!(
        "hugodesk-clone-it-{}-{}",
        std::process::id(),
        chrono::Local::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let remote = base.join("remote.git");
    let seed = base.join("seed");
    let work = base.join("work");
    fs::create_dir_all(&remote).unwrap();
    hugodesk::ops::run_capture("git", &["init", "--bare", remote.to_str().unwrap()], &base);

    // seed the "remote" with a Hugo site
    fs::create_dir_all(&seed).unwrap();
    hugodesk::ops::run_capture("git", &["clone", remote.to_str().unwrap(), seed.to_str().unwrap()], &base);
    let t = TestSite::new();
    fs::create_dir_all(seed.join("content/posts/welcome")).unwrap();
    fs::copy(t.path().join("hugo.toml"), seed.join("hugo.toml")).unwrap();
    fs::copy(
        t.path().join("content/posts/welcome/index.md"),
        seed.join("content/posts/welcome/index.md"),
    )
    .unwrap();
    hugodesk::ops::run_capture("git", &["add", "-A"], &seed);
    hugodesk::ops::run_capture("git", &["-c", "user.email=t@t", "-c", "user.name=t", "commit", "-m", "site"], &seed);
    hugodesk::ops::run_capture("git", &["push", "origin", "HEAD"], &seed);
    let _ = fs::remove_dir_all(&seed);

    // download it with the app's clone function
    hugodesk::ops::run_capture("git", &["clone", remote.to_str().unwrap(), work.to_str().unwrap()], &base); // warm check
    let _ = fs::remove_dir_all(&work);
    let rx = hugodesk::ops::git_clone_async(remote.to_str().unwrap().to_string(), work.clone());
    let mut code = None;
    for _ in 0..100 {
        match rx.try_recv() {
            Ok(hugodesk::ops::ProcEvent::Done(c)) => {
                code = Some(c);
                break;
            }
            Ok(_) => continue,
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
    assert_eq!(code, Some(0));
    let site = Site::open(&work).unwrap();
    let items = site::list_content(&site);
    assert!(items.iter().any(|i| i.title == "Welcome"), "{items:?}");

    // edit + commit + push back to the remote
    fs::write(
        site.content_dir().join("posts/welcome/index.md"),
        "+++\ntitle = \"Welcome\"\ndate = \"2026-01-01T09:00:00+01:00\"\ndraft = false\n+++\n\nUpdated.\n",
    )
    .unwrap();
    let rx = hugodesk::ops::git_commit_async(site.clone(), "update welcome".to_string(), true);
    let mut code = None;
    for _ in 0..200 {
        match rx.try_recv() {
            Ok(hugodesk::ops::ProcEvent::Done(c)) => {
                code = Some(c);
                break;
            }
            Ok(_) => continue,
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(50)),
        }
    }
    assert_eq!(code, Some(0));
    // the remote now has the update
    let (c, log) = hugodesk::ops::run_capture("git", &["--git-dir", remote.to_str().unwrap(), "log", "--oneline", "-3", "HEAD"], &base);
    assert_eq!(c, 0);
    assert!(log.contains("update welcome"), "{log}");

    let _ = fs::remove_dir_all(&base);
    let _ = fs::remove_dir_all(t.path());
}

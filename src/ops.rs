//! Side operations: app settings store, git, and the Hugo preview/build processes.

use crate::site::{data_dir, Site};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;

// ---------------------------------------------------------------- settings

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecentSite {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub site: Option<String>,
    pub recent: Vec<RecentSite>,
    pub media_folder: String,
    pub theme: String, // "system" | "light" | "dark"
    pub autosave: bool,
    pub hugo_port: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            site: None,
            recent: Vec::new(),
            media_folder: "images".to_string(),
            theme: "system".to_string(),
            autosave: true,
            hugo_port: 1313,
        }
    }
}

impl Settings {
    pub fn path() -> PathBuf {
        data_dir().join("hugodesk.json")
    }

    pub fn load() -> Settings {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let p = Self::path();
        if let Some(parent) = p.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(t) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(p, t);
        }
    }

    pub fn open_site(&mut self, path: &str) {
        self.site = Some(path.to_string());
        let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string());
        self.recent.retain(|r| r.path != path);
        self.recent.insert(0, RecentSite { path: path.to_string(), name });
        self.recent.truncate(10);
        self.save();
    }

    pub fn forget_site(&mut self, path: &str) {
        self.recent.retain(|r| r.path != path);
        if self.site.as_deref() == Some(path) {
            self.site = self.recent.first().map(|r| r.path.clone());
        }
        self.save();
    }

    pub fn clear_sites(&mut self) {
        self.site = None;
        self.recent.clear();
        self.save();
    }
}

// ---------------------------------------------------------------- process runner

pub fn run_capture(program: &str, args: &[&str], cwd: &std::path::Path) -> (i32, String) {
    match Command::new(program).args(args).current_dir(cwd).output() {
        Ok(out) => {
            let code = out.status.code().unwrap_or(-1);
            let mut text = String::from_utf8_lossy(&out.stdout).to_string();
            if !out.stderr.is_empty() {
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&String::from_utf8_lossy(&out.stderr));
            }
            (code, text)
        }
        Err(e) => (-1, format!("Could not run {program}: {e}")),
    }
}

// ---------------------------------------------------------------- git

pub struct GitStatus {
    pub ok: bool,
    pub status: String,
    pub log: String,
}

pub fn git_status(site: &Site) -> GitStatus {
    let (code, status) = run_capture("git", &["status", "--short", "--branch"], &site.root);
    let (lcode, log) = run_capture("git", &["log", "--oneline", "-10"], &site.root);
    GitStatus {
        ok: code == 0,
        status,
        log: if lcode == 0 { log } else { String::new() },
    }
}

#[derive(Clone, Debug)]
#[allow(dead_code)]
pub struct GitCommit {
    pub id: String,
    pub hash: String,
    pub message: String,
    pub date: String,
    pub author: String,
}

#[allow(dead_code)]
pub fn git_log(site: &Site, n: usize) -> Result<Vec<GitCommit>, String> {
    let (code, out) = run_capture(
        "git",
        &["log", &format!("--max-count={}", n), "--pretty=format:%h%x1f%H%x1f%s%x1f%aI%x1f%an"],
        &site.root,
    );
    if code != 0 {
        if out.contains("does not have any commits") {
            return Ok(Vec::new());
        }
        return Err(out.lines().last().unwrap_or("git log failed").to_string());
    }
    Ok(out
        .lines()
        .filter(|l| !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\x1f').collect();
            GitCommit {
                id: f.first().copied().unwrap_or("").to_string(),
                hash: f.get(1).copied().unwrap_or("").to_string(),
                message: f.get(2).copied().unwrap_or("").to_string(),
                date: f.get(3).copied().unwrap_or("").to_string(),
                author: f.get(4).copied().unwrap_or("").to_string(),
            }
        })
        .collect())
}

pub enum ProcEvent {
    Line(String),
    Done(i32),
}

/// Run a git command in the background; progress arrives on the channel.
fn git_async(cwd: Option<PathBuf>, args: Vec<String>) -> Receiver<ProcEvent> {
    let (tx, rx): (Sender<ProcEvent>, Receiver<ProcEvent>) = channel();
    thread::spawn(move || {
        let step = |args: &[String], tx: &Sender<ProcEvent>| -> i32 {
            tx.send(ProcEvent::Line(format!("$ git {}\n", args.join(" ")))).ok();
            let mut cmd = Command::new("git");
            cmd.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
            if let Some(dir) = &cwd {
                cmd.current_dir(dir);
            }
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    tx.send(ProcEvent::Line(format!("Could not run git: {e}\n"))).ok();
                    return -1;
                }
            };
            let stdout = child.stdout.take().unwrap();
            let stderr = child.stderr.take().unwrap();
            let tx_out = tx.clone();
            let t1 = thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    tx_out.send(ProcEvent::Line(line + "\n")).ok();
                }
            });
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                tx.send(ProcEvent::Line(line + "\n")).ok();
            }
            t1.join().ok();
            child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1)
        };
        let code = step(&args, &tx);
        tx.send(ProcEvent::Done(code)).ok();
    });
    rx
}

/// Clone a remote repository (e.g. a Hugo site on GitHub) into dest, in the background.
pub fn git_clone_async(url: String, dest: PathBuf) -> Receiver<ProcEvent> {
    let parent = dest.parent().map(|p| p.to_path_buf());
    git_async(parent, vec!["clone".to_string(), "--progress".to_string(), url, dest.to_string_lossy().to_string()])
}

/// Commit (and optionally push) in the background; progress arrives on the channel.
pub fn git_commit_async(site: Site, message: String, push: bool) -> Receiver<ProcEvent> {
    let (tx, rx): (Sender<ProcEvent>, Receiver<ProcEvent>) = channel();
    thread::spawn(move || {
        let root = site.root.clone();
        let step = |args: &[&str], tx: &Sender<ProcEvent>| -> i32 {
            tx.send(ProcEvent::Line(format!("$ git {}\n", args.join(" ")))).ok();
            let mut child = match Command::new("git")
                .args(args)
                .current_dir(&root)
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
            {
                Ok(c) => c,
                Err(e) => {
                    tx.send(ProcEvent::Line(format!("Could not run git: {e}\n"))).ok();
                    return -1;
                }
            };
            let stdout = child.stdout.take().unwrap();
            let stderr = child.stderr.take().unwrap();
            let tx_out = tx.clone();
            let t1 = thread::spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    tx_out.send(ProcEvent::Line(line + "\n")).ok();
                }
            });
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                tx.send(ProcEvent::Line(line + "\n")).ok();
            }
            t1.join().ok();
            child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1)
        };
        // git needs an identity to commit; fall back to a local one when the user has none configured
        let identity: Vec<String> = {
            let (code, email) = run_capture("git", &["config", "user.email"], &root);
            if code == 0 && !email.trim().is_empty() {
                Vec::new()
            } else {
                vec![
                    "-c".to_string(),
                    "user.email=hugodesk@localhost".to_string(),
                    "-c".to_string(),
                    "user.name=HugoDesk".to_string(),
                ]
            }
        };
        let mut commit_args: Vec<String> = identity.clone();
        commit_args.extend(["commit".to_string(), "-m".to_string(), message.clone()]);
        let commit_refs: Vec<&str> = commit_args.iter().map(|s| s.as_str()).collect();
        let mut code = step(&["add", "-A"], &tx);
        if code == 0 {
            code = step(&commit_refs, &tx);
        }
        if code == 0 && push {
            code = step(&["push", "--progress"], &tx);
        }
        tx.send(ProcEvent::Done(code)).ok();
    });
    rx
}

// ---------------------------------------------------------------- hugo

pub struct HugoServer {
    child: Option<Child>,
    pub log: Vec<String>,
    pub port: u16,
    log_rx: Option<Receiver<String>>,
}

impl HugoServer {
    pub fn new(port: u16) -> HugoServer {
        HugoServer { child: None, log: Vec::new(), port, log_rx: None }
    }

    pub fn running(&self) -> bool {
        self.child.is_some()
    }

    pub fn start(&mut self, site: &Site) {
        self.stop();
        self.log.clear();
        let port = self.port.to_string();
        match Command::new("hugo")
            .args(["server", "--bind", "127.0.0.1", "--port", &port, "--disableFastRender"])
            .current_dir(&site.root)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(mut child) => {
                let stdout = child.stdout.take().unwrap();
                let stderr = child.stderr.take().unwrap();
                let tx_log = {
                    // share log via a channel polled by the UI
                    let (tx, rx) = channel::<String>();
                    let tx_err = tx.clone();
                    thread::spawn(move || {
                        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                            tx.send(line).ok();
                        }
                    });
                    thread::spawn(move || {
                        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                            tx_err.send(line).ok();
                        }
                    });
                    rx
                };
                self.log_rx = Some(tx_log);
                self.child = Some(child);
                self.log.push(format!("Started: hugo server --port {port}"));
            }
            Err(e) => {
                self.log.push(format!("Could not start Hugo: {e}. Is Hugo (extended) installed and on PATH?"));
            }
        }
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.log_rx = None;
    }

    pub fn poll_log(&mut self) {
        if let Some(rx) = &self.log_rx {
            while let Ok(line) = rx.try_recv() {
                self.log.push(line);
            }
            if self.log.len() > 200 {
                let keep = self.log.split_off(self.log.len() - 200);
                self.log = keep;
            }
        }
    }
}

pub fn hugo_build(site: &Site) -> (i32, String) {
    run_capture("hugo", &["--destination", "public"], &site.root)
}

pub fn hugo_available() -> bool {
    Command::new("hugo").arg("version").output().map(|o| o.status.success()).unwrap_or(false)
}

/// Pull the latest changes from the remote (download updates to the site being edited).
pub fn git_pull(site: &Site) -> (i32, String) {
    run_capture("git", &["pull", "--progress"], &site.root)
}

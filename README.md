# HugoDesk RS

A standalone rebuild of [HugoDesk](https://github.com/nickydewestelinck/hugodesk) in Rust.
It is a friendly control panel for your Hugo website: you write posts, add images, change
menus and settings, and publish — all from clear screens instead of text files and command
lines. Like the original, it edits your site's own files directly (there is no database and
no account), and it runs as a single native app on **Windows, macOS, Linux, iPad and Android**
(see [MOBILE.md](MOBILE.md)).

## What it does

- **Choose your website** on a welcome screen (in-app folder picker — works on desktop and
  mobile), with recent sites one click away — or **clone a Hugo site from a git URL**
  (GitHub, …) to download it into the app's `sites/` folder and open it straight away.
- **Content**: posts and pages lists with tabs (Published / Drafts / Scheduled / All /
  Pages) and search; a Markdown editor with toolbar (bold, italic, headings, lists, quotes,
  code, links), live preview, autosave, and front-matter fields (title, date, draft, tags,
  slug, description). New posts are page bundles (`posts/slug/index.md`).
- **Bulk actions**: publish, unpublish (draft) and delete several posts at once. Publishing
  a draft sets `lastmod`, just like the original.
- **Images & media**: site-wide image library under `static/<media folder>/` (upload, copy
  address, delete to trash); drag & drop images into a post to store them in its bundle.
- **Menus**: build the site's menus from the config (reorder, weights, add/remove entries).
- **Settings**: title, baseURL, language, theme and post URL pattern, saved into
  `hugo.toml/.yaml/.json` preserving comments and layout (TOML via `toml_edit`, YAML
  top-level keys edited line-wise, leading comment blocks kept).
- **Raw files**: edit the config and `data/` files as text, validated before saving.
- **Preview & build**: start/stop `hugo server` from the bottom bar and open the preview in
  a browser (desktop); run `hugo` to build.
- **Publish**: git status, recent commits, **pull** the latest changes from the remote,
  and commit (+ optional **push**) with live output — so a cloned site round-trips:
  clone → edit → commit → push.
- **Trash**: deleted posts, pages and images land in a trash folder first; restore or
  delete forever. Every manual save also makes a timestamped backup.
- **Front matter in all three Hugo formats**: TOML (`+++`), YAML (`---`) and JSON (`{}`),
  keeping each file's own format; new files follow `archetypes/default.md`.
- **Light / dark / system theme**, and **Ctrl+K** to jump to any screen, post or page.

## Run on different OSes

### Windows, macOS, Linux (desktop)

Install [Rust](https://rustup.rs), then:

```bash
git clone https://github.com/richarvey/hugo-app.git
cd hugo-app
cargo run --release
```

(Prebuilt binaries will be attached to GitHub Releases once CI publishes them.)
You need an existing Hugo site folder (Hugo extended 0.146+ on `PATH` for preview/build;
git for clone/pull/publish). HugoDesk RS does not create a site yet — clone one from the
welcome screen or pick a local folder.

### iPad / iPhone (iOS, iPadOS)

```bash
rustup target add aarch64-apple-ios
cargo build --release --target aarch64-apple-ios
```

then wrap `target/aarch64-apple-ios/release/libhugodesk.a` in an Xcode app project and
distribute via TestFlight/App Store — step-by-step in [MOBILE.md](MOBILE.md#ipad--iphone-ios-ipados).

### Android

```bash
rustup target add aarch64-linux-android
cargo install cargo-apk        # once; needs Android SDK + NDK (ANDROID_HOME / ANDROID_NDK_HOME)
cargo apk build --release      # -> build/outputs/apk/*.apk
cargo apk run --release        # install on a connected device
```

Details in [MOBILE.md](MOBILE.md#android).

## Project layout

| File | Role |
|---|---|
| `src/formats.rs` | TOML/YAML/JSON parse & stringify, front-matter split/join, comment-preserving config edits, slugify |
| `src/site.rs` | Site model: discovery, content CRUD, media, trash, backups, permalink URLs |
| `src/ops.rs` | App settings store, git (status/log/commit/push), Hugo server/build processes |
| `src/md.rs` | Markdown → egui live preview (pulldown-cmark) |
| `src/app.rs` | App state, sidebar, bottom preview bar, welcome folder picker, Ctrl+K palette |
| `src/screens.rs` | Content list & editor, media, menus, settings, raw files, publish, trash, about |

## Tests

```bash
cargo test
```

Unit tests cover front-matter round-trips in all three formats, comment-preserving config
edits, slugify, trash/restore and the publish/lastmod rule; `tests/core_flow.rs` runs a full
end-to-end flow against a throwaway Hugo site, including a real git commit.

## Differences from the original (Node.js) HugoDesk

The original is a local web app (Node server + browser UI, optionally wrapped in a WebView2
window). This rebuild is a single native binary. Ported: the whole core CMS loop above.
Not ported (yet): the add-on/theme system, Google Analytics dashboard, social-media
scheduling, WordPress import, and Azure backups — the architecture leaves room for them, and
PRs are welcome.

## License

MIT, like the original HugoDesk.

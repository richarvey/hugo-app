# Packaging HugoDesk RS for iPad and Android

The app is built with [egui](https://egui.rs)/eframe with the **wgpu** renderer and no
desktop-only APIs in the core (the in-app folder picker is used instead of native dialogs;
"open preview in browser" is compiled out on mobile), so the same codebase targets iOS/iPadOS
and Android.

## iPad / iPhone (iOS, iPadOS)

wgpu on Apple platforms uses Metal, which is supported on iOS 13+.

```bash
rustup target add aarch64-apple-ios
cargo build --release --target aarch64-apple-ios
```

Then wrap the static library in an Xcode project (the standard egui-on-iOS setup):

1. Create an Xcode app project (SwiftUI or UIKit).
2. Add the built `libhugodesk.a` (from `target/aarch64-apple-ios/release/`) to the project.
3. In the app delegate / `main`, call the Rust entry point exposed for iOS, passing the
   `UIView` as the eframe viewport (see the `eframe` iOS example for the exact glue code).
4. Archive and distribute via TestFlight / the App Store.

Notes:
- The app stores its settings/backups/trash in the app's Documents directory
  (`dirs::config_dir()` on iOS), so data survives between launches.
- Picking the Hugo site folder happens inside the app's sandbox; to edit a site from
  Files/iCloud Drive, use the iOS document picker flow (wiring `UIDocumentPickerViewController`
  to the same `App::open_site` entry point).

## Android

```bash
rustup target add aarch64-linux-android
cargo install cargo-apk          # once
cargo apk build --release        # produces build/outputs/apk/.../*.apk
cargo apk run --release          # installs and starts on a connected device
```

Requirements: Android SDK + NDK; `cargo-apk` picks them up from `ANDROID_HOME`/`ANDROID_NDK_HOME`.
winit runs on Android via `android-activity`, and wgpu uses Vulkan (falling back to GLES
where needed).

Notes:
- App data (settings, backups, trash) lives in the app's internal storage
  (`dirs::config_dir()` on Android); the site folder is chosen with the in-app picker or
  Android's Storage Access Framework (wire `ACTION_OPEN_DOCUMENT_TREE` to `App::open_site`).
- `hugo`/`git` binaries are not bundled; on Android the preview/publish buttons report
  clearly when they are missing. Bundling them (e.g. via a Termux-style install) is a
  possible follow-up.

## Desktop (for reference)

```bash
cargo build --release          # Linux/macOS/Windows
```

# Rust + GPUI Windows native development release

## Run

1. Extract the portable ZIP into a writable directory.
2. Start wow-export-app.exe from the extracted folder. No Node.js/NW.js/Bun installation is needed.
3. Select a local WoW installation (modern CASC or older MPQ). Import a matching listfile for CASC names and local WoWDBDefs for typed DB2/catalog browsing.
4. Use the resource inspector and export controls; existing files are not overwritten unless Overwrite is enabled.

This unsigned development build targets Windows x64 with a supported graphics driver and native GPUI windowing. It is not an installer, an automatically updated release, or a replacement for the existing shared JS release. It contains no game assets, listfiles, encryption keys, or database definitions. The original JavaScript program and Blender addon remain in the source repository.

## Build and package

From the rust branch, use a Windows MSVC Rust toolchain. Run cargo fmt, Clippy and tests as described in development.md, then:

    pwsh -File scripts/package-rust.ps1 -Offline

Omit -Offline for a first build. The script builds the locked release, copies the executable and licensed notices, writes build metadata, creates a portable ZIP and a SHA-256 file in target/dist. It refuses to overwrite an existing package. No upload, signing, installation or tag is performed.

## Validation and known limits

See roadmap.md for the current implementation and tested synthetic fixture scope. Real client version parity, Blender/UE imports, GPU material/shader parity, full character customization, older format variants, built-in media decoding and installer/updater compatibility remain unverified or incomplete. External distribution needs a review of third-party license notices and actual installation compatibility.

## Verified development candidate

The local package for commit 50a4d404 was built on 2026-12-30 with Rust 1.100.1. The archive SHA-256 is c98be324cbd44088b98d491a68635bbc2e2b938acbcfc26cc646723ac9cbb66e. The executable is 19,109,888 bytes. All ten synthetic release smoke runs completed successfully, including maps, texture batch retry, MPQ, database, install manifest, models, skeletal animations and encrypted CASC. There were 55 passing workspace tests.
The extracted archive includes a dependency inventory and 393 packages' available root license files; fourteen cached packages lack root license text. This is an unsigned local development candidate, not a reviewed public distribution.

### Blender Add-on

便携版包含 wow-export-blender-addon.zip。通过 Blender 的 Preferences / Add-ons / Install from Disk 选择 ZIP 并启用插件，更新后重启。Rust 原生导出支持嵌套 OBJ/MTL/布局 CSV 和原版液体 JSON。仓库内 addons/blender/tests 可在普通 Python 执行静态兼容验收；实际 Blender 渲染和导入仍需本地 Blender。

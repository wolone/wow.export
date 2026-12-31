# Rust + GPUI Windows native development release

## Run

1. Extract the portable ZIP into a writable directory.
2. Start wow-export-app.exe from the extracted folder. No Node.js/NW.js/Bun installation is needed.
3. Select a local WoW installation (modern CASC or older MPQ) or a CDN build. Listfile, TACT and matching DBD definitions load automatically; use local overrides when necessary. Game resource language is independent of interface language.
4. Use Settings to select a default export directory, interface/game language and output formats. Batch exports use that directory when configured; single-file exports still open a save dialog. Existing files are not overwritten unless Overwrite is explicitly enabled.

This unsigned development build targets Windows x64 with a supported graphics driver and native GPUI windowing. It is not an installer, an automatically updated release, or a replacement for the existing shared JS release. It contains no game assets, listfiles, encryption keys, or database definitions. The original JavaScript program remains in the source repository. The portable archive includes the installable Blender add-on ZIP.

## Build and package

From the rust branch, use a Windows MSVC Rust toolchain. Run cargo fmt, Clippy and tests as described in development.md, then:

    pwsh -File scripts/package-rust.ps1 -Offline

Omit -Offline for a first build. The script builds the locked release, copies the executable and licensed notices, writes build metadata, creates a portable ZIP and a SHA-256 file in target/dist. It refuses to overwrite an existing package. No upload, signing, installation or tag is performed.

## Validation and known limits

See docs/parity-checklist.md in the source repository for the current implementation and tested synthetic fixture scope. Real client version parity, Blender/UE imports, GPU material/shader parity, full character customization, older format variants, built-in media decoding and installer/updater compatibility remain unverified or incomplete. External distribution needs a review of third-party license notices and actual installation compatibility.

## Verified development candidate

The local package for commit 50a4d404 was built on 2026-12-30 with Rust 1.100.1. The archive SHA-256 is c98be324cbd44088b98d491a68635bbc2e2b938acbcfc26cc646723ac9cbb66e. The executable is 19,109,888 bytes. All ten synthetic release smoke runs completed successfully, including maps, texture batch retry, MPQ, database, install manifest, models, skeletal animations and encrypted CASC. There were 55 passing workspace tests.
The extracted archive includes a dependency inventory and 393 packages' available root license files; fourteen cached packages lack root license text. This is an unsigned local development candidate, not a reviewed public distribution.

### Blender Add-on

便携版包含 wow-export-blender-addon.zip。通过 Blender 的 Preferences / Add-ons / Install from Disk 选择 ZIP 并启用插件，更新后重启。Rust 原生导出支持嵌套 OBJ/MTL/布局 CSV 和原版液体 JSON。仓库内 addons/blender/tests 可在普通 Python 执行静态兼容验收；实际 Blender 渲染和导入仍需本地 Blender。

## Current local candidate preparation

截至 2026-12-31，Rust 版本已完成原版资源导航及双语设置、纹理/角色装备/动画/场景、地形 Alpha Maps 与 8K/16K 分块 CPU 烘焙、WDC2 稀疏 DB2、Data 跨页 CSV/SQL、全局正则筛选、Zones、地图选区及 GameObjects.db2 场景物件、独立 M2 碰撞 OBJ 与地图穴洞/液体/碰撞选项等实施。115 项离线 Rust 测试及 4 项 Blender Python 文件契约测试已通过；真实客户端、Blender/UE 渲染及像素级 GPU 等价尚未验收。便携包 Blender 插件为 0.3.19，实际 Blender 渲染需本机安装 Blender 后验证。由 BUILD.txt 确认精确提交、版本及文件校验值。

## Verified 2026-12-31 development candidate

- Package: target/dist/wow-export-rust-0.1.0-win-x64-a753291a.zip (10,759,211 bytes)
- Build commit: a753291a2bd5ab5781e069c5a6add28e5906d30f; Rust 1.100.1; Windows x64
- ZIP SHA-256: afef833425f1dbcba4cf922cf6de3355a2abbf3b4c03e0026e745e8c2d051f22
- Executable: 23,933,952 bytes; SHA-256 cf1410f7f53fa6913459bf0d7430003cf99da5e102100b3fe45b56ffb992b252
- 111 passing workspace tests (one live network test ignored); verified extraction and 17 actual synthetic GPUI scenarios: source, BLP1 JPEG, atlas, AFID animation, M2/WMO, conditional character, Data cross-page/DDL, NPC equipment skin, WDC2 map, 8K/16K split, split/combined alpha maps, Zones batch, install, MPQ, encrypted CASC, font and text. Blender 0.3.19 ZIP verified.
- 393 dependency license folders; 14 package root license texts absent, review before public redistribution. No signing, publishing, installation, real client or Blender/UE rendering validation.

## Refreshed 2026-12-31 candidate

- Package: target/dist/wow-export-rust-0.1.0-win-x64-3d67a2de.zip (10,798,924 bytes), commit 3d67a2de
- ZIP SHA-256: ac4af5ba0afd26221f4cbae305b1ebcb5b7a702ce94ff911ce2458f7b2c406a6
- Executable 24,038,400 bytes; SHA-256 3f3d78a05b2a950d24e543181282afdfce348d3c1edcc09f7a3ed0c0a28f9b5e
- 115 passing Rust workspace tests, one live network test ignored; extracted archive EXE and Blender 0.3.19 ZIP verified. Seven current regression scenarios passed: Data column/regex/DDL and cross-page, model navigation/export, modern M2 PHY OBJ, actual synthetic DB2 GameObjects/two tiles, terrain hole/liquid/child collision options, nested WMO, and Zones batch. Prior candidate's broader 17-scenario suite was verified at a753291a. No public distribution, signing, real-client or Blender/UE validation.

## Refreshed legacy animation candidate

- Package: target/dist/wow-export-rust-0.1.0-win-x64-5a39309d.zip (10,824,783 bytes), commit 5a39309d12d771d469d9559a8fe298b3c5353ea7.
- ZIP SHA-256: 7c8d11c0f5e12af6fc16aa229262ae2fe248e51bfd7d9d459d0ba6be49694ea2
- Executable 24,092,160 bytes; SHA-256 0aee91bc27757e24632a0b53882efee7f9e044008f850894c9bec5def5244e10.
- 118 passing Rust workspace tests, one live test ignored. Seven extracted GPUI scenarios passed: Vanilla 256, TBC 260, WotLK 264, modern AFID animations; standalone WMO and nested ADT-WMO child collision; WotLK catalog/GLB/data. Extracted GLB contains one skin and two animations; Blender 0.3.19 ZIP verified. Development package only; real game assets, actual Blender/UE rendering, and GPU fidelity remain unverified.

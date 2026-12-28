# 开发环境与工作流

## Windows 优先

本地验证：Rust 1.100.1（MSVC）、Cargo 1.100.1、MSVC 14.52.37025、Windows SDK 10.0.26100.0，含 fxc.exe；显卡 Intel HD Graphics 3000。已建立 workspace，锁定官方 GPUI / gpui_platform 0.3.0（无额外 patch），调试编译和启动通过。

安装或确认：Rust stable（MSVC target）、VS Build Tools 的 Desktop development with C++ 工作负载、Windows SDK（包含必要 shader 工具）、可用 Direct3D 11 GPU 驱动、Git。使用 VS Developer PowerShell 验证链接器，避免误用 Git/MSYS 的 link.exe。GPUI 官方 Windows 指南：https://github.com/zed-industries/gpui/blob/main/docs/src/platforms/windows.md 。

~~~powershell
rustup show
rustc -Vv
cargo -V
where.exe link
where.exe fxc
git --version
~~~

工具链版本以 M1 实测的兼容组合为准，之后在 rust-toolchain.toml 锁定；不得无依据指定某个最新 GPUI 版本。先验证官方示例使用的 GPUI/gpui_platform 及其传递依赖，再锁定同一兼容版本/commit 和 Cargo.lock；若需要上游 patch，记录原因和移除条件。

## 仓库操作

~~~powershell
cd C:\code\wow.export
git status --short --branch
git branch --show-current
# 已存在时切换：
git switch rust
# 仅当 rust 不存在、工作树安全且 main 基线已确认：
# git switch -c rust main
~~~

不要在 main 开发重构，不擅自合并/推送。单个任务完成后检查 git diff、验证结果并按 [AGENTS.md](../AGENTS.md) 规范提交。提交前确认为本次修改。

## Workspace 构建命令

以下命令针对当前 workspace；release 构建和完整 GUI 验收仍待执行：

~~~powershell
cargo check --workspace --all-targets --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run -p wow-export-app --locked
cargo build -p wow-export-app --release --locked
~~~

当前 crate 为 wow-export-app 和 wow-export-core；只有实际需要时再拆出其他 crate。开发时先执行受影响 crate 的测试，再执行公共检查。格式化只影响相关 Rust 文件，不批量格式化旧 JavaScript。Cargo.lock 随应用提交；依赖升级单独变更与回归。

## 调试与配置

- 旧版 JS 保持可独立调试（见 CONTRIBUTING.md）；不要运行原脚本来构建 Rust。
- 使用 tracing 或等价结构化日志，记录 session、resource ID、阶段、耗时和错误；用户路径/密钥/访问令牌脱敏。不要在项目中硬编码个人目录。配置存储迁移需要 schema version 和备份；旧配置可导入，不直接覆盖。
- 数据源/测试路径由用户通过设置或环境变量指定，代码无真实账号/数据默认值。无授权不得自动下载整个客户端。
- 任务进度以文件/瓦片数量、字节或确定的阶段表示；错误区分可重试网络与格式问题。

## CI 与发布

M1 增加独立 Rust workflow（不破坏 .github/workflows 下旧构建）；Windows runner 执行 fmt/check/clippy/test，并生成 release 构建用于 smoke test；核心 crate 在后续 Linux runner 额外测试。图形验收用真实 Windows 硬件，CI 无 GPU 时仅运行无界面测试并记录跳过。依赖与许可证检查、构建日志、SHA-256 和可复现版本商定后加入 release 流程。首次发布前保留原程序、兼容配置及明确回滚方式；不自动安装或升级到未验证版本。

## M1 初次本地验收（2026-12-28）

- Rust stable 实测 1.100.1，Cargo 1.100.1；workspace 最低版本 1.100，Cargo.lock 锁定 GPUI 和平台包 0.3.0。未引入额外 UI 组件库或空 crate。
- `cargo fmt --all -- --check`、`cargo check --workspace --all-targets --locked`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --locked` 均通过；核心 2 项测试分别覆盖 manifest 文本格式及合成目录文件读取/大小限制。
- `cargo build -p wow-export-app --locked` 成功，生成 `target/debug/wow-export-app.exe`（约 34.6 MB）。实际 Windows 启动后存活至少 8 秒，主窗口句柄非零、标题 wow.export (Rust)，stderr 为空。窗口自动化未能连接，尚未验证真实目录选择、中文输入、DPI 和截图；不把启动等同于完整 GUI 验收。
- 当前界面读取选定目录 .build.info 的 Product 和 Version，使用系统目录选择器和后台执行器；未读取 CASC archive，不提供未迁移模型/地图功能。
- 独立 Rust CI 已新增，未推送及未运行远程 CI。Windows release、3D 互操作原型和完整入口交互验证为 M1 后续事项。

### M1 续验（2026-12-28）

- 运行 `cargo run -p wow-export-app --example preview --offline --locked -- --smoke`，实际 GPUI 窗口通过：7 帧、旋转 1 次、resize 成功、CPU 投影约 24.2 ms（当时 release 并行构建，非稳定 GPU 帧率）。使用 GPUI 现有 RenderImage 传递 256×256 BGRA，不假设零拷贝，不宣称这是最终 3D renderer。
- 源窗口复用同一后台 manifest 读取入口：`cargo run -p wow-export-app --offline --locked -- --smoke-source target/smoke-installation` 实际加载合成目录 2 个 build 并通过窗口内状态检查。可直接传安装目录路径启动。
- 全 workspace all-targets 的 fmt/check/clippy/test 已通过（核心 2 项与预览 1 项）。独立 preview 仅使用现有传递依赖 image 0.25.10 的 dev-dependency，不引入 wgpu 或新框架。
- release 已完成并实测源加载；应用 native folder picker 的人工交互、不同 DPI 与中文 IME 尚未全量验证。M2 继续实现资源读取，不阻塞于不存在的文本输入界面。

### M1 release 验收

- `cargo build -p wow-export-app --release --offline --locked` 成功，首轮完整优化编译耗时 23m38s，增量复查 1.47s。
- `target/release/wow-export-app.exe --smoke-source target/smoke-installation` 实际返回 SOURCE SMOKE PASS: 2 builds loaded，退出码 0；发布 exe 大小 12,940,288 bytes。
- M1 基础目标达到，M2 已自动推进。未承诺真正 3D GPU 渲染或跨 DPI/中文 IME 普遍兼容；这些作为后续真实控件和模型的验收要求。

### M2 本地读取窗口验收

`cargo run -p wow-export-app --offline --locked -- --smoke-build target/smoke-casc` 使用仓库 target 下的可丢弃合成客户端。实际窗口 `BUILD SMOKE PASS: 1 resources, inspected Some((42, 21))`，退出码 0。支持从 .build.info 选择 Build Key，13 locale 筛选，80 条每页的 FileDataID 列表，点击资源后台读取并验证内容键；文件名与原始导出将在随后接入。实际客户端目录尚未取得，合成链路不等于真实版本兼容。

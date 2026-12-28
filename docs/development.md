# 开发环境与工作流

## Windows 优先

本地检查：用户电脑已有 rustup、rustc 1.100.1、cargo 1.100.1。当前尚未建立 Rust workspace，未验证 Windows SDK/MSVC、GPUI 构建和 GPU 驱动。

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

## Workspace 建立后的命令

以下为 M1 完成后可执行的目标命令，不表示当前仓库已支持：

~~~powershell
cargo check --workspace --all-targets --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo run -p wow-export-app --locked
cargo build -p wow-export-app --release --locked
~~~

workspace crate 包名在 M1 设定为 wow-export-app 或同步修改本文命令。开发时先执行受影响 crate 的测试，再执行公共检查。格式化只影响相关 Rust 文件，不批量格式化旧 JavaScript。Cargo.lock 随应用提交；依赖升级单独变更与回归。

## 调试与配置

- 旧版 JS 保持可独立调试（见 CONTRIBUTING.md）；不要运行原脚本来构建 Rust。
- 使用 tracing 或等价结构化日志，记录 session、resource ID、阶段、耗时和错误；用户路径/密钥/访问令牌脱敏。不要在项目中硬编码个人目录。配置存储迁移需要 schema version 和备份；旧配置可导入，不直接覆盖。
- 数据源/测试路径由用户通过设置或环境变量指定，代码无真实账号/数据默认值。无授权不得自动下载整个客户端。
- 任务进度以文件/瓦片数量、字节或确定的阶段表示；错误区分可重试网络与格式问题。

## CI 与发布

M1 增加独立 Rust workflow（不破坏 .github/workflows 下旧构建）；Windows runner 执行 fmt/check/clippy/test，并生成 release 构建用于 smoke test；核心 crate 在后续 Linux runner 额外测试。图形验收用真实 Windows 硬件，CI 无 GPU 时仅运行无界面测试并记录跳过。依赖与许可证检查、构建日志、SHA-256 和可复现版本商定后加入 release 流程。首次发布前保留原程序、兼容配置及明确回滚方式；不自动安装或升级到未验证版本。

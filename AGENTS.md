# AGENTS.md

本文件适用于本仓库根目录及所有子目录；更深层的规则不得放宽本文件的提交与安全要求。

## 1. 开发目标与分支

- 使用 Rust + GPUI 重构 wow.export，优先 Windows x64 原生桌面程序，最终实现现有功能等价。
- 所有重构（包括设计文档、测试、构建、实现）均在 **rust** 分支开展；开始前执行 `git branch --show-current` 与 `git status --short`。若当前分支不是 rust，先确认工作树状态，再切换；不存在时从当前确认的 main 基线创建。不得覆盖用户未提交修改。
- main 保留原 JavaScript/NW.js 实现作为回归基准，不直接在 main 开发 Rust 重构；不要自行合并、强推、改写历史或发布。
- 先更新设计和验收依据，再落地代码；任何重大架构变更记录在 docs/decisions.md。
- 当前阶段以 docs/README.md 为索引，docs/roadmap.md 为阶段和任务清单。未经实际编译、测试、比对不得标为完成。阶段验收后自动推进下一阶段，无需再次确认；等待长时间构建时可先完成不影响验收的独立任务。

## 2. 代码和质量

- 采用 Cargo workspace，Rust 核心与 GPUI 界面分离；解析、文件读取、导出模块禁止依赖 GPUI 或 UI 状态。
- 保持已有文件格式、导出配置、资源引用及数据语义；涉及兼容性破坏时先记录迁移说明。
- 对公用 API 编写 rustdoc；使用明确的错误类型、可读的命名、边界检查、可取消后台任务；禁止对不可信输入 unchecked 索引、无约束分配或随意 panic/unwrap。
- 不引入没有实际用途的抽象、依赖、unsafe 或多套运行时；新增依赖评估维护活跃度、许可证、版本和平台支持。锁定依赖并提交 Cargo.lock。
- 使用 UTF-8；文档优先中文，代码标识符、技术术语和 API 保持英文；禁止提交游戏原始资产、个人路径配置、密钥、缓存、构建产物。
- Rust workspace 建立后，至少执行 fmt、check、clippy、test（详见 docs/development.md），未能执行的检查在交付说明中如实列出。
- 不为迁移删除尚未替代、验证或明确废弃的旧功能；避免与任务无关的修改。

### 2.1 Ponytail 开发原则（强制）

- 所有开发、重构、修复、设计、审查和依赖选型严格执行 Ponytail，默认 **full** 模式；先读相关源码、追踪真实调用链及所有调用方，再决定改动。
- 按顺序选择第一个可行方案：YAGNI（无需实现则不写）→ 复用仓库现有逻辑 → Rust 标准库 → GPUI/系统原生能力 → 已有依赖 → 最少新代码。优先删除、避免重复、保持最小可审查 diff。
- 不为未来需求预建 crate、接口、工厂、配置、框架或依赖；文档中的目标模块布局按实际需求逐步演进。禁止绕过根因，仅修复表象；有共同根因时在共享路径一次解决。
- 每段非平凡逻辑保留最小可运行回归检查。确有取舍的简化用 `ponytail:` 注释说明限制、何时升级及升级方向。
- 简化不得牺牲用户已明确要求的功能、兼容性、输入校验、数据安全、必要错误处理、可访问性或实际测试；必要功能以最少正确代码完整实现。
- 设计与交付说明只记录必要决策、实际变更、验证结果及明确延后的内容，不做无需求的架构扩展。

## 3. Git 提交规范（强制）

以 Angular Commit Message 格式为基础，增加冒号后的 emoji 和双语正文。本规则应用于 **每一次提交**，含 docs、merge/revert 等人工提交。

格式：

~~~text
<type>(<scope>): <emoji> <english subject>

EN:
<English body: motivation, behavior and verification>

中文：
<中文正文：原因、改动内容、验证和影响>

[footer]
~~~

- type 为英文小写；scope 可选（使用英文小写/短横线，代表模块）。无 scope 时用 `<type>: <emoji> <subject>`。
- 冒号后一个空格、一个对应 emoji、一个空格、英文描述。禁止把 emoji 放在 type 或 scope 前。标题只用英文描述（emoji 除外），采用祈使语气、首字母小写、不加句号，目标 ≤ 72 字符，最长 100 字符。
- 标题与正文间空一行。正文必须同时包含 EN: 和 中文：两段，意思一致，说明 why / what / verification；正文可分条，不得虚构测试通过。两段均必填，文档提交也不例外。
- scope 建议：app、ui、core、casc、mpq、formats、db、export、render、maps、assets、config、build、release、docs、test。按实际变更选择，不需要为了 scope 添加目录。
- 一个提交围绕单一可审查目的；先检查 diff 和验证结果，再提交。禁止把无关用户修改一起提交。
- footer 可选；有破坏性变更必须包含 `BREAKING CHANGE: <English summary>` 并说明双语迁移方法；关联真实 issue 可用 `Closes: #123` / `Refs: #123`。回滚正文写明被回滚的 commit hash。

| type | emoji | 用途 |
| --- | --- | --- |
| feat | ✨ | 新功能 |
| fix | 🐛 | 缺陷修复 |
| docs | 📝 | 文档 |
| style | 🎨 | 不影响行为的格式调整 |
| refactor | ♻️ | 不改变外部行为的重构 |
| perf | ⚡ | 性能优化 |
| test | ✅ | 测试 |
| build | 📦 | 构建与依赖 |
| ci | 👷 | 持续集成 |
| chore | 🔧 | 仓库维护（项目扩展） |
| revert | ⏪ | 回滚（项目扩展） |

示例：

~~~text
docs: 📝 document Rust and GPUI migration plan

EN:
Define the migration architecture, development workflow, and parity gates.
Verify the documentation index and repository branch.

中文：
明确迁移架构、开发流程和功能等价验收门槛。
检查文档索引及仓库分支。
~~~

其他合法标题：`feat(casc): ✨ add local archive reader`、`fix(maps): 🐛 preserve shared height range`、`refactor(export): ♻️ separate writers from UI state`。

Angular 参考：[Commit Message Guidelines](https://github.com/angular/angular/blob/main/contributing-docs/commit-message-guidelines.md)。本仓库对其增加 emoji、双语正文及维护类型，以本文件为准。

# wow.export Rust + GPUI 开发文档

**状态：M1 基础验收已完成，M2 CASC 资源读取开发中。**

**开发分支：rust；原始参考：main / 81cc25e4；package.json 标记 0.2.21。**

## 目标

在不牺牲 wow.export 现有数据解释、预览与导出能力的前提下，用 Rust 替代 JavaScript/Node.js 业务层，用 GPUI 替代 NW.js/Vue 界面，形成可独立编译的原生资源工具。Windows x64 为第一交付平台；其他平台不承诺未经测试的支持。UE5/Blender 是资源输出的目标工具，不将 UE 插件开发混入第一阶段。

## 阅读顺序

| 文件 | 用途 |
| --- | --- |
| [architecture.md](architecture.md) | 目标模块、依赖方向、并发、数据流与渲染策略 |
| [parity-checklist.md](parity-checklist.md) | 原版功能等价缺口与优先级 |
| [migration.md](migration.md) | 原源码到 Rust 功能映射、兼容范围 |
| [export-contract.md](export-contract.md) | 导出格式、地图、坐标、文件与配置契约 |
| [development.md](development.md) | 工具链、构建、调试、CI、分支协作 |
| [testing.md](testing.md) | 测试矩阵、样本、性能基准、验收标准 |
| [listfile.md](listfile.md) | CASC 文件名索引自动加载与缓存 |
| [ui-layout.md](ui-layout.md) | GPUI 自适应工作区布局与验证 |
| [localization.md](localization.md) | 界面语言、回退与翻译维护规范 |
| [roadmap.md](roadmap.md) | 里程碑、准入/退出标准、实施顺序 |
| [decisions.md](decisions.md) | 已确定原则、待验证决策和风险 |
| [../AGENTS.md](../AGENTS.md) | 强制开发规则和 Git 提交格式 |

## 当前基线

原应用入口 `src/index.html` / `src/app.js`，模块使用 Vue 3；`src/js/casc/` 和 `src/js/mpq/` 负责读取资源，`src/js/3D/` 包含 loaders/exporters/renderers/writers。旧项目构建依赖 Bun 和 NW.js。Rust 迁移期间继续保留该实现，作为合法样本和行为对照，避免直接删除旧代码。

文档中的 crates、命令、接口及里程碑为目标设计，除明确写明的本地检查外不代表已经实现。每项变更先更新相关契约，再通过测试闭环。
